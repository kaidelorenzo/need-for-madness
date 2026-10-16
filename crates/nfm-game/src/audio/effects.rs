//! Local presentation audio. Prediction drives continuous sounds; confirmed state
//! drives one-shots. Nothing here mutates physics, consumes its RNG, or runs on replay.
//!
//! Sample families/banks reference:
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L9265>
#![allow(clippy::needless_pass_by_value)]
use super::effects_bundled::SAMPLES;
use crate::race::{Mode, Race, RacePlugin, RaceSystems};
use bevy::{
    asset::io::{
        AssetSourceBuilder,
        memory::{Dir, MemoryAssetReader},
    },
    audio::{AudioSinkPlayback, Volume},
    prelude::*,
};
use nfm_config::Effects;
use nfm_sim::race::CarSnapshot;
use std::{collections::BTreeMap, path::Path};

pub(crate) struct EffectsSourcesPlugin;
impl Plugin for EffectsSourcesPlugin {
    fn build(&self, app: &mut App) {
        let root = Dir::default();
        for &(name, bytes) in SAMPLES {
            root.insert_asset(Path::new(name), bytes);
        }
        app.register_asset_source(
            "effects",
            AssetSourceBuilder::new(move || Box::new(MemoryAssetReader { root: root.clone() })),
        );
    }
}
pub(crate) struct EffectsPlugin(pub Effects);
impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        if !self.0.enabled {
            return;
        }
        let server = app.world().resource::<AssetServer>();
        let handles = SAMPLES
            .iter()
            .map(|&(name, _)| (name.to_owned(), server.load(format!("effects://{name}"))))
            .collect();
        app.insert_resource(Sounds {
            handles,
            volume: self.0.volume,
            muted: false,
        })
        .init_resource::<EventObserver>()
        .add_systems(FixedUpdate, events.after(RaceSystems::Step))
        .add_systems(Update, (continuous, mute).chain());
    }
}
#[derive(Resource)]
struct Sounds {
    handles: BTreeMap<String, Handle<AudioSource>>,
    volume: f32,
    muted: bool,
}
impl Sounds {
    fn settings(&self, looping: bool) -> PlaybackSettings {
        PlaybackSettings {
            volume: Volume::Linear(self.volume),
            muted: self.muted,
            ..if looping {
                PlaybackSettings::LOOP
            } else {
                PlaybackSettings::DESPAWN
            }
        }
    }
}
#[derive(Component)]
struct EffectVoice;
#[derive(Component)]
struct ContinuousVoice {
    layer: Layer,
    sample: String,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Engine,
    Surface,
}
#[derive(Component)]
struct OneShot;

fn local_player(race: &Race) -> Option<usize> {
    match &race.mode {
        Mode::Offline(_) => Some(0),
        Mode::Online(client) => client.player().map(usize::from),
    }
}
// Presentation choice only: original CarDefine.enginsignature, in CAR_NAMES order.
const BANKS: [u8; 16] = [0, 1, 2, 1, 0, 3, 2, 2, 1, 0, 3, 4, 1, 4, 0, 3];
fn engine_bank(names: &[String], player: usize) -> u8 {
    let name = names.get(if names.len() == 1 { 0 } else { player });
    name.and_then(|name| nfm_sim::catalog::CAR_NAMES.iter().position(|n| n == name))
        .map_or(0, |index| BANKS[index])
}
fn loop_samples(car: &CarSnapshot, bank: u8, max_speed: f32) -> [Option<String>; 2] {
    if car.physics.dest || car.progress.eliminated_at.is_some() {
        return [None, None];
    }
    let speed = car.physics.speed.abs();
    // Five original rev samples; normalize by the selected car's top gear threshold.
    let rev = if speed < 1.0 {
        0
    } else if speed < max_speed * 0.25 {
        1
    } else if speed < max_speed * 0.5 {
        2
    } else if speed < max_speed * 0.75 {
        3
    } else {
        4
    };
    let surface = if !car.physics.wtouch && speed > 20.0 {
        Some("air0.wav")
    } else if car.physics.skid != 0 && speed > 40.0 {
        Some("skid1.wav")
    } else {
        None
    };
    [Some(format!("{bank}{rev}.wav")), surface.map(str::to_owned)]
}
fn continuous(
    mut commands: Commands,
    race: Option<Res<Race>>,
    launch: Res<RacePlugin>,
    sounds: Res<Sounds>,
    voices: Query<(Entity, &ContinuousVoice)>,
) {
    let desired = race
        .as_ref()
        .filter(|race| race.error.is_none())
        .and_then(|race| {
            let player = local_player(race)?;
            let car = race.current.cars.get(player)?;
            #[allow(clippy::cast_precision_loss)]
            let max_speed = race.definition.cars().get(player)?.spec().swits[2] as f32;
            Some(loop_samples(
                car,
                engine_bank(&launch.options.cars, player),
                max_speed,
            ))
        })
        .unwrap_or([None, None]);
    for (layer, wanted) in [Layer::Engine, Layer::Surface].into_iter().zip(desired) {
        let mut retained = false;
        for (entity, voice) in &voices {
            if voice.layer != layer {
                continue;
            }
            if wanted.as_ref() == Some(&voice.sample) {
                retained = true;
            } else {
                commands.entity(entity).despawn();
            }
        }
        if !retained && let Some(sample) = wanted {
            commands.spawn((
                EffectVoice,
                ContinuousVoice {
                    layer,
                    sample: sample.clone(),
                },
                AudioPlayer(sounds.handles[&sample].clone()),
                sounds.settings(true),
            ));
        }
    }
}

#[derive(Resource, Default)]
struct EventObserver {
    frame: Option<u32>,
    previous: Option<CarSnapshot>,
    last_impact: Option<u32>,
    start_label: Option<String>,
}
impl EventObserver {
    fn observe(&mut self, frame: u32, car: &CarSnapshot, hz: u32) -> Vec<&'static str> {
        if self.frame.is_some_and(|last| frame <= last) {
            return Vec::new();
        }
        self.frame = Some(frame);
        let mut samples = Vec::new();
        if let Some(old) = self.previous.as_ref().filter(|old| old.id == car.id) {
            if (car.progress.completed_laps, car.progress.next_checkpoint)
                != (old.progress.completed_laps, old.progress.next_checkpoint)
            {
                samples.push("checkpoint.wav");
            }
            if car.progress.repair.repairs > old.progress.repair.repairs {
                samples.push("carfixed.wav");
            }
            if car.physics.power - old.physics.power > 1.0 {
                samples.push("powerup.wav");
            }
            if car.physics.dest && !old.physics.dest {
                samples.push("firewasted.wav");
            }
            let damage = car.physics.hitmag.saturating_sub(old.physics.hitmag);
            if damage > 0
                && self
                    .last_impact
                    .is_none_or(|last| frame.saturating_sub(last) >= (hz / 10).max(1))
            {
                samples.push(if damage >= 170 {
                    "crash1.wav"
                } else {
                    "lowcrash1.wav"
                });
                self.last_impact = Some(frame);
            }
        }
        self.previous = Some(car.clone());
        samples
    }
}
fn events(
    mut commands: Commands,
    race: Option<Res<Race>>,
    sounds: Res<Sounds>,
    mut observer: ResMut<EventObserver>,
    voices: Query<(), With<OneShot>>,
) {
    let Some(race) = race.filter(|race| race.error.is_none()) else {
        return;
    };
    let mut budget = 8_usize.saturating_sub(voices.iter().count());
    let start_label = race.start.label(race.definition.tick_hz());
    if observer.start_label != start_label {
        observer.start_label.clone_from(&start_label);
        if let Some(sample) = countdown_sample(start_label.as_deref())
            && budget > 0
        {
            budget -= 1;
            commands.spawn((
                EffectVoice,
                OneShot,
                AudioPlayer(sounds.handles[sample].clone()),
                sounds.settings(false),
            ));
        }
    }
    let Some(player) = local_player(&race) else {
        return;
    };
    // Retain the real initial baseline so an event on the first completed step
    // is audible too. This state precedes prediction and cannot be rolled back.
    if observer.frame.is_none()
        && race.previous.frame == 0
        && let Some(car) = race.previous.cars.get(player)
    {
        observer.observe(0, car, race.definition.tick_hz());
    }
    let last_observed = observer.frame;
    let mut emit = |frame, car: &CarSnapshot, budget: &mut usize| {
        for sample in observer.observe(frame, car, race.definition.tick_hz()) {
            if *budget == 0 {
                break;
            }
            *budget -= 1;
            commands.spawn((
                EffectVoice,
                OneShot,
                AudioPlayer(sounds.handles[sample].clone()),
                sounds.settings(false),
            ));
        }
    };
    match &race.mode {
        Mode::Offline(_) => {
            if let Some(car) = race.current.cars.get(player) {
                emit(race.current.frame, car, &mut budget);
            }
        }
        Mode::Online(client) => {
            let Some(session) = client.session() else {
                return;
            };
            let Some(confirmed) = session.confirmed_through() else {
                return;
            };
            // GGRS retains a bounded set of snapshots. Consume available confirmed
            // boundaries in order; never play speculative or re-simulated one-shots.
            let end = confirmed.saturating_add(1);
            let start = last_observed
                .map_or(end.saturating_sub(255), |frame| frame.saturating_add(1))
                .max(end.saturating_sub(255));
            for frame in start..=end {
                if let Some(snapshot) = session.confirmed_snapshot(frame)
                    && let Some(car) = snapshot.cars.get(player)
                {
                    emit(frame, car, &mut budget);
                }
            }
        }
    }
}

fn countdown_sample(label: Option<&str>) -> Option<&'static str> {
    match label {
        Some("3") => Some("three.wav"),
        Some("2") => Some("two.wav"),
        Some("1") => Some("one.wav"),
        Some("GO!") => Some("go.wav"),
        _ => None,
    }
}
fn mute(
    keys: Res<ButtonInput<KeyCode>>,
    mut sounds: ResMut<Sounds>,
    mut voices: Query<(Option<&mut AudioSink>, &mut PlaybackSettings), With<EffectVoice>>,
) {
    if !keys.just_pressed(KeyCode::KeyN) {
        return;
    }
    sounds.muted = !sounds.muted;
    for (sink, mut settings) in &mut voices {
        settings.muted = sounds.muted;
        if let Some(mut sink) = sink {
            if sounds.muted {
                sink.mute();
            } else {
                sink.unmute();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::audio::Decodable;
    use nfm_sim::race::{Simulation, Track};

    fn car() -> CarSnapshot {
        Simulation::new(Track::default()).snapshot().cars.remove(0)
    }
    #[test]
    fn bundled_wavs_decode_to_audible_samples() {
        for &(name, bytes) in SAMPLES {
            let source = AudioSource {
                bytes: bytes.into(),
            };
            assert!(
                source.decoder().any(|sample| sample.abs() > 0.001),
                "{name}"
            );
        }
    }
    #[test]
    fn countdown_labels_select_the_original_voice_samples() {
        assert_eq!(countdown_sample(Some("3")), Some("three.wav"));
        assert_eq!(countdown_sample(Some("2")), Some("two.wav"));
        assert_eq!(countdown_sample(Some("1")), Some("one.wav"));
        assert_eq!(countdown_sample(Some("GO!")), Some("go.wav"));
        assert_eq!(countdown_sample(None), None);
    }
    #[test]
    fn confirmed_events_do_not_repeat_on_replay_or_duplicate_boundaries() {
        let mut observer = EventObserver::default();
        let mut car = car();
        assert_eq!(observer.observe(0, &car, 60), [] as [&str; 0]);
        car.progress.next_checkpoint += 1;
        car.progress.repair.repairs += 1;
        car.physics.power += 10.0;
        car.physics.hitmag += 200;
        car.physics.dest = true;
        assert_eq!(
            observer.observe(1, &car, 60),
            [
                "checkpoint.wav",
                "carfixed.wav",
                "powerup.wav",
                "firewasted.wav",
                "crash1.wav"
            ]
        );
        assert_eq!(observer.observe(1, &car, 60), [] as [&str; 0]);
        assert_eq!(observer.observe(0, &car, 60), [] as [&str; 0]);
        assert_eq!(observer.observe(2, &car, 60), [] as [&str; 0]);
    }
    #[test]
    fn collision_cooldown_uses_simulation_time() {
        for hz in [30, 60, 120, 240] {
            let mut observer = EventObserver::default();
            let mut car = car();
            observer.observe(0, &car, hz);
            car.physics.hitmag += 20;
            assert_eq!(observer.observe(1, &car, hz), ["lowcrash1.wav"]);
            car.physics.hitmag += 20;
            assert_eq!(observer.observe(2, &car, hz), [] as [&str; 0]);
            car.physics.hitmag += 20;
            assert_eq!(observer.observe(1 + hz / 10, &car, hz), ["lowcrash1.wav"]);
        }
    }
    #[test]
    fn continuous_layers_follow_state_and_stop_at_destruction() {
        let mut car = car();
        car.physics.speed = 150.0;
        car.physics.wtouch = false;
        assert_eq!(
            loop_samples(&car, 3, 200.0),
            [Some("34.wav".into()), Some("air0.wav".into())]
        );
        car.physics.wtouch = true;
        car.physics.skid = 2;
        assert_eq!(
            loop_samples(&car, 3, 200.0)[1].as_deref(),
            Some("skid1.wav")
        );
        car.physics.dest = true;
        assert_eq!(loop_samples(&car, 3, 200.0), [None, None]);
        assert_eq!(engine_bank(&["masheen".into()], 5), 4);
        assert_eq!(engine_bank(&["custom.rad".into()], 0), 0);
    }
}
