//! Drives the ordinary menu controls on the native laptop release path.
use super::{Action, Page, PreviewStatus, navigation, network::Choice, settings};
use crate::race::{PauseChoice, Race, RacePhase, RaceUi, StartSequence};
use bevy::{
    camera::Hdr,
    prelude::*,
    window::{Monitor, OnMonitor, PresentMode, PrimaryWindow},
};
use std::sync::OnceLock;

static ACTIVE: OnceLock<()> = OnceLock::new();

pub(super) fn seed() -> Option<u64> {
    ACTIVE.get().map(|()| 2)
}

#[derive(Resource, Default)]
struct Replay {
    step: usize,
    after: f64,
}

pub(crate) fn install(app: &mut App) {
    ACTIVE.get_or_init(|| ());
    app.init_resource::<Replay>()
        .add_systems(Update, drive.before(navigation::dispatch));
}

fn verify_display(world: &mut World, hdr_enabled: bool, msaa: Msaa) {
    let (window, monitor) = world
        .query_filtered::<(&Window, &OnMonitor), With<PrimaryWindow>>()
        .single(world)
        .unwrap();
    assert_eq!(window.present_mode, PresentMode::Fifo);
    let refresh_millihertz = world
        .get::<Monitor>(monitor.0)
        .and_then(|monitor| monitor.refresh_rate_millihertz)
        .filter(|rate| *rate > 0)
        .expect("performance replay requires a reported display refresh rate");
    info!(
        target: "nfm_perf",
        width = window.physical_width(),
        height = window.physical_height(),
        scale = window.resolution.scale_factor(),
        refresh_millihertz,
        "replay display"
    );
    let settings = &world.resource::<settings::Values>().display;
    assert!(settings.fullscreen);
    assert_eq!(settings.hdr, hdr_enabled);
    let (hdr, sample_count) = world
        .query_filtered::<(Has<Hdr>, &Msaa), With<crate::presentation::RaceCamera>>()
        .single(world)
        .unwrap();
    assert_eq!((hdr, *sample_count), (hdr_enabled, msaa));
}

fn drive(world: &mut World) {
    use navigation::Intent::{Choose, CloseSettings, Menu, Pause, Setting, Settings};

    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let replay = world.resource::<Replay>();
    assert!(
        now < 35.0,
        "performance replay timed out at step {}",
        replay.step
    );
    if now < replay.after {
        return;
    }
    let step = replay.step;
    let panel = world.resource::<settings::Panel>();
    let phase = *world.resource::<State<RacePhase>>().get();
    let page = world.get_resource::<Page>().copied();
    let ready = matches!(
        world.get_resource::<PreviewStatus>(),
        Some(PreviewStatus::Ready)
    );
    let start = world.get_resource::<Race>().map(|race| race.start);
    let paused = world.resource::<RaceUi>().is_open();
    let (marker, intent, delay) = match step {
        0 if ready && page == Some(Page::Home) => ("menu-ready", None, 0.75),
        1 => ("settings-open", Some(Settings), 0.2),
        2 if panel.open => ("select-off", Some(Setting(settings::Row::Msaa, true)), 0.05),
        3 => ("select-2x", Some(Setting(settings::Row::Msaa, true)), 0.05),
        4 => ("apply-2x", Some(CloseSettings), 0.0),
        5 if !panel.open => ("menu-2x", None, 0.25),
        6 => ("settings-reopen", Some(Settings), 0.2),
        7 if panel.open => ("select-4x", Some(Setting(settings::Row::Msaa, true)), 0.05),
        8 => ("apply-4x", Some(CloseSettings), 0.0),
        9 if !panel.open => ("menu-4x", None, 0.75),
        10 => ("single-player", Some(Choose(Choice::Freeplay)), 0.2),
        11 if page == Some(Page::Singleplayer) => ("tracks", Some(Choose(Choice::Freeplay)), 0.2),
        12 if ready && page == Some(Page::Tracks) => ("cars", Some(Menu(Action::Confirm)), 0.2),
        13 if ready && page == Some(Page::Cars) => ("launch", Some(Menu(Action::Confirm)), 0.0),
        14 if phase == RacePhase::Racing
            && matches!(start, Some(StartSequence::Countdown { .. })) =>
        {
            ("countdown", None, 0.0)
        }
        15 if matches!(
            start,
            Some(StartSequence::Go { .. } | StartSequence::Running)
        ) =>
        {
            ("driving", None, 10.0)
        }
        16 => ("pause", None, 0.0),
        17 if paused => ("pause-idle", None, 3.0),
        18 => ("resume", Some(Pause(PauseChoice::Resume)), 0.5),
        19 if !paused => ("pause-again", None, 0.0),
        20 if paused => ("return", Some(Pause(PauseChoice::MainMenu)), 0.0),
        21 if phase == RacePhase::Menu && ready => ("returned", None, 0.75),
        22 => ("hdr-open", Some(Settings), 0.2),
        23 if panel.open => ("hdr-disable", Some(Setting(settings::Row::Hdr, true)), 0.05),
        24 => ("apply-sdr", Some(CloseSettings), 0.0),
        25 if !panel.open => ("menu-sdr", None, 0.5),
        26 => ("hdr-reopen", Some(Settings), 0.2),
        27 if panel.open => ("hdr-enable", Some(Setting(settings::Row::Hdr, true)), 0.05),
        28 => ("apply-hdr", Some(CloseSettings), 0.0),
        29 if !panel.open => ("menu-hdr", None, 0.5),
        30 => ("complete", None, 0.0),
        _ => return,
    };
    if let Some(intent) = intent {
        let Some(entity) = world
            .query::<(Entity, &navigation::Control)>()
            .iter(world)
            .find(|(_, control)| control.enabled && control.intent == intent)
            .map(|(entity, _)| entity)
        else {
            return;
        };
        world.trigger(bevy::ui_widgets::Activate { entity });
    }
    apply_marker(world, marker);
    info!(target: "nfm_perf", marker, "replay phase");
    let mut replay = world.resource_mut::<Replay>();
    replay.step += 1;
    replay.after = now + delay;
}

fn apply_marker(world: &mut World, marker: &str) {
    match marker {
        "menu-ready" | "menu-4x" | "returned" | "menu-hdr" => {
            verify_display(world, true, Msaa::Sample4);
        }
        "menu-2x" => verify_display(world, true, Msaa::Sample2),
        "menu-sdr" => verify_display(world, false, Msaa::Sample4),
        "pause" | "pause-again" => {
            let window = world
                .query_filtered::<Entity, With<PrimaryWindow>>()
                .single(world)
                .unwrap();
            world.write_message(bevy::input::keyboard::KeyboardInput {
                key_code: KeyCode::Escape,
                logical_key: bevy::input::keyboard::Key::Escape,
                state: bevy::input::ButtonState::Pressed,
                repeat: false,
                text: None,
                window,
            });
            // Releasing after this input suppresses a held key on the next pause.
        }
        "pause-idle" | "return" => world
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::Escape),
        "complete" => {
            world.write_message(AppExit::Success);
        }
        _ => {}
    }
    if marker == "driving" {
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowUp);
    } else if marker == "pause" {
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::ArrowUp);
    }
}
