//! Explicit application phases with owned data for settings exchange and asset loading.
use super::{LocalPlayer, Mode, Race, RaceAssets, RacePlugin, StartSequence};
use crate::{
    content::{CarAsset, SelectionPaths, StageAsset},
    presentation::PreparedGrid,
};
use bevy::{
    asset::LoadState,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use futures::channel::oneshot;
use nfm_config::LaunchMode;
use nfm_content::RaceOptions;
use nfm_net::connection::{Agreement, Connection};
use nfm_sim::{
    definition::RaceDefinition,
    race::{Simulation, Track},
    roster::PlayerCount,
};
use std::{error::Error, sync::Arc};
#[derive(States, Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RacePhase {
    Menu,
    #[default]
    Preparing,
    Connecting,
    ReceivingSettings,
    Loading,
    Synchronizing,
    Racing,
    Failed,
}
/// Local startup feedback; never part of the synchronized race state.
#[derive(Resource, Default)]
pub(crate) struct StartupStatus(pub String);

/// Immutable selected settings, with no local asset directory or presentation preferences.
#[derive(Resource)]
pub(crate) struct RaceSettings {
    pub options: RaceOptions,
    pub humans: PlayerCount,
}
#[derive(Resource)]
pub(super) enum Startup {
    Receiving(Connection),
    PreparingContent {
        connection: Connection,
        task: Task<PreparedContent>,
    },
    Loading(PendingSession),
    Building(Task<Result<Built, String>>),
    Complete,
}
type PreparedContent = Result<(RaceOptions, PlayerCount, Option<Vec<u8>>), String>;
pub(super) enum PendingSession {
    Offline,
    Host {
        connection: Connection,
        manifest: Vec<u8>,
    },
    Join(Connection),
    Lobby(Box<nfm_net::lobby::Launch>),
}
impl PendingSession {
    fn finish(self, definition: Arc<RaceDefinition>) -> Result<Mode, Box<dyn Error>> {
        let simulation = Simulation::from_definition(&definition);
        let initial = simulation.snapshot();
        Ok(match self {
            Self::Offline => Mode::offline(simulation),
            Self::Host {
                mut connection,
                manifest,
            } => {
                connection.publish_content(&definition, manifest)?;
                Mode::network(connection.accept_content(definition)?, initial)
            }
            Self::Join(connection) => {
                Mode::network(connection.accept_content(definition)?, initial)
            }
            Self::Lobby(launch) if launch.is_spectator() => Mode::Spectating {
                received: std::time::Instant::now(),
                interval: 0.05,
            },
            Self::Lobby(launch) => Mode::network(launch.into_casual(&definition)?, initial),
        })
    }
}
pub(super) fn begin(
    mut commands: Commands,
    (assets, paths): (Res<AssetServer>, Option<Res<SelectionPaths>>),
    launch: Res<RacePlugin>,
    player: Res<LocalPlayer>,
    (mut prepared, mut offline): (
        Option<ResMut<crate::menu::PreparedLobby>>,
        Option<ResMut<OfflinePreload>>,
    ),
    campaign: Option<Res<crate::menu::ActiveCampaign>>,
    mut phase: ResMut<NextState<RacePhase>>,
) {
    commands.insert_resource(StartupStatus::default());
    if let Some((lobby, mut options)) = prepared.as_mut().and_then(|p| p.0.take()) {
        let result = (|| -> Result<(), Box<dyn Error>> {
            let humans = lobby.view.players()?;
            let paths = SelectionPaths::from_manifest(&options);
            options.directory = None;
            commands.insert_resource(RaceAssets::request(&assets, &paths));
            commands.insert_resource(RaceSettings { options, humans });
            commands.insert_resource(Startup::Loading(PendingSession::Lobby(Box::new(lobby))));
            commands.remove_resource::<crate::menu::PreparedLobby>();
            phase.set_if_different(RacePhase::Loading);
            Ok(())
        })();
        if let Err(error) = result {
            fail(&mut commands, &mut phase, &*error);
        }
        return;
    }
    if matches!(launch.launch, LaunchMode::Offline { .. })
        && let Some(offline) = offline.as_mut().and_then(|offline| offline.0.take())
    {
        commands.remove_resource::<OfflinePreload>();
        let startup = match offline.work {
            PreloadWork::Loading => Startup::Loading(PendingSession::Offline),
            PreloadWork::Building(task, song) => {
                commands.insert_resource(crate::audio::StageSong(
                    campaign
                        .as_ref()
                        .and_then(|campaign| campaign.music())
                        .unwrap_or(song),
                ));
                Startup::Building(task)
            }
            PreloadWork::Failed(error) => {
                fail(&mut commands, &mut phase, &error);
                return;
            }
        };
        commands.insert_resource(offline.assets);
        commands.insert_resource(offline.settings);
        commands.insert_resource(startup);
        phase.set_if_different(RacePhase::Loading);
        return;
    }
    if let Err(error) = prepare(
        &launch,
        &player.0,
        &assets,
        paths.as_deref(),
        &mut commands,
        &mut phase,
    ) {
        fail(&mut commands, &mut phase, &*error);
    }
}

/// Own race preparation during the camera descent without publishing a live race.
#[derive(Resource)]
pub(crate) struct OfflinePreload(Option<OfflineLoad>);

struct OfflineLoad {
    assets: RaceAssets,
    settings: RaceSettings,
    work: PreloadWork,
    grid: Option<oneshot::Receiver<MenuGrid>>,
}

// The menu consumes the complete grid while this attempt still owns the race task.
type MenuGrid = (Arc<RaceDefinition>, PreparedGrid);

pub(crate) enum GridPreparation<T> {
    Waiting,
    Ready(T),
    Unavailable,
}

impl<T> GridPreparation<T> {
    pub(crate) fn map<U>(self, ready: impl FnOnce(T) -> U) -> GridPreparation<U> {
        match self {
            Self::Waiting => GridPreparation::Waiting,
            Self::Ready(value) => GridPreparation::Ready(ready(value)),
            Self::Unavailable => GridPreparation::Unavailable,
        }
    }
}

enum PreloadWork {
    Loading,
    Building(Task<Result<Built, String>>, crate::content::StageMusic),
    Failed(String),
}

impl OfflinePreload {
    pub(crate) fn request(
        server: &AssetServer,
        mut options: RaceOptions,
        humans: PlayerCount,
    ) -> Self {
        let assets = RaceAssets::request(server, &SelectionPaths::from_manifest(&options));
        options.directory = None;
        Self(Some(OfflineLoad {
            assets,
            settings: RaceSettings { options, humans },
            work: PreloadWork::Loading,
            grid: None,
        }))
    }

    pub(crate) fn take_menu_grid(&mut self) -> GridPreparation<MenuGrid> {
        let Some(load) = &mut self.0 else {
            return GridPreparation::Unavailable;
        };
        if matches!(load.work, PreloadWork::Failed(_)) {
            return GridPreparation::Unavailable;
        }
        let Some(grid) = &mut load.grid else {
            return GridPreparation::Waiting;
        };
        match grid.try_recv() {
            Ok(Some(grid)) => GridPreparation::Ready(grid),
            Ok(None) => GridPreparation::Waiting,
            Err(_) => GridPreparation::Unavailable,
        }
    }

    pub(crate) fn poll(
        &mut self,
        server: &AssetServer,
        stages: &Assets<StageAsset>,
        cars: &Assets<CarAsset>,
    ) {
        let Some(load) = self.0.as_mut() else {
            return;
        };
        if !matches!(load.work, PreloadWork::Loading) {
            return;
        }
        load.work = match loaded(server, &load.assets, stages, cars) {
            Ok(Some((track, cars))) => {
                let (sender, receiver) = oneshot::channel();
                load.grid = Some(receiver);
                PreloadWork::Building(
                    build_on_worker(
                        &load.settings,
                        PendingSession::Offline,
                        track,
                        cars,
                        false,
                        Some(sender),
                    ),
                    stage_song(&load.assets, stages),
                )
            }
            Ok(None) => PreloadWork::Loading,
            Err(error) => PreloadWork::Failed(error.to_string()),
        };
    }
}
fn prepare(
    launch: &RacePlugin,
    player: &nfm_sim::player::PlayerSelection,
    assets: &AssetServer,
    paths: Option<&SelectionPaths>,
    commands: &mut Commands,
    phase: &mut NextState<RacePhase>,
) -> Result<(), Box<dyn Error>> {
    let (options, humans, session) = match &launch.launch {
        LaunchMode::Offline { race } => (race, PlayerCount::new(1)?, PendingSession::Offline),
        LaunchMode::CasualHost {
            players,
            bind,
            advertise,
            ..
        } => {
            let connection = Connection::casual_host(*bind, *advertise, *players, player.clone())?;
            info!(address = %connection.local_addr()?, "casual setup waiting for player selections");
            commands.insert_resource(Startup::Receiving(connection));
            phase.set_if_different(RacePhase::Connecting);
            return Ok(());
        }
        LaunchMode::ServerBrowser { .. } => {
            return Err("choose a room from the server browser before starting a race".into());
        }
        LaunchMode::AuthoritativeJoin { server } => {
            commands.insert_resource(Startup::Receiving(Connection::authoritative(
                *server,
                player.clone(),
            )?));
            phase.set_if_different(RacePhase::Connecting);
            return Ok(());
        }
        LaunchMode::CasualJoin {
            host,
            bind,
            advertise,
        } => {
            commands.insert_resource(Startup::Receiving(Connection::casual_join(
                *host,
                *bind,
                *advertise,
                player.clone(),
            )?));
            phase.set_if_different(RacePhase::Connecting);
            return Ok(());
        }
    };
    let mut options = options.clone();
    options.directory = None;
    commands.insert_resource(RaceSettings { options, humans });
    commands.insert_resource(RaceAssets::request(
        assets,
        paths.ok_or("missing offline content paths")?,
    ));
    commands.insert_resource(Startup::Loading(session));
    phase.set_if_different(RacePhase::Loading);
    Ok(())
}
pub(super) fn poll(
    mut commands: Commands,
    mut startup: ResMut<Startup>,
    launch: Res<RacePlugin>,
    assets: Res<AssetServer>,
    mut phase: ResMut<NextState<RacePhase>>,
) {
    if matches!(*phase, NextState::Pending(RacePhase::Menu)) {
        return;
    }
    if let Err(error) = receive(&mut startup, &launch, &assets, &mut commands, &mut phase) {
        fail(&mut commands, &mut phase, &*error);
    }
}
fn receive(
    startup: &mut Startup,
    launch: &RacePlugin,
    assets: &AssetServer,
    commands: &mut Commands,
    phase: &mut NextState<RacePhase>,
) -> Result<(), Box<dyn Error>> {
    if let Startup::PreparingContent { connection, task } = startup {
        connection.poll()?;
        let Some(result) = check_ready(task) else {
            return Ok(());
        };
        let (mut options, humans, publication) = result.map_err(std::io::Error::other)?;
        let paths = SelectionPaths::from_manifest(&options);
        options.directory = None;
        commands.insert_resource(RaceSettings { options, humans });
        commands.insert_resource(RaceAssets::request(assets, &paths));
        let Startup::PreparingContent { connection, .. } =
            std::mem::replace(startup, Startup::Complete)
        else {
            return Err("invalid content preparation state".into());
        };
        let pending = match publication {
            Some(manifest) => PendingSession::Host {
                connection,
                manifest,
            },
            None => PendingSession::Join(connection),
        };
        *startup = Startup::Loading(pending);
        phase.set_if_different(RacePhase::Loading);
        return Ok(());
    }
    let connection = match startup {
        Startup::Receiving(connection) => connection,
        Startup::Loading(
            PendingSession::Join(connection) | PendingSession::Host { connection, .. },
        ) => {
            connection.poll()?;
            return Ok(());
        }
        _ => return Ok(()),
    };
    connection.poll()?;
    let task = if let Some(players) = connection.selections() {
        let options = launch
            .launch
            .selection()
            .ok_or("only a host collects player selections")?
            .with_players(&players)?;
        let humans = PlayerCount::new(players.len())?;
        let root = launch.assets.clone();
        AsyncComputeTaskPool::get().spawn(async move {
            let manifest = nfm_content::manifest::Manifest::pack(&options, humans, root.as_deref())
                .map_err(|error| error.to_string())?;
            let bytes = manifest.encode().map_err(|error| error.to_string())?;
            let options = manifest
                .local_options()
                .map_err(|error| error.to_string())?;
            Ok((options, humans, Some(bytes)))
        })
    } else {
        let settings = match connection.agreement() {
            Agreement::Connecting => {
                phase.set_if_different(RacePhase::Connecting);
                return Ok(());
            }
            Agreement::WaitingForPlayers { joined, players } => {
                commands.insert_resource(StartupStatus(format!(
                    "Connected - waiting for players ({joined}/{})",
                    players.get()
                )));
                phase.set_if_different(RacePhase::Connecting);
                return Ok(());
            }
            Agreement::ReceivingSettings => {
                commands.insert_resource(StartupStatus(
                    "Receiving race settings and content...".into(),
                ));
                phase.set_if_different(RacePhase::ReceivingSettings);
                return Ok(());
            }
            Agreement::Settings(settings) => settings,
            Agreement::Agreed => return Err("content was acknowledged before asset loading".into()),
        };
        let bytes = settings.manifest.to_vec();
        let humans = settings.players;
        AsyncComputeTaskPool::get().spawn(async move {
            let manifest = nfm_content::manifest::Manifest::decode(&bytes, humans)
                .map_err(|error| error.to_string())?;
            let options = manifest
                .local_options()
                .map_err(|error| error.to_string())?;
            Ok((options, humans, None))
        })
    };
    let Startup::Receiving(connection) = std::mem::replace(startup, Startup::Complete) else {
        return Err("invalid receiving state".into());
    };
    *startup = Startup::PreparingContent { connection, task };
    commands.insert_resource(StartupStatus("Preparing race content...".into()));
    phase.set_if_different(RacePhase::ReceivingSettings);
    Ok(())
}
pub(super) fn finish_loading(
    mut commands: Commands,
    (server, loading): (Res<AssetServer>, Res<RaceAssets>),
    assets: (Res<Assets<StageAsset>>, Res<Assets<CarAsset>>),
    (settings, campaign): (Res<RaceSettings>, Option<Res<crate::menu::ActiveCampaign>>),
    mut startup: ResMut<Startup>,
    mut phase: ResMut<NextState<RacePhase>>,
    (renderer, grid): (
        Option<Res<crate::presentation::WaitForRenderer>>,
        Option<Res<crate::presentation::GridHandoff>>,
    ),
) {
    if let Startup::Building(task) = &mut *startup {
        let Some(result) = check_ready(task) else {
            return;
        };
        *startup = Startup::Complete;
        match result {
            Ok((mut race, prepared)) => {
                if prepared.is_none()
                    && grid.is_none_or(|grid| grid.0 != race.definition.fingerprint())
                {
                    // Menu preload overlaps the camera descent. Only build a
                    // replacement once we know the completed grid cannot transfer.
                    *startup = Startup::Building(AsyncComputeTaskPool::get().spawn(async move {
                        let geometry =
                            crate::presentation::TrackGeometry::prepare(race.definition.track());
                        let prepared = crate::presentation::PreparedRace::new(geometry, &race);
                        Ok((race, Some(prepared)))
                    }));
                    return;
                }
                info!(humans = race.definition.humans().get(), bots = race.definition.bot_count(), stage = %race.definition.track().name, contact_history = ?race.definition.contact_history(), "race content ready");
                if renderer.is_some() {
                    if matches!(race.mode, Mode::Offline(_)) {
                        race.start = StartSequence::Waiting;
                    }
                    commands.insert_resource(crate::presentation::PendingPresentation::default());
                } else {
                    phase.set_if_different(if race.mode.ready() {
                        RacePhase::Racing
                    } else {
                        RacePhase::Synchronizing
                    });
                }
                commands.insert_resource(race.definition.track().clone());
                commands
                    .insert_resource(Time::<Fixed>::from_hz(f64::from(race.definition.tick_hz())));
                if let Some(prepared) = prepared {
                    commands.insert_resource(prepared);
                }
                commands.insert_resource(race);
                commands.remove_resource::<Startup>();
            }
            Err(error) => fail(&mut commands, &mut phase, &error),
        }
        return;
    }
    match loaded(&server, &loading, &assets.0, &assets.1) {
        Ok(Some((track, cars))) => {
            let song = stage_song(&loading, &assets.0);
            commands.insert_resource(crate::audio::StageSong(
                campaign.as_ref().and_then(|c| c.music()).unwrap_or(song),
            ));
            let Startup::Loading(pending) = std::mem::replace(&mut *startup, Startup::Complete)
            else {
                fail(&mut commands, &mut phase, &"invalid loading state");
                return;
            };
            *startup = Startup::Building(build_on_worker(
                &settings,
                pending,
                track,
                cars,
                grid.is_none(),
                None,
            ));
        }
        Ok(None) => {}
        Err(error) => fail(&mut commands, &mut phase, &*error),
    }
}

type Loaded = (Track, Vec<Arc<nfm_sim::car::CarDefinition>>);

fn stage_song(loading: &RaceAssets, stages: &Assets<StageAsset>) -> crate::content::StageMusic {
    loading
        .stage
        .as_ref()
        .and_then(|handle| stages.get(handle))
        .map_or_else(
            || crate::content::StageMusic::Bundled(1),
            |stage| stage.music.clone(),
        )
}

fn loaded(
    server: &AssetServer,
    loading: &RaceAssets,
    stages: &Assets<StageAsset>,
    cars: &Assets<CarAsset>,
) -> Result<Option<Loaded>, Box<dyn Error>> {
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
            return Err(error.into());
        }
        ready &= server.is_loaded_with_dependencies(id);
    }
    if !ready {
        return Ok(None);
    }
    let track = loading.stage.as_ref().map_or_else(
        || Some(Track::default()),
        |h| stages.get(h).map(|s| s.track.clone()),
    );
    let cars = loading
        .cars
        .iter()
        .map(|h| cars.get(h).map(|c| c.0.clone()))
        .collect::<Option<Vec<_>>>();
    Ok(track.zip(cars))
}
type Built = (Race, Option<crate::presentation::PreparedRace>);

fn build_on_worker(
    settings: &RaceSettings,
    pending: PendingSession,
    track: Track,
    cars: Vec<Arc<nfm_sim::car::CarDefinition>>,
    prepare_visuals: bool,
    grid: Option<oneshot::Sender<MenuGrid>>,
) -> Task<Result<Built, String>> {
    let settings = RaceSettings {
        options: settings.options.clone(),
        humans: settings.humans,
    };
    AsyncComputeTaskPool::get().spawn(async move {
        let built = build(&settings, pending, track, cars, prepare_visuals)
            .map_err(|error| error.to_string());
        if let (Some(grid), Ok((race, _))) = (grid, &built)
            && !grid.is_canceled()
        {
            let prepared = PreparedGrid::new(&race.definition);
            let _ = grid.send((Arc::clone(&race.definition), prepared));
        }
        built
    })
}

fn build(
    settings: &RaceSettings,
    session: PendingSession,
    track: Track,
    cars: Vec<Arc<nfm_sim::car::CarDefinition>>,
    prepare_visuals: bool,
) -> Result<Built, Box<dyn Error>> {
    let definition = settings.options.assemble(track, cars, settings.humans)?;
    let geometry =
        prepare_visuals.then(|| crate::presentation::TrackGeometry::prepare(definition.track()));
    let mode = session.finish(definition.clone())?;
    let initial = mode
        .snapshot()
        .unwrap_or_else(|| Simulation::from_definition(&definition).snapshot());
    let start = StartSequence::new(matches!(mode, Mode::Network(_)), definition.tick_hz());
    let race = Race {
        mode,
        previous: initial.clone(),
        current: initial,
        error: None,
        definition,
        start,
    };
    let prepared = geometry.map(|geometry| crate::presentation::PreparedRace::new(geometry, &race));
    Ok((race, prepared))
}
fn fail(commands: &mut Commands, phase: &mut NextState<RacePhase>, error: &dyn std::fmt::Display) {
    error!(%error, "race startup failed");
    phase.set_if_different(RacePhase::Failed);
    commands.remove_resource::<Startup>();
    commands.remove_resource::<RaceAssets>();
    commands.insert_resource(StartupStatus(error.to_string()));
}
