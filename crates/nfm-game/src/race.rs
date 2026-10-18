//! Application lifecycle, hardware input, and simulation scheduling.
// Bevy system parameters are supplied by the scheduler.
#![allow(clippy::needless_pass_by_value)]
mod joining;
use crate::content::{CarAsset, SelectionPaths, StageAsset};
use crate::input::{LocalInput, RestartRequest};
use bevy::{asset::LoadState, prelude::*};
use joining::Joining;
use nfm_net::{casual::Peer, client::Client, config::Casual, session::SessionView};
use nfm_sim::{
    race::{Simulation, Snapshot, Track},
    roster::PlayerCount,
};
use std::{
    error::Error,
    net::SocketAddr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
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
    Offline(Box<Simulation>),
    Online(Box<Client>),
    Casual(Box<Peer>),
}
impl Race {
    pub(super) fn start_label(&self) -> Option<String> {
        self.current
            .race
            .restart
            .label(self.definition.tick_hz())
            .or_else(|| self.start.label(self.definition.tick_hz()))
    }
    pub(super) fn viewed_player(&self) -> usize {
        let local = self.mode.player().unwrap_or(0);
        let result = match &self.mode {
            Mode::Offline(_) => Some(&self.current),
            _ => self.mode.session().and_then(SessionView::official_snapshot),
        };
        if result
            .and_then(|snapshot| snapshot.cars.get(local))
            .is_some_and(|car| car.physics.is_destroyed())
        {
            self.current
                .race
                .standings
                .first()
                .map_or(local, |id| usize::from(id.0))
        } else {
            local
        }
    }
    pub(super) fn is_finished(&self) -> bool {
        match &self.mode {
            Mode::Offline(_) => self.current.race.outcome.is_finished(),
            _ => self.mode.session().is_some_and(SessionView::is_finished),
        }
    }
}

impl Mode {
    pub(super) fn diagnostics(&self) -> Option<nfm_net::diagnostics::Diagnostics> {
        match self {
            Self::Offline(_) => None,
            Self::Online(client) => client.diagnostics(),
            Self::Casual(peer) => Some(peer.diagnostics()),
        }
    }
    pub(super) fn session(&self) -> Option<&dyn SessionView> {
        match self {
            Self::Offline(_) => None,
            Self::Online(client) => client.session().map(|session| session as &dyn SessionView),
            Self::Casual(peer) => Some(peer.as_ref()),
        }
    }
    pub(super) fn player(&self) -> Option<usize> {
        match self {
            Self::Offline(_) => Some(0),
            Self::Online(client) => client.player().map(usize::from),
            Self::Casual(peer) => Some(usize::from(peer.player())),
        }
    }
    pub(super) fn ready(&self) -> bool {
        match self {
            Self::Offline(_) => true,
            Self::Online(client) => client.started(),
            Self::Casual(peer) => peer.started(),
        }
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
    pub options: nfm_content::RaceOptions,
    pub server: Option<SocketAddr>,
    pub casual: Option<Casual>,
    pub players: Option<PlayerCount>,
}
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum RaceSystems {
    Load,
    Network,
    Step,
}
#[derive(Resource)]
struct RaceAssets {
    stage: Option<Handle<StageAsset>>,
    cars: Vec<Handle<CarAsset>>,
}
impl Plugin for RacePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.clone())
            .add_systems(Startup, request_content)
            .add_systems(
                Update,
                finish_loading
                    .in_set(RaceSystems::Load)
                    .run_if(resource_exists::<RaceAssets>)
                    .run_if(not(resource_exists::<Race>)),
            )
            .add_systems(
                PreUpdate,
                poll_network
                    .in_set(RaceSystems::Network)
                    .run_if(resource_exists::<Race>),
            )
            .add_systems(
                PreUpdate,
                joining::poll
                    .in_set(RaceSystems::Network)
                    .run_if(resource_exists::<Joining>)
                    .run_if(not(resource_exists::<Race>)),
            )
            .add_plugins(crate::input::InputPlugin)
            .add_systems(
                FixedUpdate,
                tick.in_set(RaceSystems::Step)
                    .run_if(resource_exists::<Race>),
            );
    }
}
fn request_content(
    mut commands: Commands,
    server: Res<AssetServer>,
    paths: Res<SelectionPaths>,
    launch: Res<RacePlugin>,
    mut exit: MessageWriter<AppExit>,
) {
    if let Some(address) = launch.server {
        match joining::connect(address) {
            Ok(joining) => {
                commands.insert_resource(joining);
            }
            Err(error) => {
                error!(%error, "could not connect to race");
                exit.write(AppExit::error());
            }
        }
        return;
    }
    commands.insert_resource(RaceAssets::request(&server, &paths));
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
fn finish_loading(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Res<RaceAssets>,
    assets: (Res<Assets<StageAsset>>, Res<Assets<CarAsset>>),
    launch: Res<RacePlugin>,
    mut joining: Option<ResMut<Joining>>,
    mut exit: MessageWriter<AppExit>,
) {
    let (stages, cars) = assets;
    let ids = loading
        .stage
        .iter()
        .map(Handle::id)
        .map(bevy::asset::UntypedAssetId::from)
        .chain(
            loading
                .cars
                .iter()
                .map(Handle::id)
                .map(bevy::asset::UntypedAssetId::from),
        );
    let mut ready = true;
    for id in ids {
        if let Some(LoadState::Failed(error)) = server.get_load_state(id) {
            error!(%error, "race content failed to load");
            exit.write(AppExit::error());
            commands.remove_resource::<RaceAssets>();
            return;
        }
        ready &= server.is_loaded_with_dependencies(id);
    }
    if !ready {
        return;
    }
    let track = loading.stage.as_ref().map_or_else(
        || Some(Track::default()),
        |handle| stages.get(handle).map(|stage| stage.track.clone()),
    );
    let selected = loading
        .cars
        .iter()
        .map(|handle| cars.get(handle).map(|car| car.0.clone()))
        .collect::<Option<Vec<_>>>();
    let (Some(track), Some(selected)) = (track, selected) else {
        return;
    };
    let client = joining.as_mut().and_then(|joining| joining.client.take());
    match launch.start_with_client(track, selected, client) {
        Ok(race) => {
            info!(humans = race.definition.humans().get(), bots = race.definition.bot_count(), tick_hz = race.definition.tick_hz(), stage = %race.definition.track().name, "race content ready");
            commands.insert_resource(race.definition.track().clone());
            commands.insert_resource(Time::<Fixed>::from_hz(f64::from(race.definition.tick_hz())));
            commands.insert_resource(race);
            commands.remove_resource::<Joining>();
        }
        Err(error) => {
            error!(%error, "could not start race");
            exit.write(AppExit::error());
            commands.remove_resource::<RaceAssets>();
        }
    }
}
impl RacePlugin {
    #[cfg(test)]
    fn start(
        &self,
        track: Track,
        cars: Vec<Arc<nfm_sim::car::CarDefinition>>,
    ) -> Result<Race, Box<dyn Error>> {
        self.start_with_client(track, cars, None)
    }
    fn start_with_client(
        &self,
        track: Track,
        cars: Vec<Arc<nfm_sim::car::CarDefinition>>,
        client: Option<Client>,
    ) -> Result<Race, Box<dyn Error>> {
        let players = if let Some(client) = &client {
            client.config().ok_or("server settings missing")?.players
        } else if let Some(casual) = &self.casual {
            casual.validate().map_err(std::io::Error::other)?
        } else {
            self.players
                .map_or_else(|| self.options.selection_humans(), Ok)?
        };
        if self.server.is_none() && self.casual.is_none() && players.get() != 1 {
            return Err("offline play supports one human; use race.bots for opponents".into());
        }
        let definition = self.options.assemble(track, cars, players)?;
        let initial = Simulation::from_definition(&definition).snapshot();
        let mode = if let Some(casual) = &self.casual {
            let nonce = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
            Mode::Casual(Box::new(Peer::bind(casual.clone(), &definition, nonce)?))
        } else if let Some(mut client) = client {
            client.provide_definition(definition.clone())?;
            Mode::Online(Box::new(client))
        } else if self.server.is_some() {
            return Err("server settings must be received before loading a race".into());
        } else {
            Mode::Offline(Box::new(Simulation::from_definition(&definition)))
        };
        let start = StartSequence::new(
            self.server.is_some() || self.casual.is_some(),
            definition.tick_hz(),
        );
        Ok(Race {
            mode,
            previous: initial.clone(),
            current: initial,
            error: None,
            definition,
            start,
        })
    }
}
fn poll_network(mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    if let Mode::Casual(peer) = &mut race.mode {
        if let Err(error) = peer.poll() {
            error!(%error, "casual race stopped");
            race.error = Some(error.to_string());
        }
        return;
    }
    if let Mode::Online(client) = &mut race.mode
        && let Err(error) = client.poll()
    {
        error!(%error, "race stopped");
        race.error = Some(error.to_string());
    }
}

fn tick(local: Res<LocalInput>, restart: Res<RestartRequest>, mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    let finished = race.is_finished();
    if finished {
        race.start = StartSequence::Running;
        if matches!(race.mode, Mode::Offline(_)) && restart.0.is_none() {
            race.previous = race.current.clone();
            return;
        }
    }
    let ready = race.mode.ready();
    let tick_hz = race.definition.tick_hz();
    if !race.start.advance(ready, tick_hz) {
        race.previous = race.current.clone();
        return;
    }
    // Online transport/reconciliation keeps ticking after the world has stopped.
    let mut input = if finished {
        nfm_sim::input::Input::NEUTRAL
    } else {
        local.0
    };
    if restart.0 == Some(race.current.race.restart.round) {
        input = input.with_restart(race.current.race.restart.round);
    }
    race.previous = race.current.clone();
    let result = match &mut race.mode {
        Mode::Offline(session) => {
            session.step([input]);
            Ok(true)
        }
        Mode::Online(client) => client.advance(input).map_err(std::io::Error::other),
        Mode::Casual(peer) => peer.advance(input).map_err(std::io::Error::other),
    };
    if let Err(error) = result {
        error!(%error, "race stopped");
        race.error = Some(error.to_string());
        return;
    }
    let next = match &race.mode {
        Mode::Offline(session) => Some(session.snapshot()),
        _ => race.mode.session().map(SessionView::snapshot),
    };
    if let Some(next) = next {
        if next.race.restart.round != race.current.race.restart.round {
            race.start = StartSequence::Running;
            race.previous = next.clone();
        }
        race.current = next;
    }
}
pub(super) fn exit(keys: Res<ButtonInput<KeyCode>>, mut app_exit: MessageWriter<AppExit>) {
    if keys.just_pressed(KeyCode::Escape) {
        app_exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::StartSequence;

    fn running_casual_apps() -> Vec<bevy::prelude::App> {
        use super::*;
        use nfm_sim::input::Input;
        use std::{
            net::UdpSocket,
            time::{Duration, Instant},
        };
        let sockets = [
            UdpSocket::bind("127.0.0.1:0").unwrap(),
            UdpSocket::bind("127.0.0.1:0").unwrap(),
        ];
        let endpoints = sockets
            .iter()
            .map(|socket| socket.local_addr().unwrap())
            .collect::<Vec<_>>();
        // Reserve distinct ports first; RacePlugin opens its own sockets.
        drop(sockets);
        let mut apps = (0..2)
            .map(|slot| {
                let launch = RacePlugin {
                    options: nfm_content::RaceOptions {
                        bots: 1,
                        ..Default::default()
                    },
                    server: None,
                    players: None,
                    casual: Some(Casual {
                        bind: endpoints[slot],
                        player: u8::try_from(slot).unwrap(),
                        match_id: 99,
                        peers: endpoints.clone(),
                    }),
                };
                let race = launch
                    .start(
                        Track::default(),
                        vec![nfm_sim::car::CarDefinition::tornado()],
                    )
                    .unwrap();
                assert_eq!(race.mode.player(), Some(slot));
                assert_eq!(race.definition.humans().get(), 2);
                assert_eq!(race.definition.bot_count(), 1);
                let mut app = App::new();
                app.insert_resource(race)
                    .init_resource::<RestartRequest>()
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
    fn casual_clients_start_count_down_and_drive_through_bevy_schedules() {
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
    fn casual_restart_requests_flow_through_the_fixed_schedule() {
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
    fn a_wasted_driver_follows_the_leader_as_first_place_changes() {
        use super::*;
        use nfm_sim::{definition::RaceDefinition, race::PlayerId};
        let definition = Arc::new(RaceDefinition::practice(PlayerCount::new(3).unwrap()));
        let simulation = Simulation::from_definition(&definition);
        let mut snapshot = simulation.snapshot();
        snapshot.cars[0].physics.dest = true;
        snapshot.race.standings = vec![PlayerId(2), PlayerId(1), PlayerId(0)];
        let mut race = Race {
            mode: Mode::Offline(Box::new(simulation)),
            previous: snapshot.clone(),
            current: snapshot,
            definition,
            error: None,
            start: StartSequence::Running,
        };
        assert_eq!(race.viewed_player(), 2);
        race.current.race.standings.swap(0, 1);
        assert_eq!(race.viewed_player(), 1);
        race.current.cars[0].physics.dest = false;
        assert_eq!(race.viewed_player(), 0);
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
