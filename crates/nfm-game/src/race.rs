//! Application lifecycle, hardware input, and simulation scheduling.
// Bevy system parameters are supplied by the scheduler.
#![allow(clippy::needless_pass_by_value)]
mod controls;
pub(crate) mod startup;
mod worker;
use crate::content::{CarAsset, SelectionPaths, StageAsset};
use crate::input::{LocalInput, RestartRequest};
use bevy::prelude::*;
pub(super) use controls::update as handle_controls;
pub(super) use controls::{PauseAction, PauseChoice, PausePage, RaceUi};
use nfm_net::{connection::Connection, session::SessionView};
use nfm_sim::race::{Simulation, Snapshot};
pub(super) use startup::{RacePhase, RaceSettings, StartupStatus};
use std::{path::PathBuf, sync::Arc};
#[derive(Resource, Default)]
pub(super) struct LocalPlayer(pub nfm_sim::player::PlayerSelection);
#[derive(Resource)]
pub(super) struct Race {
    pub(super) mode: Mode,
    pub(super) previous: Snapshot,
    pub(super) current: Snapshot,
    pub(super) error: Option<String>,
    pub(super) definition: Arc<nfm_sim::definition::RaceDefinition>,
    pub(super) start: StartSequence,
}
pub(super) enum Mode {
    Offline(worker::Worker),
    Network(worker::Worker),
    Spectating {
        received: std::time::Instant,
        interval: f32,
    },
}
impl Race {
    pub(super) fn background_performance(&self) -> Option<worker::Performance> {
        self.mode.worker().map(worker::Worker::performance)
    }
    pub(super) fn is_spectator(&self) -> bool {
        matches!(self.mode, Mode::Spectating { .. })
    }
    pub(super) fn interpolation(&self) -> f32 {
        match self.mode {
            Mode::Spectating { received, interval } => {
                (received.elapsed().as_secs_f32() / interval).clamp(0.0, 1.0)
            }
            Mode::Offline(ref worker) | Mode::Network(ref worker) => {
                worker.interpolation(self.definition.tick_hz())
            }
        }
    }
    pub(super) fn receive_spectator(&mut self, bytes: &[u8]) -> nfm_net::Result<()> {
        if !self.is_spectator() {
            return Err(nfm_net::Error::MatchChanged);
        }
        let mut next = self.current.clone();
        if nfm_net::spectator::State::apply(bytes, &mut next)? {
            let ticks = next.frame.saturating_sub(self.current.frame).max(1);
            self.previous = std::mem::replace(&mut self.current, next);
            self.mode = Mode::Spectating {
                received: std::time::Instant::now(),
                interval: (f32::from(u16::try_from(ticks).unwrap_or(u16::MAX))
                    / f32::from(u16::try_from(self.definition.tick_hz()).unwrap_or(240)))
                .clamp(0.001, 0.25),
            };
            self.start = StartSequence::Running;
        }
        Ok(())
    }
    /// Only confirmed network state can supply official results.
    pub(super) fn official_snapshot(&self) -> Option<&Snapshot> {
        match &self.mode {
            Mode::Offline(_) | Mode::Spectating { .. } => Some(&self.current),
            Mode::Network(_) => self.mode.session().and_then(SessionView::official_snapshot),
        }
    }
    pub(super) fn start_label(&self) -> Option<String> {
        self.current
            .race
            .restart
            .label(self.definition.tick_hz())
            .or_else(|| self.start.label(self.definition.tick_hz()))
    }
    pub(super) fn local_wasted(&self) -> bool {
        let local = self.mode.player().unwrap_or(0);
        self.official_snapshot()
            .and_then(|snapshot| snapshot.cars.get(local))
            .is_some_and(|car| car.physics.is_destroyed())
    }
    pub(super) fn viewed_player(&self, selected: Option<nfm_sim::race::PlayerId>) -> usize {
        let local = self.mode.player().unwrap_or(0);
        selected
            .filter(|_| self.local_wasted() || self.is_spectator())
            .map(|id| usize::from(id.0))
            .filter(|&slot| slot < self.current.cars.len())
            .unwrap_or(local)
    }
    pub(super) fn is_finished(&self) -> bool {
        match &self.mode {
            Mode::Offline(_) | Mode::Spectating { .. } => self.current.race.outcome.is_finished(),
            Mode::Network(_) => self.mode.session().is_some_and(SessionView::is_finished),
        }
    }
}

impl Mode {
    pub(super) fn diagnostics(&self) -> Option<nfm_net::diagnostics::Diagnostics> {
        match self {
            Self::Offline(_) | Self::Spectating { .. } => None,
            Self::Network(worker) => worker.network_diagnostics(),
        }
    }
    pub(super) fn session(&self) -> Option<&dyn SessionView> {
        match self {
            Self::Offline(_) | Self::Spectating { .. } => None,
            Self::Network(worker) => Some(worker),
        }
    }
    pub(super) fn player(&self) -> Option<usize> {
        match self {
            Self::Offline(_) => Some(0),
            Self::Spectating { .. } => None,
            Self::Network(worker) => worker.player(),
        }
    }
    pub(super) fn ready(&self) -> bool {
        match self {
            Self::Offline(_) | Self::Spectating { .. } => true,
            Self::Network(connection) => connection.ready(),
        }
    }
    fn worker(&self) -> Option<&worker::Worker> {
        match self {
            Self::Offline(worker) | Self::Network(worker) => Some(worker),
            Self::Spectating { .. } => None,
        }
    }
    fn worker_mut(&mut self) -> Option<&mut worker::Worker> {
        match self {
            Self::Offline(worker) | Self::Network(worker) => Some(worker),
            Self::Spectating { .. } => None,
        }
    }
    fn advance(&self, input: nfm_sim::input::Input) -> Result<(), String> {
        self.worker().map_or(Ok(()), |worker| worker.step(input))
    }
    fn snapshot(&self) -> Option<Snapshot> {
        self.worker().map(worker::Worker::snapshot)
    }
    pub(super) fn offline(simulation: Simulation) -> Self {
        Self::Offline(worker::Worker::offline(Box::new(simulation)))
    }
    pub(super) fn network(connection: Connection, initial: Snapshot) -> Self {
        Self::Network(worker::Worker::network(connection, initial))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StartSequence {
    Waiting,
    Countdown { ticks_left: u32 },
    Go { ticks_left: u32 },
    Running,
}
impl StartSequence {
    fn new(online: bool, tick_hz: u32) -> Self {
        if online {
            Self::Waiting
        } else {
            Self::Countdown {
                ticks_left: tick_hz * 3,
            }
        }
    }

    fn advance(&mut self, ready: bool, tick_hz: u32) -> bool {
        match self {
            Self::Waiting if ready => {
                *self = Self::Countdown {
                    ticks_left: tick_hz * 3,
                };
                false
            }
            Self::Waiting => false,
            Self::Countdown { ticks_left } if *ticks_left > 1 => {
                *ticks_left -= 1;
                false
            }
            Self::Countdown { .. } => {
                *self = Self::Go {
                    ticks_left: tick_hz,
                };
                true
            }
            Self::Go { ticks_left } if *ticks_left > 1 => {
                *ticks_left -= 1;
                true
            }
            Self::Go { .. } => {
                *self = Self::Running;
                true
            }
            Self::Running => true,
        }
    }

    pub(super) fn label(self, tick_hz: u32) -> Option<String> {
        match self {
            Self::Waiting | Self::Running => None,
            Self::Countdown { ticks_left } => {
                Some(((ticks_left.saturating_sub(1)) / tick_hz + 1).to_string())
            }
            Self::Go { .. } => Some("GO!".into()),
        }
    }
}

#[derive(Clone, Resource)]
pub(super) struct RacePlugin {
    pub launch: nfm_config::LaunchMode,
    pub assets: Option<PathBuf>,
}
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum RaceSystems {
    Load,
    Network,
    Controls,
    Step,
}
#[derive(Resource)]
struct RaceAssets {
    stage: Option<Handle<StageAsset>>,
    cars: Vec<Handle<CarAsset>>,
}
impl RaceAssets {
    fn request(server: &AssetServer, paths: &SelectionPaths) -> Self {
        Self {
            stage: paths.stage.as_ref().map(|path| server.load(path.clone())),
            cars: paths
                .cars
                .iter()
                .map(|path| server.load(path.clone()))
                .collect(),
        }
    }
}
impl Plugin for RacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LocalPlayer>()
            .init_resource::<RaceUi>()
            .add_message::<PauseAction>()
            .init_resource::<crate::input::ControllerInput>();
        if !app.is_plugin_added::<bevy::state::app::StatesPlugin>() {
            app.add_plugins(bevy::state::app::StatesPlugin);
        }
        app.add_systems(
            OnEnter(RacePhase::Menu),
            cleanup.in_set(crate::menu::MenuSetup::Cleanup),
        );
        app.insert_resource(self.clone())
            .init_state::<RacePhase>()
            .add_systems(
                PreUpdate,
                handle_controls
                    .in_set(RaceSystems::Controls)
                    .after(RaceSystems::Network)
                    .run_if(not(in_state(RacePhase::Menu))),
            )
            .add_systems(
                OnEnter(RacePhase::Preparing),
                startup::begin
                    .run_if(not(resource_exists::<startup::Startup>))
                    .run_if(not(resource_exists::<Race>)),
            )
            .add_systems(
                PreUpdate,
                startup::poll
                    .in_set(RaceSystems::Network)
                    .run_if(resource_exists::<startup::Startup>)
                    .run_if(not(resource_exists::<Race>)),
            )
            .add_systems(
                Update,
                startup::finish_loading
                    .in_set(RaceSystems::Load)
                    .run_if(in_state(RacePhase::Loading))
                    .run_if(resource_exists::<RaceAssets>)
                    .run_if(not(resource_exists::<Race>)),
            )
            .add_systems(
                PreUpdate,
                (poll_network, update_phase)
                    .chain()
                    .in_set(RaceSystems::Network)
                    .run_if(resource_exists::<Race>),
            )
            .add_plugins(crate::input::InputPlugin)
            .add_systems(
                FixedUpdate,
                tick.in_set(RaceSystems::Step)
                    .run_if(resource_exists::<Race>),
            );
    }
}
fn poll_network(mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    receive_updates(&mut race);
}
fn receive_updates(race: &mut Race) {
    if race.error.is_some() {
        return;
    }
    if let Some(update) = race.mode.worker_mut().and_then(worker::Worker::receive) {
        match update {
            Ok((previous, next)) => {
                if next.race.restart.round == race.current.race.restart.round {
                    race.previous = previous;
                } else {
                    race.start = StartSequence::Running;
                    race.previous = next.clone();
                }
                race.current = next;
            }
            Err(error) => {
                error!(%error, "race stopped");
                race.error = Some(error);
            }
        }
    }
}

fn update_phase(
    mut race: ResMut<Race>,
    phase: Res<State<RacePhase>>,
    mut next: ResMut<NextState<RacePhase>>,
    presentation: Option<Res<crate::presentation::PendingPresentation>>,
    mut commands: Commands,
) {
    if matches!(*next, NextState::Pending(RacePhase::Menu)) {
        return;
    }
    if let Some(presentation) = &presentation
        && let Some(error) = presentation.error()
        && race.error.is_none()
    {
        error!(%error, "race presentation failed");
        race.error = Some(error);
    }
    let target = if race.error.is_some() {
        RacePhase::Failed
    } else if presentation
        .as_ref()
        .is_some_and(|presentation| !presentation.ready())
    {
        RacePhase::Loading
    } else if race.mode.ready() {
        RacePhase::Racing
    } else {
        RacePhase::Synchronizing
    };
    if *phase.get() != target {
        next.set_if_different(target);
    }
    if *phase.get() != RacePhase::Loading
        && presentation.is_some_and(|presentation| presentation.ready())
    {
        commands.remove_resource::<crate::presentation::PendingPresentation>();
    }
}
fn tick(
    local: Res<LocalInput>,
    restart: Res<RestartRequest>,
    ui: Res<RaceUi>,
    mut race: ResMut<Race>,
    session: Option<Res<crate::menu::LobbySession>>,
    presentation: Option<Res<crate::presentation::PendingPresentation>>,
) {
    receive_updates(&mut race);
    if session.as_ref().is_some_and(|s| s.recovering())
        || race.error.is_some()
        || ui.pauses(&race)
        || race.is_spectator()
        || (matches!(race.mode, Mode::Offline(_))
            && presentation.is_some_and(|presentation| !presentation.ready()))
    {
        return;
    }
    let finished = race.is_finished();
    if finished {
        race.start = StartSequence::Running;
    }
    let ready = race.mode.ready();
    let tick_hz = race.definition.tick_hz();
    if !race.start.advance(ready, tick_hz) {
        race.previous = race.current.clone();
        return;
    }
    // Terminal races keep simulating, but no longer accept driving controls.
    let mut input = if finished {
        nfm_sim::input::Input::NEUTRAL
    } else {
        local.0
    };
    if restart.0 == Some(race.current.race.restart.round) {
        input = input.with_restart(race.current.race.restart.round);
    }
    let result = race.mode.advance(input);
    if let Err(error) = result {
        // A worker can publish its terminal error between PreUpdate and this
        // submission. Preserve that cause instead of masking it as a closed queue.
        receive_updates(&mut race);
        if race.error.is_none() {
            error!(%error, "race stopped");
            race.error = Some(error);
        }
        return;
    }
    receive_updates(&mut race);
}
fn cleanup(mut commands: Commands, mut time: ResMut<Time<Virtual>>) {
    time.unpause();
    commands.remove_resource::<Race>();
    commands.remove_resource::<RaceSettings>();
    commands.remove_resource::<startup::Startup>();
    commands.remove_resource::<startup::OfflinePreload>();
    commands.remove_resource::<crate::presentation::PreparedRace>();
    commands.remove_resource::<crate::presentation::PendingPresentation>();
    commands.remove_resource::<StartupStatus>();
    commands.remove_resource::<RaceAssets>();
    commands.remove_resource::<nfm_sim::race::Track>();
    commands.remove_resource::<SelectionPaths>();
    commands.remove_resource::<crate::audio::MenuMusic>();
    commands.insert_resource(RaceUi::default());
    commands.insert_resource(LocalInput::default());
    commands.insert_resource(RestartRequest::default());
}

#[cfg(test)]
mod tests {
    use super::StartSequence;
    use nfm_sim::player::PlayerSelection;
    use nfm_sim::roster::PlayerCount;

    fn prepared_casual_peers() -> (
        std::sync::Arc<nfm_sim::definition::RaceDefinition>,
        [nfm_net::casual::Peer; 2],
    ) {
        use nfm_net::casual::setup::Setup;
        use nfm_runtime::UdpSocket;
        use std::time::{Duration, Instant};
        let options = nfm_content::RaceOptions {
            stage: "practice".into(),
            bots: 1,
            ..Default::default()
        };
        let players = PlayerCount::new(2).unwrap();
        let definition = options.load(players).unwrap();
        let manifest =
            nfm_content::manifest::Manifest::pack(&options, players, options.directory.as_deref())
                .unwrap()
                .encode()
                .unwrap();
        // Hosting uses the same numeric port for UDP inputs and TCP content.
        // An OS-selected free UDP port may already be occupied in TCP by a
        // parallel test. Retry fixture allocation only for that collision.
        let host = loop {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            match Setup::host_with_socket(
                socket,
                None,
                definition.humans(),
                99,
                PlayerSelection::default(),
            ) {
                Ok(host) => break host,
                Err(nfm_net::Error::Io(error)) if error.kind() == std::io::ErrorKind::AddrInUse => {
                }
                Err(error) => panic!("prepare casual host: {error}"),
            }
        };
        let guest_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let guest = Setup::join_with_socket(
            host.local_addr().unwrap(),
            guest_socket,
            None,
            100,
            PlayerSelection::default(),
        )
        .unwrap();
        let mut setups = [host, guest];
        let mut peers = [None, None];
        let setup_deadline = Instant::now() + Duration::from_secs(5);
        while peers.iter().any(Option::is_none) {
            for (slot, setup) in setups.iter_mut().enumerate() {
                if peers[slot].is_some() {
                    continue;
                }
                setup.poll().unwrap();
                if slot == 0 && setup.selections().is_some() {
                    setup
                        .publish_content(definition.fingerprint(), manifest.clone())
                        .unwrap();
                }
                if setup.manifest().is_some() {
                    setup.provide_definition(definition.clone()).unwrap();
                }
                peers[slot] = setup.take_peer().unwrap();
            }
            assert!(Instant::now() < setup_deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(setups);
        (definition, peers.map(Option::unwrap))
    }
    fn running_casual_apps() -> Vec<bevy::prelude::App> {
        use super::*;
        use nfm_sim::input::Input;
        use std::time::{Duration, Instant};
        let (definition, peers) = prepared_casual_peers();
        let mut apps = peers
            .into_iter()
            .enumerate()
            .map(|(slot, peer)| {
                let initial = Simulation::from_definition(&definition).snapshot();
                let race = Race {
                    mode: Mode::network(peer.into(), initial.clone()),
                    previous: initial.clone(),
                    current: initial,
                    error: None,
                    definition: definition.clone(),
                    start: StartSequence::Waiting,
                };
                assert_eq!(race.mode.player(), Some(slot));
                let mut app = App::new();
                app.insert_resource(race)
                    .init_resource::<RestartRequest>()
                    .init_resource::<RaceUi>()
                    .insert_resource(LocalInput(Input::from_bits(Input::UP).unwrap()))
                    .add_systems(PreUpdate, poll_network)
                    .add_systems(FixedUpdate, tick);
                app
            })
            .collect::<Vec<_>>();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !apps
            .iter()
            .all(|app| app.world().resource::<Race>().mode.ready())
        {
            for app in &mut apps {
                app.world_mut().run_schedule(PreUpdate);
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        // The first ready tick enters the countdown; the next 90 hold the grid.
        for _ in 0..90 {
            for app in &mut apps {
                app.world_mut().run_schedule(PreUpdate);
                app.world_mut().run_schedule(FixedUpdate);
                assert_eq!(app.world().resource::<Race>().current.frame, 0);
            }
        }
        let target = 10;
        while !apps.iter().all(|app| {
            app.world()
                .resource::<Race>()
                .mode
                .session()
                .unwrap()
                .confirmed_snapshot(target)
                .is_some()
        }) {
            for app in &mut apps {
                app.world_mut().run_schedule(PreUpdate);
                app.world_mut().run_schedule(FixedUpdate);
                assert!(app.world().resource::<Race>().error.is_none());
            }
            assert!(Instant::now() < deadline);
        }
        apps
    }

    #[test]
    #[ignore = "requires local networking; run just test-game-network"]
    fn network_casual_clients_start_count_down_and_drive_through_bevy_schedules() {
        use super::*;
        let apps = running_casual_apps();
        let target = 10;
        let snapshots = apps
            .iter()
            .map(|app| {
                app.world()
                    .resource::<Race>()
                    .mode
                    .session()
                    .unwrap()
                    .confirmed_snapshot(target)
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(snapshots[0], snapshots[1]);
    }

    #[test]
    #[ignore = "requires local networking; run just test-game-network"]
    fn network_casual_race_keeps_advancing_and_agrees_while_one_menu_is_open() {
        use super::*;
        use std::time::{Duration, Instant};
        let mut apps = running_casual_apps();
        apps[0].world_mut().resource_mut::<RaceUi>().page = PausePage::Menu;
        apps[0].world_mut().resource_mut::<LocalInput>().0 = nfm_sim::input::Input::NEUTRAL;
        let target = apps
            .iter()
            .map(|app| app.world().resource::<Race>().current.frame)
            .max()
            .unwrap()
            + 10;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            for app in &mut apps {
                app.world_mut().run_schedule(PreUpdate);
                app.world_mut().run_schedule(FixedUpdate);
                assert!(app.world().resource::<Race>().error.is_none());
            }
            let snapshots = apps
                .iter()
                .map(|app| {
                    app.world()
                        .resource::<Race>()
                        .mode
                        .session()
                        .unwrap()
                        .confirmed_snapshot(target)
                })
                .collect::<Vec<_>>();
            if snapshots.iter().all(Option::is_some) {
                assert_eq!(snapshots[0], snapshots[1]);
                break;
            }
            assert!(Instant::now() < deadline);
        }
    }

    #[test]
    #[ignore = "requires local networking; run just test-game-network"]
    fn network_casual_restart_requests_flow_through_the_fixed_schedule() {
        use super::*;
        use std::time::{Duration, Instant};
        let mut apps = running_casual_apps();
        let initial =
            Simulation::from_definition(&apps[0].world().resource::<Race>().definition).snapshot();
        apps[0].world_mut().resource_mut::<RestartRequest>().0 = Some(0);
        for _ in 0..15 {
            for app in &mut apps {
                app.world_mut().run_schedule(PreUpdate);
                app.world_mut().run_schedule(FixedUpdate);
                assert_eq!(app.world().resource::<Race>().current.race.restart.round, 0);
            }
        }
        apps[1].world_mut().resource_mut::<RestartRequest>().0 = Some(0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !apps.iter().all(|app| {
            app.world()
                .resource::<Race>()
                .mode
                .session()
                .unwrap()
                .official_snapshot()
                .is_some_and(|snapshot| snapshot.race.restart.round == 1)
        }) {
            for app in &mut apps {
                app.world_mut().run_schedule(PreUpdate);
                app.world_mut().run_schedule(FixedUpdate);
                assert!(app.world().resource::<Race>().error.is_none());
            }
            assert!(Instant::now() < deadline);
        }
        for app in &apps {
            let race = app.world().resource::<Race>();
            assert_eq!(race.current.cars, initial.cars);
            assert!(race.current.race.restart.start_ticks > 0);
        }
    }

    #[test]
    fn a_wasted_driver_keeps_the_selected_car_as_standings_change() {
        use super::*;
        use nfm_sim::{definition::RaceDefinition, race::PlayerId};
        let definition = Arc::new(RaceDefinition::practice(PlayerCount::new(3).unwrap()));
        let simulation = Simulation::from_definition(&definition);
        let mut snapshot = simulation.snapshot();
        snapshot.cars[0].physics.dest = true;
        snapshot.race.standings = vec![PlayerId(2), PlayerId(1), PlayerId(0)];
        let mut race = Race {
            mode: Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition,
            error: None,
            start: StartSequence::Running,
        };
        assert_eq!(race.viewed_player(Some(PlayerId(2))), 2);
        assert_eq!(race.viewed_player(None), 0);
        race.current.race.standings.swap(0, 1);
        assert_eq!(race.viewed_player(Some(PlayerId(2))), 2);
        assert_eq!(race.viewed_player(None), 0);
        assert_eq!(race.viewed_player(Some(PlayerId(255))), 0);
        race.current.cars[0].physics.dest = false;
        assert_eq!(race.viewed_player(Some(PlayerId(2))), 0);
    }

    #[test]
    fn offline_countdown_holds_simulation_for_three_seconds() {
        let mut start = StartSequence::new(false, 120);
        assert_eq!(start.label(120).as_deref(), Some("3"));
        for _ in 0..120 {
            assert!(!start.advance(true, 120));
        }
        assert_eq!(start.label(120).as_deref(), Some("2"));
        for _ in 0..120 {
            assert!(!start.advance(true, 120));
        }
        assert_eq!(start.label(120).as_deref(), Some("1"));
        for _ in 0..119 {
            assert!(!start.advance(true, 120));
        }
        assert!(start.advance(true, 120));
        assert_eq!(start.label(120).as_deref(), Some("GO!"));
    }

    #[test]
    fn online_countdown_waits_for_the_session() {
        let mut online = StartSequence::new(true, 60);
        assert!(!online.advance(false, 60));
        assert_eq!(online, StartSequence::Waiting);
        assert!(!online.advance(true, 60));
        assert_eq!(online.label(60).as_deref(), Some("3"));
    }
}
