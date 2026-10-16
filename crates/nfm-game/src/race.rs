//! Application lifecycle, hardware input, and simulation scheduling.
// Bevy system parameters are supplied by the scheduler.
#![allow(clippy::needless_pass_by_value)]
use crate::content::{CarAsset, SelectionPaths, StageAsset};
use crate::input::LocalInput;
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
    pub(super) start: StartSequence,
}
pub(super) enum Mode {
    Offline(Box<Simulation>),
    Online(Box<Client>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StartSequence {
    Waiting,
    Countdown { ticks_left: u32 },
    Go { ticks_left: u32 },
    Running,
}
impl StartSequence {
    fn new(online: bool, smoke: bool, tick_hz: u32) -> Self {
        if smoke {
            Self::Running
        } else if online {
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
    pub players: Option<PlayerCount>,
    pub smoke: bool,
}
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum RaceSystems {
    Load,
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
            .add_systems(PreUpdate, poll_network.run_if(resource_exists::<Race>))
            .add_plugins(crate::input::InputPlugin)
            .add_systems(
                FixedUpdate,
                tick.in_set(RaceSystems::Step)
                    .run_if(resource_exists::<Race>),
            );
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
            info!(humans = race.definition.humans().get(), bots = race.definition.bot_count(), tick_hz = race.definition.tick_hz(), stage = %race.definition.track().name, "race content ready");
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
        let selection = self
            .options
            .assemble(track, cars, self.options.selection_humans()?)?;
        let players = self
            .players
            .map_or_else(|| self.options.selection_humans(), Ok)?;
        if self.server.is_none() && players.get() != 1 {
            return Err("offline play supports one human; use race.bots for opponents".into());
        }
        let definition = Arc::new(selection.for_humans(players)?);
        let initial = Simulation::from_definition(&definition).snapshot();
        let mode = if let Some(server) = self.server {
            let nonce = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
            Mode::Online(Box::new(Client::with_definition(server, nonce, selection)?))
        } else {
            Mode::Offline(Box::new(Simulation::from_definition(&definition)))
        };
        let start = StartSequence::new(self.server.is_some(), self.smoke, definition.tick_hz());
        Ok(Race {
            mode,
            previous: initial.clone(),
            current: initial,
            error: None,
            definition,
            smoke: self.smoke,
            captured: false,
            start,
        })
    }
}
fn poll_network(mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    let current_players = race.current.cars.len() - race.definition.bot_count();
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
            let negotiated = Arc::new(
                definition
                    .for_humans(config.players)
                    .expect("client validated roster"),
            );
            let next = client.session().map_or_else(
                || Simulation::from_definition(&negotiated).snapshot(),
                Session::snapshot,
            );
            race.definition = negotiated;
            race.previous = next.clone();
            race.current = next;
        }
    }
}
fn tick(local: Res<LocalInput>, mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    let ready = match &race.mode {
        Mode::Offline(_) => true,
        Mode::Online(client) => client.started(),
    };
    let tick_hz = race.definition.tick_hz();
    if !race.start.advance(ready, tick_hz) {
        race.previous = race.current.clone();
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
    let input = if race.smoke {
        Input::from_bits(Input::UP).expect("known controls")
    } else {
        local.0
    };
    race.previous = race.current.clone();
    let result = match &mut race.mode {
        Mode::Offline(session) => {
            session.step([input]);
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

#[cfg(test)]
mod tests {
    use super::StartSequence;

    #[test]
    fn offline_countdown_holds_simulation_for_three_seconds() {
        let mut start = StartSequence::new(false, false, 120);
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
    fn online_countdown_waits_for_the_session_and_smoke_skips_it() {
        let mut online = StartSequence::new(true, false, 60);
        assert!(!online.advance(false, 60));
        assert_eq!(online, StartSequence::Waiting);
        assert!(!online.advance(true, 60));
        assert_eq!(online.label(60).as_deref(), Some("3"));

        let mut smoke = StartSequence::new(false, true, 120);
        assert!(smoke.advance(true, 120));
        assert_eq!(smoke, StartSequence::Running);
    }
}
