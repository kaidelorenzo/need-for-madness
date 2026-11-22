//! Each room task owns its lobby and synchronous authority on the shared runtime.
mod prepare;
use futures::{FutureExt, Stream, future::select};
use nfm_content::RaceOptions;
use nfm_io::Ready;
use nfm_net::{config::MatchConfig, lobby::Lobby, rooms::Room, server::Server};
use std::{
    error::Error,
    pin::Pin,
    task::{Context, Poll},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
struct Running {
    server: Server,
    options: RaceOptions,
    cached: Option<(nfm_sim::definition::RaceDefinition, Vec<u8>)>,
    publication: Option<prepare::Publication>,
}
struct HostedRoom {
    lobby: Lobby,
    running: Option<Running>,
    starting: Option<prepare::Start>,
    created: Instant,
    occupied: bool,
    last_spectator_update: Option<Instant>,
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Redirect(nfm_net::lobby::transfer::Destination),
    Activate,
}
pub(super) struct RoomHandle {
    transfer: Pin<Box<async_channel::Receiver<nfm_net::lobby::transfer::Transfer>>>,
    commands: async_channel::Sender<Command>,
    drain: async_channel::Sender<()>,
    pub config: MatchConfig,
    pub forwarding: Option<nfm_net::lobby::transfer::Destination>,
    pub imported: Option<(u64, u64)>,
    summary: Room,
    pending_transfer: Option<nfm_net::lobby::transfer::Transfer>,
    updates: Pin<Box<async_channel::Receiver<Room>>>,
    task: Option<nfm_runtime::Task<()>>,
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
            starting: None,
            created: Instant::now(),
            occupied: false,
            last_spectator_update: None,
        };
        let summary = room.summary(id, generation, public)?;
        let (sender, updates) = async_channel::bounded(1);
        let (transfer_sender, transfer) = async_channel::bounded(1);
        let (commands, requests) = async_channel::bounded(8);
        let (drain, draining) = async_channel::bounded(1);
        let actor = RoomTask {
            room,
            summary: summary.clone(),
            config,
            phase,
            returning_for_drain: false,
            updates: sender,
            transfers: transfer_sender,
            requests: Box::pin(requests),
            draining: false,
            drain: Box::pin(draining),
        };
        let task = nfm_runtime::spawn(
            std::panic::AssertUnwindSafe(actor.run())
                .catch_unwind()
                .map(move |result| {
                    if result.is_err() {
                        tracing::warn!(room = id, "room task panicked");
                    }
                }),
        )?;
        Ok(Self {
            transfer: Box::pin(transfer),
            commands,
            drain,
            config,
            forwarding: None,
            imported: None,
            summary,
            pending_transfer: None,
            updates: Box::pin(updates),
            task: Some(task),
        })
    }
    pub fn drain(&self) {
        // A separate one-message channel makes drain idempotent and reliable
        // even when the ordinary command queue is full.
        let _ = self.drain.try_send(());
    }
    pub fn take_transfer(&mut self) -> Option<nfm_net::lobby::transfer::Transfer> {
        self.pending_transfer
            .take()
            .or_else(|| self.transfer.try_recv().ok())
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
        self.task
            .as_mut()
            .is_some_and(|task| task.now_or_never().is_none())
    }
    pub fn summary(&self) -> &Room {
        &self.summary
    }
}
impl Ready for RoomHandle {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let mut ready = false;
        if let Poll::Ready(Some(summary)) = self.updates.as_mut().poll_next(cx) {
            self.summary = summary;
            ready = true;
        }
        if self.pending_transfer.is_none()
            && let Poll::Ready(Some(transfer)) = self.transfer.as_mut().poll_next(cx)
        {
            self.pending_transfer = Some(transfer);
            ready = true;
        }
        if self
            .task
            .as_mut()
            .is_some_and(|task| task.poll_unpin(cx).is_ready())
        {
            self.task = None;
            ready = true;
        }
        if ready {
            Poll::Ready(())
        } else {
            Poll::Pending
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
/// One task owns all mutable room state; simulation steps never await.
struct RoomTask {
    room: HostedRoom,
    summary: Room,
    config: MatchConfig,
    phase: RoomPhase,
    returning_for_drain: bool,
    updates: async_channel::Sender<Room>,
    transfers: async_channel::Sender<nfm_net::lobby::transfer::Transfer>,
    requests: Pin<Box<async_channel::Receiver<Command>>>,
    draining: bool,
    drain: Pin<Box<async_channel::Receiver<()>>>,
}
impl RoomTask {
    async fn run(mut self) {
        loop {
            // Errors are consumed before awaiting; domain code stays synchronous.
            match self.step() {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    tracing::warn!(room=self.summary.id,%error,"room closed");
                    return;
                }
            }
            self.report_performance();
            let delay = self
                .room
                .running
                .as_ref()
                .map_or(Duration::from_millis(100), |r| {
                    r.server.next_wake(Instant::now())
                });
            let activity = futures::future::poll_fn(|cx| {
                // Stream polling registers this task directly with the channel.
                if !self.draining && self.drain.as_mut().poll_next(cx).is_ready() {
                    self.draining = true;
                    return Poll::Ready(true);
                }
                if let Poll::Ready(command) = self.requests.as_mut().poll_next(cx) {
                    match command {
                        Some(command) => self.apply(command),
                        None => return Poll::Ready(false),
                    }
                    return Poll::Ready(true);
                }
                let mut ready = self.room.lobby.poll_ready(cx).is_ready();
                if let Some(running) = &mut self.room.running {
                    ready |= running.server.poll_ready(cx).is_ready();
                    if let Some(publication) = &mut running.publication {
                        ready |= publication.worker.poll_ready(cx).is_ready();
                    }
                }
                if let Some(starting) = &mut self.room.starting {
                    ready |= starting.worker.poll_ready(cx).is_ready();
                }
                if ready {
                    Poll::Ready(true)
                } else {
                    Poll::Pending
                }
            });
            let timer = nfm_runtime::sleep(delay);
            futures::pin_mut!(activity, timer);
            if let futures::future::Either::Left((false, _)) = select(activity, timer).await {
                return;
            }
            nfm_runtime::yield_now().await;
        }
    }
    fn report_performance(&mut self) {
        let Some(running) = &mut self.room.running else {
            return;
        };
        let Some(stats) = running.server.take_performance(Instant::now()) else {
            return;
        };
        let period = Duration::from_secs(1) / running.options.tick_hz;
        // Keep the same fields at both levels without maintaining two summaries.
        macro_rules! report {
            ($level:ident) => {
                tracing::$level!(target: "nfm_server::performance",
                    room = self.summary.id,
                    tick_hz = running.options.tick_hz,
                    interval_s = stats.interval.as_secs_f64(),
                    ticks = stats.ticks,
                    tick_work_ms_total = stats.work.as_secs_f64() * 1000.0,
                    max_tick_work_ms = stats.max_tick_work.as_secs_f64() * 1000.0,
                    tick_work_percent = 100.0 * stats.work.as_secs_f64() / stats.interval.as_secs_f64(),
                    lateness_ms_total = stats.lateness.as_secs_f64() * 1000.0,
                    max_lateness_ms = stats.max_lateness.as_secs_f64() * 1000.0,
                    overdue_ticks = stats.overdue_ticks,
                    catch_up_batches = stats.catch_up_batches,
                    single_tick_batches = stats.single_tick_batches,
                    double_tick_batches = stats.double_tick_batches,
                    larger_tick_batches = stats.larger_tick_batches,
                    max_ticks_per_batch = stats.max_ticks_per_batch,
                    max_backlog_ticks = stats.max_backlog,
                    backlog_ticks = stats.backlog,
                    "simulation timing"
                );
            };
        }
        if stats.is_degraded(period) {
            report!(warn);
        } else {
            report!(debug);
        }
    }
    fn apply(&mut self, command: Command) {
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
    fn step(&mut self) -> Result<bool> {
        self.draining |= self.drain.try_recv().is_ok();
        while let Ok(command) = self.requests.try_recv() {
            self.apply(command);
        }
        if !self.returning_for_drain
            && self.draining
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
        if self.draining
            && self.room.running.is_none()
            && self.room.starting.is_none()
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
                let mut address = self.lobby.host_addr().socket()?;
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
        self.poll_start(config)?;
        self.lobby.accept_dedicated_commit();
        if self.lobby.returning() {
            self.running = None;
            self.lobby.resume()?;
        }
        self.poll_running(now)?;
        Ok(true)
    }
    fn poll_start(&mut self, config: nfm_net::config::MatchConfig) -> Result<()> {
        if let Some(bytes) = self.lobby.take_start_request() {
            if self.starting.is_some() {
                self.notice_owner("Race content is already being prepared");
            } else {
                let view = self.lobby.view().ok_or("missing room view")?.clone();
                self.starting = Some(prepare::Start::new(view, bytes)?);
            }
        }
        if let Some(result) = self.starting.as_mut().and_then(|job| job.worker.take()) {
            let job = self.starting.take().unwrap();
            let ready = match result {
                Ok(Ok(ready)) => ready,
                Ok(Err(error)) => {
                    tracing::warn!(%error, "race content preparation failed");
                    self.notice_owner("Unable to prepare race content; check server logs");
                    return Ok(());
                }
                Err(error) => {
                    tracing::warn!(%error, "race content worker failed");
                    self.notice_owner("Unable to prepare race content; check server logs");
                    return Ok(());
                }
            };
            if self.lobby.view() != Some(&job.view) || !job.view.can_start() {
                self.notice_owner("Room changed while preparing; please start again");
                return Ok(());
            }
            let humans = job.view.players()?;
            let server = Server::with_socket(
                self.lobby.take_authority_socket()?,
                nfm_net::identity::new_nonce()?,
                nfm_net::config::MatchConfig {
                    players: humans,
                    ..config
                },
            )?;
            self.lobby.start(ready.lobby_manifest)?;
            self.running = Some(Running {
                server,
                options: ready.options,
                cached: Some((ready.definition, ready.publication)),
                publication: None,
            });
        }
        Ok(())
    }
    fn poll_running(&mut self, now: Instant) -> Result<()> {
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
            if let Some(result) = running
                .publication
                .as_mut()
                .and_then(|job| job.worker.take())
            {
                let job = running.publication.take().unwrap();
                if running.server.selections().as_ref() == Some(&job.selections) {
                    let (definition, manifest) = result?.map_err(std::io::Error::other)?;
                    running.server.publish_content(definition, manifest)?;
                }
            }
            if running.publication.is_none()
                && let Some(selections) = running.server.selections()
            {
                let options = running.options.with_players(&selections)?;
                if options == running.options
                    && let Some((definition, manifest)) = running.cached.take()
                {
                    running.server.publish_content(definition, manifest)?;
                } else {
                    running.cached = None;
                    running.publication = Some(prepare::Publication::new(
                        running.options.clone(),
                        selections,
                    )?);
                }
            }
        }
        Ok(())
    }
    fn notice_owner(&mut self, message: &str) {
        if let Err(error) = self.lobby.notice_owner(message) {
            tracing::debug!(%error, "unable to deliver room notice");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dropping_a_room_cancels_its_task_and_releases_both_endpoints() {
        let lobby = Lobby::dedicated(
            "127.0.0.1:0".parse().unwrap(),
            nfm_net::lobby::Settings::default(),
            42,
            "cancellation-test-room".into(),
            false,
        )
        .unwrap();
        let address = lobby.host_addr().socket().unwrap();
        let room = RoomHandle::spawn(1, 1, address, lobby, MatchConfig::default()).unwrap();
        drop(room);
        nfm_runtime::block_on(async {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if let Ok(_tcp) = std::net::TcpListener::bind(address)
                    && let Ok(_udp) = std::net::UdpSocket::bind(address)
                {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "cancelled room retained its sockets"
                );
                nfm_runtime::sleep(Duration::from_millis(1)).await;
            }
        })
        .unwrap();
    }
}
