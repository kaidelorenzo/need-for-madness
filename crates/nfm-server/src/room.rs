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
        mpsc::{self, Receiver, SyncSender},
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
    forward_until: Option<Instant>,
    last_spectator_update: Option<Instant>,
}

pub(super) enum Command {
    Redirect(nfm_net::lobby::transfer::Destination),
    Activate,
}
pub(super) struct RoomHandle {
    drain: Arc<AtomicBool>,
    transfer: Receiver<nfm_net::lobby::transfer::Transfer>,
    commands: SyncSender<Command>,
    pub config: MatchConfig,
    pub forwarding: Option<nfm_net::lobby::transfer::Destination>,
    pub imported: Option<(u64, u64)>,
    summary: Room,
    updates: Receiver<Room>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl RoomHandle {
    pub fn spawn(
        id: u64,
        generation: u64,
        public: std::net::SocketAddr,
        lobby: Lobby,
        config: MatchConfig,
    ) -> Result<Self> {
        let mut admitted = !lobby.transferring();
        let mut room = HostedRoom {
            lobby,
            running: None,
            created: Instant::now(),
            occupied: false,
            forward_until: None,
            last_spectator_update: None,
        };
        let summary = room.summary(id, generation, public)?;
        let (sender, updates) = mpsc::sync_channel(1);
        let (transfer_sender, transfer) = mpsc::sync_channel(1);
        let (commands, requests) = mpsc::sync_channel(8);
        let drain = Arc::new(AtomicBool::new(false));
        let draining = drain.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = std::thread::Builder::new()
            .name(format!("nfm-room-{id}"))
            .spawn(move || {
                let mut frozen = false;
                let mut forwarding = false;
                let mut returning_for_drain = false;
                while !stopping.load(Ordering::Relaxed) {
                    while let Ok(command) = requests.try_recv() {
                        match command {
                            Command::Redirect(destination) => {
                                room.lobby.redirect_to(destination);
                                room.forward_until = Some(Instant::now() + Duration::from_secs(5));
                                forwarding = true;
                            }
                            Command::Activate => {
                                room.lobby.cancel_transfer();
                                admitted = true;
                                frozen = false;
                            }
                        }
                    }
                    let result = (|| -> Result<bool> {
                        if !returning_for_drain
                            && draining.load(Ordering::Relaxed)
                            && room
                                .running
                                .as_ref()
                                .and_then(|r| r.server.snapshot())
                                .is_some_and(|s| s.race.outcome.is_finished())
                            && !room.lobby.returning()
                        {
                            room.lobby.return_to_lobby()?;
                            returning_for_drain = true;
                        }
                        if !admitted {
                            room.lobby.poll()?;
                            return Ok(true);
                        }
                        if !room.poll(Instant::now(), config)? {
                            return Ok(false);
                        }
                        if draining.load(Ordering::Relaxed)
                            && room.running.is_none()
                            && !frozen
                            && !forwarding
                        {
                            let state = room.lobby.freeze_for_transfer()?;
                            transfer_sender.try_send(state)?;
                            frozen = true;
                        }
                        match sender.try_send(room.summary(id, generation, public)?) {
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
            drain,
            transfer,
            commands,
            config,
            forwarding: None,
            imported: None,
            summary,
            updates,
            stop,
            worker: Some(worker),
        })
    }
    pub fn drain(&self) {
        self.drain.store(true, Ordering::Relaxed);
    }
    pub fn take_transfer(&self) -> Option<nfm_net::lobby::transfer::Transfer> {
        self.transfer.try_recv().ok()
    }
    pub fn command(&mut self, command: Command) -> Result<()> {
        let destination = match &command {
            Command::Redirect(destination) => Some(*destination),
            Command::Activate => None,
        };
        self.commands.try_send(command)?;
        if let Some(destination) = destination {
            self.forwarding = Some(destination);
        }
        Ok(())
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
    fn summary(&self, id: u64, generation: u64, public: std::net::SocketAddr) -> Result<Room> {
        let view = self.lobby.view().ok_or("missing server room view")?;
        Ok(Room {
            id,
            generation,
            server: public,
            key: view.room_key.clone().ok_or("server room requires a key")?,
            listed: view.listed,
            address: {
                let mut address = self.lobby.host_addr();
                if address.ip().is_unspecified() {
                    address.set_ip(public.ip());
                }
                address
            },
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
        let forwarding_grace = self.forward_until.is_some_and(|until| now < until);
        if self.forward_until.is_some() {
            // Imported ghost spectators are reservations, not live clients.
            // Keep actual waiting joins alive, but do not let copied roster
            // entries prevent a forwarding instance from completing shutdown.
            return Ok(forwarding_grace || self.lobby.has_control_connections());
        }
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
