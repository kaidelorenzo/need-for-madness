//! Application lifecycle, hardware input, and simulation scheduling.
// Bevy system parameters are supplied by the scheduler.
#![allow(clippy::needless_pass_by_value)]
use crate::content::{CarAsset, SelectionPaths, StageAsset};
use bevy::{asset::LoadState, prelude::*};
use nfm_net::{client::Client, session::Session};
use nfm_sim::{
    input::Input,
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
    pub(super) smoke: bool,
    pub(super) captured: bool,
}
pub(super) enum Mode {
    Offline(Box<Simulation>),
    Online(Box<Client>),
}

#[derive(Clone, Resource)]
pub(super) struct RacePlugin {
    pub options: nfm_content::RaceOptions,
    pub server: Option<SocketAddr>,
    pub players: Option<PlayerCount>,
    pub smoke: bool,
}
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum RaceSystems {
    Load,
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
            .add_systems(PreUpdate, poll_network.run_if(resource_exists::<Race>))
            .add_systems(FixedUpdate, tick.run_if(resource_exists::<Race>));
    }
}
fn request_content(mut commands: Commands, server: Res<AssetServer>, paths: Res<SelectionPaths>) {
    commands.insert_resource(RaceAssets {
        stage: paths.stage.as_ref().map(|path| server.load(path.clone())),
        cars: paths
            .cars
            .iter()
            .map(|path| server.load(path.clone()))
            .collect(),
    });
}
fn finish_loading(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Res<RaceAssets>,
    stages: Res<Assets<StageAsset>>,
    cars: Res<Assets<CarAsset>>,
    launch: Res<RacePlugin>,
    mut exit: MessageWriter<AppExit>,
) {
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
    match launch.start(track, selected) {
        Ok(race) => {
            info!(players = race.current.cars.len(), tick_hz = race.definition.tick_hz(), stage = %race.definition.track().name, "race content ready");
            commands.insert_resource(race.definition.track().clone());
            commands.insert_resource(Time::<Fixed>::from_hz(f64::from(race.definition.tick_hz())));
            commands.insert_resource(race);
        }
        Err(error) => {
            error!(%error, "could not start race");
            exit.write(AppExit::error());
            commands.remove_resource::<RaceAssets>();
        }
    }
}
impl RacePlugin {
    fn start(
        &self,
        track: Track,
        cars: Vec<Arc<nfm_sim::car::CarDefinition>>,
    ) -> Result<Race, Box<dyn Error>> {
        let selection =
            self.options
                .assemble(track, cars, PlayerCount::new(self.options.cars.len())?)?;
        let players = self
            .players
            .map_or_else(|| PlayerCount::new(self.options.cars.len().max(2)), Ok)?;
        let definition = Arc::new(selection.for_players(players)?);
        let initial = Simulation::from_definition(&definition).snapshot();
        let mode = if let Some(server) = self.server {
            let nonce = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
            Mode::Online(Box::new(Client::with_definition(server, nonce, selection)?))
        } else {
            Mode::Offline(Box::new(Simulation::from_definition(&definition)))
        };
        Ok(Race {
            mode,
            previous: initial.clone(),
            current: initial,
            error: None,
            definition,
            smoke: self.smoke,
            captured: false,
        })
    }
}
fn poll_network(mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    let current_players = race.current.cars.len();
    let definition = race.definition.clone();
    if let Mode::Online(client) = &mut race.mode {
        if let Err(error) = client.poll() {
            error!(%error, "race stopped");
            race.error = Some(error.to_string());
            return;
        }
        if let Some(config) = client.config()
            && config.players.get() != current_players
        {
            let next = client.session().map_or_else(
                || {
                    Simulation::from_definition(
                        &definition
                            .for_players(config.players)
                            .expect("client validated roster"),
                    )
                    .snapshot()
                },
                Session::snapshot,
            );
            race.previous = next.clone();
            race.current = next;
        }
    }
}
fn tick(keys: Res<ButtonInput<KeyCode>>, track: Res<Track>, mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    let target = race.definition.tick_hz() * 6;
    if race.smoke && matches!(race.mode, Mode::Offline(_)) && race.current.frame >= target {
        return;
    }
    if race.smoke
        && let Mode::Online(client) = &race.mode
        && let Some(state) = client
            .session()
            .and_then(|session| session.confirmed_snapshot(target))
    {
        race.current = state;
        return;
    }
    let mut bits = 0;
    for (pressed, bit) in [
        (
            keys.pressed(KeyCode::ArrowUp) || keys.pressed(KeyCode::KeyW),
            Input::UP,
        ),
        (
            keys.pressed(KeyCode::ArrowDown) || keys.pressed(KeyCode::KeyS),
            Input::DOWN,
        ),
        (
            keys.pressed(KeyCode::ArrowLeft) || keys.pressed(KeyCode::KeyA),
            Input::LEFT,
        ),
        (
            keys.pressed(KeyCode::ArrowRight) || keys.pressed(KeyCode::KeyD),
            Input::RIGHT,
        ),
        (keys.pressed(KeyCode::Space), Input::HANDBRAKE),
    ] {
        if pressed {
            bits |= bit;
        }
    }
    if race.smoke {
        bits = Input::UP;
    }
    let input = Input::from_bits(bits).expect("known controls");
    race.previous = race.current.clone();
    let result = match &mut race.mode {
        Mode::Offline(session) => {
            let state = session.snapshot();
            let mut inputs = (0..state.cars.len())
                .map(|id| nfm_sim::race::practice_input(&state, &track, id))
                .collect::<Vec<_>>();
            inputs[0] = input;
            session.step(inputs);
            Ok(true)
        }
        Mode::Online(client) => client.advance(input).map_err(std::io::Error::other),
    };
    if let Err(error) = result {
        error!(%error, "race stopped");
        race.error = Some(error.to_string());
        return;
    }
    let smoke = race.smoke;
    let next = match &race.mode {
        Mode::Offline(session) => Some(session.snapshot()),
        Mode::Online(client) => client.session().map(|session| {
            if smoke {
                session
                    .confirmed_snapshot(target)
                    .unwrap_or_else(|| session.snapshot())
            } else {
                session.snapshot()
            }
        }),
    };
    if let Some(next) = next {
        race.current = next;
    }
}
pub(super) fn exit(
    keys: Res<ButtonInput<KeyCode>>,
    mut race: ResMut<Race>,
    mut commands: Commands,
    mut app_exit: MessageWriter<AppExit>,
) {
    if race.smoke
        && let Some(error) = &race.error
    {
        eprintln!("Smoke race failed: {error}");
        app_exit.write(AppExit::error());
        return;
    }
    if race.smoke
        && matches!(race.mode, Mode::Offline(_))
        && !race.captured
        && race.current.frame >= race.definition.tick_hz() * 3
    {
        use bevy::render::view::screenshot::{Screenshot, save_to_disk};
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk("target/race-smoke.png"));
        race.captured = true;
    }
    let confirmed = match &race.mode {
        Mode::Offline(_) => true,
        Mode::Online(client) => client
            .session()
            .and_then(|session| session.confirmed_snapshot(race.definition.tick_hz() * 6))
            .is_some(),
    };
    if keys.just_pressed(KeyCode::Escape)
        || (race.smoke && race.current.frame >= race.definition.tick_hz() * 6 && confirmed)
    {
        if race.smoke {
            println!(
                "Rendered smoke test: {} simulation frames; car z={}",
                race.current.frame, race.current.cars[0].body.z
            );
        }
        app_exit.write(AppExit::Success);
    }
}
