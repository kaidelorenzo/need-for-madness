//! Each room owns its authority and content loading on an independent worker.
use nfm_content::{RaceOptions, manifest::Manifest};
use nfm_net::{config::MatchConfig, lobby::Lobby, rooms::Room, server::Server};
use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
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

pub(super) enum Command {
    Redirect(nfm_net::lobby::transfer::Destination),
    Activate,
}
pub(super) struct RoomHandle {
    drain: Arc<AtomicBool>,
    transfer: nfm_io::Receiver<nfm_net::lobby::transfer::Transfer>,
    commands: nfm_io::Sender<Command>,
    pub config: MatchConfig,
    pub forwarding: Option<nfm_net::lobby::transfer::Destination>,
    pub imported: Option<(u64, u64)>,
    summary: Room,
    updates: nfm_io::Receiver<Room>,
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
        let phase = if lobby.transferring() {
            RoomPhase::Staged
        } else {
            RoomPhase::Serving
        };
        let room = HostedRoom {
            lobby,
            running: None,
            created: Instant::now(),
            occupied: false,
            last_spectator_update: None,
        };
        let summary = room.summary(id, generation, public)?;
        let (sender, updates) = nfm_io::mailbox(1);
        let (transfer_sender, transfer) = nfm_io::mailbox(1);
        let (commands, requests) = nfm_io::mailbox(8);
        let drain = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let actor = RoomWorker {
            room,
            summary: summary.clone(),
            config,
            phase,
            returning_for_drain: false,
            updates: sender,
            transfers: transfer_sender,
            requests,
            draining: drain.clone(),
            stopping: stop.clone(),
        };
        let worker = std::thread::Builder::new()
            .name(format!("nfm-room-{id}"))
            .spawn(move || actor.run())?;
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
        self.commands.wake();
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
        self.commands.wake();
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::warn!(room = self.summary.id, "room worker panicked");
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum RoomPhase {
    Staged,
    Serving,
    Frozen,
    Forwarding(Instant),
}
/// The CPU worker owns all mutable room state. Socket actors communicate only
/// through bounded mailboxes; no simulation work runs on the Tokio I/O threads.
struct RoomWorker {
    room: HostedRoom,
    summary: Room,
    config: MatchConfig,
    phase: RoomPhase,
    returning_for_drain: bool,
    updates: nfm_io::Sender<Room>,
    transfers: nfm_io::Sender<nfm_net::lobby::transfer::Transfer>,
    requests: nfm_io::Receiver<Command>,
    draining: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
}
impl RoomWorker {
    fn run(mut self) {
        futures::executor::block_on(nfm_io::drive(
            || {
                if self.stopping.load(Ordering::Relaxed) {
                    return std::ops::ControlFlow::Break(());
                }
                match self.step() {
                    Ok(true) => std::ops::ControlFlow::Continue(
                        self.room
                            .running
                            .as_ref()
                            .map_or(Duration::from_millis(100), |r| {
                                r.server.next_wake(Instant::now())
                            }),
                    ),
                    Ok(false) => std::ops::ControlFlow::Break(()),
                    Err(error) => {
                        tracing::warn!(room=self.summary.id,%error,"room closed");
                        std::ops::ControlFlow::Break(())
                    }
                }
            },
            nfm_runtime::sleep,
        ));
    }
    fn step(&mut self) -> Result<bool> {
        while let Ok(command) = self.requests.try_recv() {
            match command {
                Command::Redirect(destination) => {
                    self.room.lobby.redirect_to(destination);
                    self.phase = RoomPhase::Forwarding(Instant::now() + Duration::from_secs(5));
                }
                Command::Activate => {
                    self.room.lobby.cancel_transfer();
                    self.phase = RoomPhase::Serving;
                }
            }
        }
        if !self.returning_for_drain
            && self.draining.load(Ordering::Relaxed)
            && self
                .room
                .running
                .as_ref()
                .and_then(|r| r.server.snapshot())
                .is_some_and(|s| s.race.outcome.is_finished())
            && !self.room.lobby.returning()
        {
            self.room.lobby.return_to_lobby()?;
            self.returning_for_drain = true;
        }
        if self.phase == RoomPhase::Staged {
            self.room.lobby.poll()?;
            return Ok(true);
        }
        if let RoomPhase::Forwarding(until) = self.phase {
            self.room.lobby.poll()?;
            // Reservations copied through an intermediate server are not live
            // connections and must not prevent its shutdown.
            return Ok(Instant::now() < until || self.room.lobby.has_control_connections());
        }
        if !self.room.poll(Instant::now(), self.config)? {
            return Ok(false);
        }
        if self.draining.load(Ordering::Relaxed)
            && self.room.running.is_none()
            && self.phase == RoomPhase::Serving
        {
            self.transfers
                .try_send(self.room.lobby.freeze_for_transfer()?)?;
            self.phase = RoomPhase::Frozen;
        }
        let next = self.room.summary(
            self.summary.id,
            self.summary.generation,
            self.summary.server,
        )?;
        if next != self.summary {
            match self.updates.try_send(next.clone()) {
                Ok(()) => self.summary = next,
                Err(async_channel::TrySendError::Full(_)) => {}
                Err(async_channel::TrySendError::Closed(_)) => return Ok(false),
            }
        }
        Ok(true)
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
