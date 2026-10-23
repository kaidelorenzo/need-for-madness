//! Each room owns its authority and content loading on an independent worker.
use nfm_content::{RaceOptions, manifest::Manifest};
use nfm_net::{
    config::MatchConfig,
    lobby::Lobby,
    rooms::Room,
    server::{SERVER_POLL_INTERVAL, Server},
};
use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
struct Running {
    server: Server,
    options: RaceOptions,
}
struct HostedRoom {
    lobby: Lobby,
    running: Option<Running>,
    created: Instant,
    occupied: bool,
    last_spectator_update: Option<Instant>,
}

pub(super) struct RoomHandle {
    summary: Room,
    updates: Receiver<Room>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl RoomHandle {
    pub fn spawn(id: u64, lobby: Lobby, config: MatchConfig) -> Result<Self> {
        let mut room = HostedRoom {
            lobby,
            running: None,
            created: Instant::now(),
            occupied: false,
            last_spectator_update: None,
        };
        let summary = room.summary(id)?;
        let (sender, updates) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = std::thread::Builder::new()
            .name(format!("nfm-room-{id}"))
            .spawn(move || {
                while !stopping.load(Ordering::Relaxed) {
                    let result = (|| -> Result<bool> {
                        if !room.poll(Instant::now(), config)? {
                            return Ok(false);
                        }
                        match sender.try_send(room.summary(id)?) {
                            Ok(()) | Err(mpsc::TrySendError::Full(_)) => {}
                            Err(mpsc::TrySendError::Disconnected(_)) => return Ok(false),
                        }
                        Ok(true)
                    })();
                    match result {
                        Ok(true) => std::thread::sleep(SERVER_POLL_INTERVAL),
                        Ok(false) => break,
                        Err(error) => {
                            tracing::warn!(room = id, %error, "room closed");
                            break;
                        }
                    }
                }
            })?;
        Ok(Self {
            summary,
            updates,
            stop,
            worker: Some(worker),
        })
    }
    pub fn refresh(&mut self) -> bool {
        if let Ok(summary) = self.updates.try_recv() {
            self.summary = summary;
        }
        !self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }
    pub fn summary(&self) -> &Room {
        &self.summary
    }
}
impl Drop for RoomHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::warn!(room = self.summary.id, "room worker panicked");
        }
    }
}
impl HostedRoom {
    fn summary(&self, id: u64) -> Result<Room> {
        let view = self.lobby.view().ok_or("missing server room view")?;
        Ok(Room {
            id,
            key: view.room_key.clone().ok_or("server room requires a key")?,
            listed: view.listed,
            address: self.lobby.host_addr(),
            players: u16::try_from(view.members.len())?,
            capacity: u16::try_from(view.settings.capacity.get())?,
            stage: view.settings.stage,
            racing: self.running.is_some(),
        })
    }
    fn poll(&mut self, now: Instant, config: nfm_net::config::MatchConfig) -> Result<bool> {
        self.lobby.poll()?;
        let view = self.lobby.view().ok_or("missing server room view")?;
        self.occupied |= !view.members.is_empty();
        if self.occupied
            && self.lobby.connected_players() == 0
            && view.spectators.is_empty()
            && !self.lobby.has_rejoin_slots()
        {
            return Ok(false);
        }
        if view.members.is_empty()
            && view.spectators.is_empty()
            && !self.lobby.has_rejoin_slots()
            && (self.occupied || now.duration_since(self.created) > Duration::from_secs(30))
        {
            return Ok(false);
        }
        if let Some(bytes) = self.lobby.take_start_request() {
            let view = self.lobby.view().ok_or("missing room view")?;
            let humans = view.players()?;
            let options = Manifest::decode(&bytes, humans)?.local_options()?;
            if options.tick_hz != view.settings.tick_hz
                || options.bots != view.settings.bots
                || options.laps != view.settings.laps
            {
                return Err("start does not match room settings".into());
            }
            options.load(humans)?;
            let server = Server::with_socket(
                self.lobby.take_authority_socket()?,
                nfm_net::identity::new_nonce()?,
                nfm_net::config::MatchConfig {
                    players: humans,
                    ..config
                },
            )?;
            self.running = Some(Running { server, options });
            self.lobby.start(bytes)?;
        }
        self.lobby.accept_dedicated_commit();
        if self.lobby.returning() {
            self.running = None;
            self.lobby.resume()?;
        }
        if let Some(running) = &mut self.running {
            running.server.poll(now)?;
            if self
                .last_spectator_update
                .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(50))
                && !self.lobby.view().is_none_or(|v| v.spectators.is_empty())
                && let Some(snapshot) = running.server.snapshot()
            {
                let bytes = nfm_net::spectator::State::capture(&snapshot).encode()?;
                self.lobby.publish_spectator_state(snapshot.frame, bytes);
                self.last_spectator_update = Some(now);
            }
            if let Some(selections) = running.server.selections() {
                let humans = nfm_sim::roster::PlayerCount::new(selections.len())?;
                let options = running.options.with_players(&selections)?;
                let definition = options.load(humans)?;
                let manifest =
                    Manifest::pack(&options, humans, options.directory.as_deref())?.encode()?;
                running
                    .server
                    .publish_content((*definition).clone(), manifest)?;
            }
        }
        Ok(true)
    }
}
