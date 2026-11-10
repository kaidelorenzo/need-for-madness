//! Per-instance rooms plus an optional replicated regional discovery view.
use crate::{
    handoff::{Drain, Handoffs},
    room::RoomHandle,
};
use nfm_content::RaceOptions;
use nfm_net::{
    lobby::{Lobby, Settings},
    region::Node,
    rooms::Directory,
};
use std::{collections::BTreeMap, error::Error, net::SocketAddr, time::Instant};
pub(super) type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub struct Service {
    pub(super) directory: Directory,
    pub(super) rooms: BTreeMap<u64, RoomHandle>,
    defaults: RaceOptions,
    config: nfm_config::Server,
    pub(super) region: Option<Node>,
    pub(super) drain: Option<Drain>,
    pub(super) handoffs: Handoffs,
}
impl Service {
    /// # Errors
    /// Reports unavailable public/internal endpoints or invalid regional credentials.
    pub fn bind(config: nfm_config::Server, defaults: RaceOptions) -> Result<Self> {
        let region = config.region.clone().map(Node::bind).transpose()?;
        Self::with_node(config, defaults, region)
    }
    /// Embed a regional node with externally supplied authentication.
    /// # Errors
    /// Reports unavailable directory endpoints.
    pub fn with_node(
        config: nfm_config::Server,
        defaults: RaceOptions,
        region: Option<Node>,
    ) -> Result<Self> {
        Ok(Self {
            directory: Directory::bind(config.bind)?,
            rooms: BTreeMap::new(),
            defaults,
            config,
            region,
            drain: None,
            handoffs: Handoffs::default(),
        })
    }
    /// # Errors
    /// Reports socket inspection failures.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.directory.local_addr()?)
    }
    pub(super) fn public_addr(&self) -> Result<SocketAddr> {
        self.region
            .as_ref()
            .map_or_else(|| self.local_addr(), |n| Ok(n.instance().public))
    }
    #[must_use]
    pub fn regional_peers(&self) -> Vec<nfm_net::region::Instance> {
        self.region.as_ref().map_or_else(Vec::new, Node::peers)
    }
    /// # Errors
    /// Reports directory listener failures; room/peer failures remain isolated.
    pub fn poll(&mut self) -> Result<()> {
        self.rooms.retain(|_, room| room.refresh());
        self.poll_handoffs(Instant::now())?;
        let summaries = self.publish_directory()?;
        for request in self.directory.poll(summaries)? {
            match self.create(request.owner, request.listed) {
                Ok(id) => {
                    let _ = self
                        .directory
                        .created(request.browser, self.rooms[&id].summary().clone());
                }
                Err(error) => {
                    let _ = self.directory.reject(request.browser, error.to_string());
                }
            }
        }
        Ok(())
    }
    pub(super) fn publish_directory(&mut self) -> Result<Vec<nfm_net::rooms::Room>> {
        let local: Vec<_> = self
            .rooms
            .values()
            .filter(|r| r.forwarding.is_none())
            .map(|r| r.summary().clone())
            .collect();
        let summaries = if let Some(node) = &mut self.region {
            node.publish(local)?;
            node.directory()
        } else {
            local
        };
        Ok(summaries)
    }
    pub(super) fn bind_room(
        &self,
        mut settings: Settings,
        owner: u64,
        key: String,
        listed: bool,
    ) -> Result<Lobby> {
        settings.tick_hz = self.defaults.tick_hz;
        settings.experimental_scaling = self.defaults.experimental_scaling;
        settings.wheel_rotation = self.defaults.wheel_rotation;
        settings.scheduled_roughness = self.defaults.scheduled_roughness;
        settings.ai_planning_interval_ticks = self.defaults.ai_planning_interval_ticks;
        settings.java_bug_fixes = self.defaults.java_bug_fixes;
        let bind = SocketAddr::new(self.config.bind.ip(), 0);
        if self.config.bind.port() == 0 {
            return Ok(Lobby::dedicated(bind, settings, owner, key, listed)?);
        }
        let first = self.config.bind.port().saturating_add(1);
        let last = self
            .config
            .bind
            .port()
            .saturating_add(u16::try_from(nfm_net::rooms::MAX_ROOMS)?);
        (first..=last)
            .find_map(|port| {
                Lobby::dedicated(
                    SocketAddr::new(bind.ip(), port),
                    settings.clone(),
                    owner,
                    key.clone(),
                    listed,
                )
                .ok()
            })
            .ok_or_else(|| {
                "no free room ports; open the next 64 TCP/UDP ports after the server port".into()
            })
    }
    fn create(&mut self, owner: u64, listed: bool) -> Result<u64> {
        if self.drain.is_some() {
            return Err("server is draining".into());
        }
        if self.rooms.len() + self.handoffs.incoming.len() >= nfm_net::rooms::MAX_ROOMS {
            return Err("server room limit reached".into());
        }
        let id = nfm_net::identity::new_nonce()?;
        let key = format!(
            "{:016x}{:016x}",
            nfm_net::identity::new_nonce()?,
            nfm_net::identity::new_nonce()?
        );
        let mut settings = Settings {
            capacity: self.config.capacity,
            bots: self.defaults.bots,
            laps: self.defaults.laps,
            ..Settings::default()
        };
        if let Ok(stage) = self.defaults.stage.parse::<u8>() {
            settings.stage = stage;
        }
        let lobby = self.bind_room(settings, owner, key, listed)?;
        let runtime = nfm_net::config::MatchConfig {
            players: self.config.capacity,
            routing: self.config.route,
            input_window: self.config.input_window_ms,
        };
        self.rooms.insert(
            id,
            RoomHandle::spawn(id, 1, self.public_addr()?, lobby, runtime)?,
        );
        tracing::info!(room = id, "room created");
        Ok(id)
    }
}

impl nfm_io::Ready for Service {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        let mut ready = self.directory.poll_ready(cx).is_ready();
        if let Some(region) = &mut self.region {
            ready |= region.poll_ready(cx).is_ready();
        }
        for room in self.rooms.values_mut() {
            ready |= room.poll_ready(cx).is_ready();
        }
        if ready {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_room_uses_the_server_simulation_settings() {
        let server = Service::bind(
            nfm_config::Server {
                bind: "127.0.0.1:0".parse().unwrap(),
                ..Default::default()
            },
            RaceOptions {
                tick_hz: 21,
                ai_planning_interval_ticks: Some(3),
                experimental_scaling: true,
                wheel_rotation: nfm_sim::legacy_physics::WheelRotation::CompressionWithStretch,
                scheduled_roughness: true,
                ..Default::default()
            },
        )
        .unwrap();
        for requested in [20, 120, 240] {
            let room = server
                .bind_room(
                    Settings {
                        tick_hz: requested,
                        ai_planning_interval_ticks: Some(6),
                        scheduled_roughness: false,
                        java_bug_fixes: false,
                        ..Settings::default()
                    },
                    42,
                    "server-rate".into(),
                    false,
                )
                .unwrap();
            let settings = &room.view().unwrap().settings;
            assert_eq!(settings.tick_hz, 21);
            assert_eq!(settings.ai_planning_interval_ticks, Some(3));
            assert!(settings.experimental_scaling);
            assert_eq!(
                settings.wheel_rotation,
                nfm_sim::legacy_physics::WheelRotation::CompressionWithStretch
            );
            assert!(settings.scheduled_roughness);
            assert!(settings.java_bug_fixes);
        }
    }
}
