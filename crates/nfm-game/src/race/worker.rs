//! One simulation owner; the main world only submits controls and receives views.
#[cfg(test)]
mod tests;
use bevy::log::tracing::instrument::WithSubscriber;
use futures::{FutureExt, select};
use nfm_net::{connection::Connection, diagnostics::Diagnostics, session::SessionView};
use nfm_sim::{
    input::Input,
    race::{Simulation, Snapshot},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

// A stalled client must fail visibly rather than silently discard tick inputs or
// grow an unbounded queue. This is transport capacity, not an AI work budget.
const CAPACITY: usize = 256;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Performance {
    pub queued_commands: usize,
    pub last_work_ms: f64,
    pub snapshot_age_ms: f64,
}

enum Command {
    Step(Input),
    Disconnect(u8),
    #[cfg(test)]
    Poll,
    #[cfg(test)]
    Panic,
}
enum Backend {
    Offline(Box<Simulation>),
    Network(Connection),
}

struct Update {
    pub snapshot: Snapshot,
    previous: Snapshot,
    work: std::time::Duration,
    pub published: Instant,
    ready: bool,
    diagnostics: Option<Diagnostics>,
    confirmed: Option<u32>,
    official: Option<Snapshot>,
    history: Vec<Arc<Snapshot>>,
    #[cfg(test)]
    computed_on: std::thread::ThreadId,
}

pub(crate) struct Worker {
    commands: async_channel::Sender<Command>,
    updates: async_channel::Receiver<Result<Update, String>>,
    _task: Option<nfm_runtime::Task<()>>,
    view: Update,
    history: BTreeMap<u32, Arc<Snapshot>>,
    history_cursor: Arc<AtomicU32>,
    player: Option<usize>,
    disconnected: BTreeSet<u8>,
}

impl Backend {
    fn view(&self, previous: Option<u32>, initial: &Snapshot) -> Update {
        match self {
            Self::Offline(simulation) => {
                let snapshot = simulation.snapshot();
                Update {
                    published: Instant::now(),
                    ready: true,
                    diagnostics: None,
                    confirmed: snapshot.frame.checked_sub(1),
                    official: None,
                    history: vec![Arc::new(snapshot.clone())],
                    previous: snapshot.clone(),
                    work: std::time::Duration::ZERO,
                    snapshot,
                    #[cfg(test)]
                    computed_on: std::thread::current().id(),
                }
            }
            Self::Network(connection) => {
                let Some(session) = connection.session() else {
                    return Update {
                        snapshot: initial.clone(),
                        previous: initial.clone(),
                        work: std::time::Duration::ZERO,
                        published: Instant::now(),
                        ready: false,
                        diagnostics: connection.diagnostics(),
                        confirmed: None,
                        official: None,
                        history: Vec::new(),
                        #[cfg(test)]
                        computed_on: std::thread::current().id(),
                    };
                };
                let confirmed = session.confirmed_through();
                let history = confirmed.map_or_else(Vec::new, |frame| {
                    let end = frame.saturating_add(1);
                    let start = previous
                        .map_or(0, |frame| frame.saturating_add(2))
                        .max(end.saturating_sub(255));
                    (start..=end)
                        .filter_map(|frame| session.confirmed_snapshot(frame).map(Arc::new))
                        .collect()
                });
                Update {
                    previous: initial.clone(),
                    work: std::time::Duration::ZERO,
                    snapshot: session.snapshot(),
                    published: Instant::now(),
                    ready: connection.ready(),
                    diagnostics: connection.diagnostics(),
                    confirmed,
                    official: session.official_snapshot().cloned(),
                    history,
                    #[cfg(test)]
                    computed_on: std::thread::current().id(),
                }
            }
        }
    }
    async fn wait(&mut self) {
        match self {
            Self::Offline(_) => futures::future::pending::<()>().await,
            Self::Network(connection) => nfm_io::ready(connection).await,
        }
    }
    fn poll(&mut self) -> nfm_net::Result<()> {
        if let Self::Network(connection) = self {
            connection.poll()?;
        }
        Ok(())
    }
    fn apply(&mut self, command: Command) -> nfm_net::Result<()> {
        match (self, command) {
            (Self::Offline(simulation), Command::Step(input)) => simulation.step([input]),
            (Self::Network(connection), Command::Step(input)) => {
                connection.advance(input)?;
            }
            (Self::Network(connection), Command::Disconnect(player)) => {
                connection.disconnect_player(player)?;
            }
            (Self::Offline(_), Command::Disconnect(_)) => {}
            #[cfg(test)]
            (_, Command::Poll) => {}
            #[cfg(test)]
            (_, Command::Panic) => panic!("worker failure fixture"),
        }
        Ok(())
    }
}

impl Backend {
    async fn run(
        mut self,
        initial: Snapshot,
        mut confirmed: Option<u32>,
        mut retained: BTreeMap<u32, Arc<Snapshot>>,
        history_cursor: Arc<AtomicU32>,
        incoming: async_channel::Receiver<Command>,
        output: async_channel::Sender<Result<Update, String>>,
    ) {
        let mut current = initial.clone();
        let mut previous = initial.clone();
        let mut published = Instant::now();
        let mut work = std::time::Duration::ZERO;
        loop {
            let network = matches!(self, Self::Network(_));
            let maintenance = async {
                if network {
                    nfm_runtime::sleep(std::time::Duration::from_millis(50)).await;
                } else {
                    futures::future::pending::<()>().await;
                }
            };
            let command = select! {
                command = incoming.recv().fuse() => match command {
                    Ok(command) => Some(command),
                    Err(_) => break,
                },
                () = self.wait().fuse() => None,
                () = maintenance.fuse() => None,
            };
            let stepping = matches!(command, Some(Command::Step(_)));
            let started = Instant::now();
            // Both network processing and simulation stay off the frame thread.
            let result = self
                .poll()
                .and_then(|()| command.map_or(Ok(()), |command| self.apply(command)));
            let mut update = result
                .map(|()| self.view(confirmed, &initial))
                .map_err(|error| error.to_string());
            if let Ok(view) = &mut update {
                confirmed = view.confirmed;
                for snapshot in view.history.drain(..) {
                    retained.insert(snapshot.frame, snapshot);
                }
                while retained.len() > CAPACITY {
                    retained.pop_first();
                }
                // The latest-value channel may replace an unread update. Keep
                // sending unacknowledged confirmed snapshots until received.
                let first = history_cursor.load(Ordering::Relaxed);
                view.history = retained
                    .range(first..)
                    .map(|(_, snapshot)| snapshot.clone())
                    .collect();
                if view.snapshot.frame == current.frame {
                    current = view.snapshot.clone();
                } else {
                    previous = if view.snapshot.race.restart.round == current.race.restart.round {
                        current.clone()
                    } else {
                        view.snapshot.clone()
                    };
                    current = view.snapshot.clone();
                    published = view.published;
                }
                if stepping {
                    work = started.elapsed();
                }
                view.work = work;
                view.previous = previous.clone();
                view.published = published;
            }
            let failed = update.is_err();
            if output.force_send(update).is_err() || failed {
                break;
            }
            nfm_runtime::yield_now().await;
        }
    }
}

impl Worker {
    pub fn offline(simulation: Box<Simulation>) -> Self {
        let initial = simulation.snapshot();
        Self::new(Backend::Offline(simulation), initial)
    }
    pub fn network(connection: Connection, initial: Snapshot) -> Self {
        Self::new(Backend::Network(connection), initial)
    }
    fn new(backend: Backend, initial: Snapshot) -> Self {
        let player = match &backend {
            Backend::Offline(_) => Some(0),
            Backend::Network(connection) => connection.player().map(usize::from),
        };
        let mut view = backend.view(None, &initial);
        let history: BTreeMap<_, _> = view
            .history
            .drain(..)
            .map(|snapshot| (snapshot.frame, snapshot))
            .collect();
        let confirmed = view.confirmed;
        let history_cursor = Arc::new(AtomicU32::new(
            history
                .last_key_value()
                .map_or(0, |(&frame, _)| frame.saturating_add(1)),
        ));
        let (commands, incoming) = async_channel::bounded(CAPACITY);
        let (output, updates) = async_channel::bounded(1);
        let errors = output.clone();
        let panic_errors = errors.clone();
        let task = nfm_runtime::spawn(
            AssertUnwindSafe(backend.run(
                initial,
                confirmed,
                history.clone(),
                history_cursor.clone(),
                incoming,
                output,
            ))
            .catch_unwind()
            .map(move |result| {
                if let Err(panic) = result {
                    let detail = panic
                        .downcast_ref::<String>()
                        .map(String::as_str)
                        .or_else(|| panic.downcast_ref::<&str>().copied())
                        .unwrap_or("unknown panic");
                    let _ = panic_errors
                        .force_send(Err(format!("Simulation worker panicked: {detail}")));
                }
            })
            .with_current_subscriber(),
        );
        let task = match task {
            Ok(task) => Some(task),
            Err(error) => {
                let _ =
                    errors.force_send(Err(format!("Could not start simulation worker: {error}")));
                None
            }
        };
        Self {
            commands,
            updates,
            _task: task,
            view,
            history,
            history_cursor,
            player,
            disconnected: BTreeSet::new(),
        }
    }
    pub fn ready(&self) -> bool {
        self.view.ready
    }
    pub fn player(&self) -> Option<usize> {
        self.player
    }
    pub fn network_diagnostics(&self) -> Option<Diagnostics> {
        self.view.diagnostics.clone()
    }
    pub fn performance(&self) -> Performance {
        Performance {
            queued_commands: self.commands.len(),
            last_work_ms: self.view.work.as_secs_f64() * 1000.0,
            snapshot_age_ms: self.view.published.elapsed().as_secs_f64() * 1000.0,
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.view.snapshot.clone()
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped presentation fraction"
    )]
    pub fn interpolation(&self, hz: u32) -> f32 {
        (self.view.published.elapsed().as_secs_f64() * f64::from(hz)).clamp(0.0, 1.0) as f32
    }
    pub fn step(&self, input: Input) -> Result<(), String> {
        self.submit(Command::Step(input))
    }
    pub fn disconnect_player(&mut self, player: u8) -> Result<(), String> {
        if !self.disconnected.contains(&player) {
            self.submit(Command::Disconnect(player))?;
            self.disconnected.insert(player);
        }
        Ok(())
    }
    fn submit(&self, command: Command) -> Result<(), String> {
        self.commands
            .try_send(command)
            .map_err(|error| match error {
                async_channel::TrySendError::Full(_) => {
                    "Simulation cannot keep up: input queue is full".to_owned()
                }
                async_channel::TrySendError::Closed(_) => "Simulation worker stopped".to_owned(),
            })
    }
    pub fn receive(&mut self) -> Option<Result<(Snapshot, Snapshot), String>> {
        let update = match self.updates.try_recv() {
            Ok(update) => update,
            Err(async_channel::TryRecvError::Empty) => return None,
            Err(async_channel::TryRecvError::Closed) => {
                return Some(Err("Simulation worker stopped".to_owned()));
            }
        };
        Some(update.map(|mut view| {
            if view.snapshot.frame == self.view.snapshot.frame {
                view.published = self.view.published;
            }
            let first = self.history_cursor.load(Ordering::Relaxed);
            for snapshot in view
                .history
                .drain(..)
                .filter(|snapshot| snapshot.frame >= first)
            {
                self.history.insert(snapshot.frame, snapshot);
            }
            if let Some((&frame, _)) = self.history.last_key_value() {
                self.history_cursor
                    .store(frame.saturating_add(1), Ordering::Relaxed);
            }
            while self.history.len() > CAPACITY {
                self.history.pop_first();
            }
            let snapshot = view.snapshot.clone();
            let previous = view.previous.clone();
            self.view = view;
            (previous, snapshot)
        }))
    }
    pub fn history(&self) -> impl Iterator<Item = &Snapshot> {
        self.history.values().map(AsRef::as_ref)
    }
}

impl SessionView for Worker {
    fn diagnostics(&self) -> Diagnostics {
        self.view.diagnostics.clone().unwrap_or_default()
    }
    fn snapshot(&self) -> Snapshot {
        self.snapshot()
    }
    fn confirmed_through(&self) -> Option<u32> {
        self.view.confirmed
    }
    fn confirmed_snapshot(&self, frame: u32) -> Option<Snapshot> {
        self.history
            .get(&frame)
            .map(|snapshot| snapshot.as_ref().clone())
    }
    fn official_snapshot(&self) -> Option<&Snapshot> {
        self.view.official.as_ref()
    }
}
