//! One persistent directory, independent room control channels, and one authority per race.
use crate::room::RoomHandle;
use nfm_content::RaceOptions;
use nfm_net::{
    lobby::{Lobby, Settings},
    rooms::Directory,
};
use std::{collections::BTreeMap, error::Error, net::SocketAddr};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub struct Service {
    directory: Directory,
    rooms: BTreeMap<u64, RoomHandle>,
    defaults: RaceOptions,
    config: nfm_config::Server,
    next: u64,
}
impl Service {
    /// # Errors
    /// Reports unavailable listening endpoints.
    pub fn bind(config: nfm_config::Server, defaults: RaceOptions) -> Result<Self> {
        Ok(Self {
            directory: Directory::bind(config.bind)?,
            rooms: BTreeMap::new(),
            defaults,
            config,
            next: 1,
        })
    }
    /// # Errors
    /// Reports socket inspection failures.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.directory.local_addr()?)
    }
    /// # Errors
    /// Reports directory listener failures; individual room failures remain isolated.
    pub fn poll(&mut self) -> Result<()> {
        self.rooms.retain(|_, room| room.refresh());
        let summaries = self.rooms.values().map(|r| r.summary().clone()).collect();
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
    fn create(&mut self, owner: u64, listed: bool) -> Result<u64> {
        if self.rooms.len() >= nfm_net::rooms::MAX_ROOMS {
            return Err("server room limit reached".into());
        }
        let key = format!(
            "{:016x}{:016x}",
            nfm_net::identity::new_nonce()?,
            nfm_net::identity::new_nonce()?
        );
        let bind = SocketAddr::new(self.config.bind.ip(), 0);
        let mut settings = Settings {
            capacity: self.config.capacity,
            tick_hz: self.defaults.tick_hz,
            bots: self.defaults.bots,
            laps: self.defaults.laps,
            ..Default::default()
        };
        if let Ok(stage) = self.defaults.stage.parse::<u8>() {
            settings.stage = stage;
        }
        let lobby = if self.config.bind.port() != 0 {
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
                .ok_or("no free room ports; open the next 64 TCP/UDP ports after the server port")?
        } else {
            Lobby::dedicated(bind, settings, owner, key, listed)?
        };
        let id = self.next;
        self.next += 1;
        let runtime = nfm_net::config::MatchConfig {
            players: self.config.capacity,
            routing: self.config.route,
            input_window: self.config.input_window_ms,
        };
        self.rooms
            .insert(id, RoomHandle::spawn(id, lobby, runtime)?);
        tracing::info!(room = id, "room created");
        Ok(id)
    }
}
