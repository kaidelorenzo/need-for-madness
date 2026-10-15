// Bevy SystemParam values are supplied by the scheduler, not ordinary borrowed calls.
#![allow(clippy::needless_pass_by_value)]
// Presentation and hardware input only. Authoritative physics lives in nfm-sim.
use bevy::prelude::*;

mod presentation;
use nfm_net::client::Client;
use nfm_sim::{
    input::Input,
    race::{Simulation, Snapshot, Track},
    rollback::Session,
};
use presentation::{camera, hud, present, setup, sync_cars};
use std::{
    error::Error,
    net::SocketAddr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Resource)]
struct Race {
    mode: Mode,
    previous: Snapshot,
    current: Snapshot,
    error: Option<String>,
    definition: Arc<nfm_sim::definition::RaceDefinition>,
    smoke: bool,
    captured: bool,
}
enum Mode {
    Offline(Session),
    Online(Client),
}
fn main() -> Result<(), Box<dyn Error>> {
    let mut options = nfm_content::RaceOptions::default();
    let mut args = std::env::args().skip(1);
    let mut server = None;
    let mut smoke = false;
    let mut players = None;
    while let Some(arg) = args.next() {
        if options.argument(&arg, &mut args)? {
            continue;
        }
        match arg.as_str() {
            "--help" => {
                println!(
                    "Usage: nfm-game [--players COUNT | --connect IP:PORT] [--smoke]\n{}",
                    nfm_content::SELECTION_HELP
                );
                return Ok(());
            }

            "--connect" => {
                server = Some(
                    args.next()
                        .ok_or("--connect requires host:port")?
                        .parse::<SocketAddr>()?,
                );
            }
            "--smoke" => smoke = true,
            "--players" => {
                players = Some(nfm_sim::roster::PlayerCount::new(
                    args.next().ok_or("--players needs a count")?.parse()?,
                )?);
            }
            _ => {
                return Err(format!("unknown argument {arg}; use --help").into());
            }
        }
    }
    if server.is_some() && players.is_some() {
        return Err(
            "--players is configured on the coordinator; clients negotiate the roster".into(),
        );
    }
    let selection = options.selection()?;
    let players = players.unwrap_or(nfm_sim::roster::PlayerCount::new(
        options.cars.len().max(2),
    )?);
    let definition = Arc::new(selection.for_players(players)?);
    let initial = Simulation::from_definition(&definition).snapshot();
    let mode = if let Some(server) = server {
        let nonce = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
        Mode::Online(Client::with_definition(server, nonce, selection)?)
    } else {
        Mode::Offline(Session::new(Simulation::from_definition(&definition), 0))
    };
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Need for Madness · Race prototype".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb_u8(
            definition.track().sky[0],
            definition.track().sky[1],
            definition.track().sky[2],
        )))
        .insert_resource(definition.track().clone())
        .insert_resource(Time::<Fixed>::from_hz(f64::from(definition.tick_hz())))
        .insert_resource(Race {
            mode,
            definition: definition.clone(),
            previous: initial.clone(),
            current: initial,
            error: None,
            smoke,
            captured: false,
        })
        .add_systems(Startup, setup)
        .add_systems(PreUpdate, poll_network)
        .add_systems(FixedUpdate, tick)
        .add_systems(Update, (sync_cars, present, camera, hud, exit).chain())
        .run();
    Ok(())
}

fn poll_network(mut race: ResMut<Race>) {
    if race.error.is_some() {
        return;
    }
    let current_players = race.current.cars.len();
    let definition = race.definition.clone();
    if let Mode::Online(client) = &mut race.mode {
        if let Err(error) = client.poll() {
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
    if race.smoke && race.current.frame >= race.definition.tick_hz() * 6 {
        if let Mode::Online(client) = &race.mode
            && let Some(session) = client.session()
        {
            race.current = session.snapshot();
        }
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
            let frame = session.frame();
            let state = session.snapshot();
            let mut inputs = (0..state.cars.len())
                .map(|id| nfm_sim::race::practice_input(&state, &track, id))
                .collect::<Vec<_>>();
            inputs[0] = input;
            session
                .confirm(frame, inputs)
                .and_then(|()| session.advance(input))
                .map_err(std::io::Error::other)
        }
        Mode::Online(client) => client.advance(input),
    };
    if let Err(error) = result {
        race.error = Some(error.to_string());
        return;
    }
    let next = match &race.mode {
        Mode::Offline(session) => Some(session.snapshot()),
        Mode::Online(client) => client.session().map(Session::snapshot),
    };
    if let Some(next) = next {
        race.current = next;
    }
}
fn exit(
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
            .and_then(Session::confirmed_through)
            .is_some_and(|frame| frame >= race.definition.tick_hz() * 6 - 1),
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
