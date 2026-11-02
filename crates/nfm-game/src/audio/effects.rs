//! Local presentation audio. Prediction drives continuous sounds; confirmed state
//! drives one-shots. Nothing here mutates physics, consumes its RNG, or runs on replay.
//!
//! Sample families/banks reference:
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L9265>
#![allow(clippy::needless_pass_by_value)]
use super::effect_asset::{EffectAudio, EffectLoader};
use super::effects_bundled::SAMPLES;
use crate::{
    presentation::CameraSettings,
    race::{Mode, Race, RaceSettings, RaceSystems},
};
use bevy::audio::AddAudioSource;
use bevy::{
    asset::io::{
        AssetSourceBuilder,
        memory::{Dir, MemoryAssetReader},
    },
    audio::{AudioSinkPlayback, SpatialAudioSink, SpatialScale, Volume},
    prelude::*,
};
use nfm_config::Effects;
use nfm_sim::race::{CarSnapshot, PlayerId};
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
        app.add_audio_source::<EffectAudio>()
            .init_asset_loader::<EffectLoader>();
        let server = app.world().resource::<AssetServer>();
        let handles = SAMPLES
            .iter()
            .map(|&(name, _)| (name.to_owned(), server.load(format!("effects://{name}"))))
            .collect();
        app.insert_resource(Sounds {
            handles,
            volume: if self.0.enabled { self.0.volume } else { 0.0 },
            muted: false,
        })
        .init_resource::<EventObserver>()
        .init_resource::<CameraSettings>()
        .init_resource::<crate::input::ControllerInput>()
        .add_systems(FixedUpdate, events.after(RaceSystems::Step))
        .add_systems(
            Update,
            (levels, continuous, mute, pause)
                .chain()
                .in_set(super::PlaybackUpdate),
        )
        .add_systems(
            OnEnter(crate::race::RacePhase::Menu),
            cleanup.in_set(crate::menu::MenuSetup::Cleanup),
        );
    }
}
#[derive(Resource)]
pub(super) struct Sounds {
    handles: BTreeMap<String, Handle<EffectAudio>>,
    pub(super) volume: f32,
    pub(super) muted: bool,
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
    fn spatial_settings(&self, looping: bool) -> PlaybackSettings {
        self.settings(looping)
            .with_spatial(true)
            // Race geometry uses hundredths of a legacy unit. Compressing Bevy
            // world positions gives useful panning without silencing a nearby car.
            .with_spatial_scale(SpatialScale::new(0.05))
    }
}
#[derive(Component)]
struct EffectVoice;
#[derive(Component)]
struct ContinuousVoice {
    layer: Layer,
    player: u8,
    sample: String,
    spatial: bool,
    gain: f32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Engine,
    Surface,
}
const NEARBY_OPPONENT_DISTANCE: f32 = 80.0;

fn audio_position(car: &CarSnapshot) -> Vec3 {
    let [x, y, z] = car.world_pose().position;
    Vec3::new(x, y, z) * 0.01
}
#[derive(Component)]
struct OneShot;
#[derive(Component)]
struct ImportantVoice;

fn local_player(race: &Race) -> Option<usize> {
    race.mode.player()
}
// Presentation choice only: original CarDefine.enginsignature, in CAR_NAMES order.
const BANKS: [u8; 16] = [0, 1, 2, 1, 0, 3, 2, 2, 1, 0, 3, 4, 1, 4, 0, 3];
fn engine_bank(names: &[String], player: usize) -> u8 {
    let name = names.get(if names.len() == 1 { 0 } else { player });
    name.and_then(|name| nfm_sim::catalog::CAR_NAMES.iter().position(|n| n == name))
        .map_or(0, |index| BANKS[index])
}

fn crash_sample(damage: i32, variant: u8) -> &'static str {
    match (damage >= 170, variant % 3) {
        (true, 0) => "crash1.wav",
        (true, 1) => "crash2.wav",
        (true, _) => "crash3.wav",
        (false, 0) => "lowcrash1.wav",
        (false, 1) => "lowcrash2.wav",
        (false, _) => "lowcrash3.wav",
    }
}

fn loop_samples(car: &CarSnapshot, bank: u8, switches: [f32; 3]) -> [Option<String>; 2] {
    if car.physics.dest || car.progress.eliminated_at.is_some() {
        return [None, None];
    }
    let speed = car.physics.speed.abs();
    let max_speed = switches[2];
    // Five original rev samples; normalize by the selected car's top gear threshold.
    let rev = if speed < 1.0 {
        0
    } else if car.physics.power >= 98.0 && car.physics.mtouch && !car.physics.capsized {
        // xtGraphics.playsounds selects sparkeng(2/3) at full power;
        // sparkeng increments that index before selecting the original loop.
        3 + usize::from(speed > switches[1])
    } else if speed < max_speed * 0.25 {
        1
    } else if speed < max_speed * 0.5 {
        2
    } else if speed < max_speed * 0.75 {
        3
    } else {
        4
    };
    let surface = (!car.physics.wtouch && speed > 20.0).then(|| "air0.wav".to_owned());
    [Some(format!("{bank}{rev}.wav")), surface]
}
type ContinuousVoices<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut ContinuousVoice,
        &'static mut Transform,
        Option<&'static mut AudioSink>,
        Option<&'static mut SpatialAudioSink>,
    ),
>;

fn continuous(
    mut commands: Commands,
    race: Option<Res<Race>>,
    camera: Res<CameraSettings>,
    settings: Option<Res<RaceSettings>>,
    sounds: Res<Sounds>,
    time: Res<Time>,
    mut voices: ContinuousVoices,
) {
    let mut desired = race
        .as_ref()
        .filter(|race| race.error.is_none())
        .zip(settings.as_deref())
        .and_then(|(race, settings)| {
            desired_loops(race, &settings.options.cars, camera.spectated_player)
        })
        .unwrap_or_default();
    // Crossfade original rev recordings instead of repeatedly cutting a loop at
    // speed-band boundaries. A returning sample reuses its still-fading voice.
    let fade = (time.delta_secs() / 0.08).min(1.0);
    for (entity, mut voice, mut transform, regular, spatial) in &mut voices {
        let wanted = desired.iter_mut().find(|wanted| {
            wanted.player == voice.player
                && wanted.layer == voice.layer
                && wanted.sample == voice.sample
                && wanted.spatial == voice.spatial
                && !wanted.retained
        });
        let target = if let Some(wanted) = wanted {
            wanted.retained = true;
            transform.translation = wanted.position;
            1.0
        } else {
            0.0
        };
        voice.gain = approach_gain(voice.gain, target, fade);
        if target == 0.0 && voice.gain == 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let volume =
            Volume::Linear(sounds.volume * voice.gain * if voice.spatial { 0.25 } else { 1.0 });
        if let Some(mut sink) = regular {
            sink.set_volume(volume);
        }
        if let Some(mut sink) = spatial {
            sink.set_volume(volume);
        }
    }
    for wanted in desired.into_iter().filter(|wanted| !wanted.retained) {
        let mut settings = if wanted.spatial {
            sounds.spatial_settings(true)
        } else {
            sounds.settings(true)
        };
        settings.volume = Volume::Linear(0.0);
        commands.spawn((
            EffectVoice,
            ContinuousVoice {
                layer: wanted.layer,
                player: wanted.player,
                sample: wanted.sample.clone(),
                spatial: wanted.spatial,
                gain: 0.0,
            },
            AudioPlayer(sounds.handles[&wanted.sample].clone()),
            settings,
            Transform::from_translation(wanted.position),
        ));
    }
}

fn approach_gain(current: f32, target: f32, step: f32) -> f32 {
    if target > current {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

struct DesiredLoop {
    layer: Layer,
    player: u8,
    sample: String,
    spatial: bool,
    position: Vec3,
    retained: bool,
}

fn desired_loops(
    race: &Race,
    names: &[String],
    selected: Option<PlayerId>,
) -> Option<Vec<DesiredLoop>> {
    if race.is_finished() {
        return None;
    }
    let local = local_player(race)?;
    let local_car = race.current.cars.get(local)?;
    let local_position = audio_position(
        race.current
            .cars
            .get(race.viewed_player(selected))
            .unwrap_or(local_car),
    );
    let mut desired = Vec::new();
    for (index, car) in race.current.cars.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let switches = race
            .definition
            .cars()
            .get(index)?
            .spec()
            .swits
            .map(|v| v as f32);
        let samples = loop_samples(car, engine_bank(names, index), switches);
        let position = audio_position(car);
        if index == local {
            for (layer, sample) in [Layer::Engine, Layer::Surface].into_iter().zip(samples) {
                if let Some(sample) = sample {
                    desired.push(DesiredLoop {
                        layer,
                        player: car.id.0,
                        sample,
                        spatial: false,
                        position: Vec3::ZERO,
                        retained: false,
                    });
                }
            }
        } else if position.distance(local_position) <= NEARBY_OPPONENT_DISTANCE
            && let Some(sample) = samples[0].clone()
        {
            desired.push(DesiredLoop {
                layer: Layer::Engine,
                player: car.id.0,
                sample,
                spatial: true,
                position,
                retained: false,
            });
        }
    }
    Some(desired)
}

#[derive(Resource, Default)]
struct EventObserver {
    round: Option<u32>,
    frame: Option<u32>,
    previous: Option<CarSnapshot>,
    last_impact: Option<u32>,
    opponent_frame: Option<u32>,
    opponent_damage: BTreeMap<u8, i32>,
    last_opponent_impact: BTreeMap<u8, u32>,
    impact_variant: u8,
    skid_variants: [u8; 2],
    last_skid_event: u32,
    skid_ready_at: u32,
    crash_ready_at: u32,
    opponent_impact_variant: BTreeMap<u8, u8>,
    start_label: Option<String>,
}
impl EventObserver {
    fn begin_round(&mut self, round: u32) -> bool {
        let changed = self.round.is_some_and(|previous| previous != round);
        if changed {
            let start_label = self.start_label.take();
            *self = Self {
                start_label,
                ..Default::default()
            };
        }
        self.round = Some(round);
        changed
    }
    fn observe(&mut self, frame: u32, car: &CarSnapshot, hz: u32) -> Vec<&'static str> {
        if self.frame.is_some_and(|last| frame <= last) {
            return Vec::new();
        }
        self.frame = Some(frame);
        let mut samples = Vec::new();
        if let Some(old) = self.previous.as_ref().filter(|old| old.id == car.id) {
            if (car.progress.completed_laps, car.progress.next_checkpoint)
                != (old.progress.completed_laps, old.progress.next_checkpoint)
                && car.progress.finished_at.is_none()
            {
                samples.push("checkpoint.wav");
            }
            if car.progress.repair.repairs > old.progress.repair.repairs {
                samples.push("carfixed.wav");
            }
            // A landed stunt can earn a reserve at maximum power, so a power
            // delta misses valid rewards. Observe the settled award boundary.
            if car.physics.trcnt == 10
                && old.physics.trcnt != 10
                && (car.physics.travxy.abs() > 90.0
                    || car.physics.travzy.abs() > 90.0
                    || car.physics.travxz.abs() > 90.0
                    || car.physics.rtab
                    || car.physics.ftab
                    || car.physics.btab
                    || car.physics.surfer)
            {
                samples.push("powerup.wav");
            }
            if car.physics.dest && !old.physics.dest {
                samples.push("firewasted.wav");
            }
            if car.physics.tire_impact_events != old.physics.tire_impact_events
                && frame >= self.crash_ready_at
            {
                samples.push("tires.wav");
                self.crash_ready_at = frame.saturating_add(java_updates(3, hz));
            }
            let damage = car.physics.hitmag.saturating_sub(old.physics.hitmag);
            if damage > 0
                && frame >= self.crash_ready_at
                && self
                    .last_impact
                    .is_none_or(|last| frame.saturating_sub(last) >= (hz / 10).max(1))
            {
                samples.push(crash_sample(damage, self.impact_variant));
                self.impact_variant = self.impact_variant.wrapping_add(1);
                self.last_impact = Some(frame);
                // xtGraphics.crash sets `bfcrash = 2`, which prevents a skid
                // voice during the immediately following Java updates.
                self.crash_ready_at = frame.saturating_add(java_updates(2, hz));
            }
            if car.physics.skid_events != self.last_skid_event {
                self.last_skid_event = car.physics.skid_events;
                if frame >= self.skid_ready_at && frame >= self.crash_ready_at {
                    let dusty = usize::from(car.physics.skid_surface != 0);
                    samples.push(skid_sample(self.skid_variants[dusty], dusty != 0));
                    self.skid_variants[dusty] = self.skid_variants[dusty].wrapping_add(1);
                    self.skid_ready_at = frame.saturating_add(java_updates(35, hz));
                }
            }
        }
        self.previous = Some(car.clone());
        samples
    }
    fn observe_opponents(
        &mut self,
        frame: u32,
        cars: &[CarSnapshot],
        local: usize,
        hz: u32,
    ) -> Vec<SpatialImpact> {
        if self.opponent_frame.is_some_and(|last| frame <= last) {
            return Vec::new();
        }
        self.opponent_frame = Some(frame);
        let mut impacts = Vec::new();
        for (index, car) in cars.iter().enumerate() {
            if index == local {
                continue;
            }
            let previous = self.opponent_damage.insert(car.id.0, car.physics.hitmag);
            let Some(damage) = previous.map(|old| car.physics.hitmag.saturating_sub(old)) else {
                continue;
            };
            let ready = self
                .last_opponent_impact
                .get(&car.id.0)
                .is_none_or(|last| frame.saturating_sub(*last) >= (hz / 10).max(1));
            if damage > 0 && ready {
                let variant = self.opponent_impact_variant.entry(car.id.0).or_insert(0);
                impacts.push(SpatialImpact {
                    sample: crash_sample(damage, *variant),
                    position: audio_position(car),
                });
                *variant = variant.wrapping_add(1);
                self.last_opponent_impact.insert(car.id.0, frame);
            }
        }
        impacts
    }
}

fn java_updates(updates: u32, hz: u32) -> u32 {
    (updates * hz * 53).div_ceil(1_100).max(1)
}

fn skid_sample(variant: u8, dusty: bool) -> &'static str {
    match (dusty, variant % 3) {
        (false, 0) => "skid1.wav",
        (false, 1) => "skid2.wav",
        (false, _) => "skid3.wav",
        (true, 0) => "dustskid1.wav",
        (true, 1) => "dustskid2.wav",
        (true, _) => "dustskid3.wav",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SpatialImpact {
    sample: &'static str,
    position: Vec3,
}
fn events(
    mut commands: Commands,
    race: Option<Res<Race>>,
    camera: Res<CameraSettings>,
    sounds: Res<Sounds>,
    mut observer: ResMut<EventObserver>,
    voices: Query<(Entity, Has<ImportantVoice>), With<OneShot>>,
) {
    let Some(race) = race.filter(|race| race.error.is_none()) else {
        return;
    };
    let mut budget =
        8_usize.saturating_sub(voices.iter().filter(|(_, important)| !important).count());
    let mut important_budget =
        2_usize.saturating_sub(voices.iter().filter(|(_, important)| *important).count());
    let start_label = race.start_label();
    if observer.start_label != start_label {
        observer.start_label.clone_from(&start_label);
        if let Some(sample) = countdown_sample(start_label.as_deref())
            && budget > 0
        {
            budget -= 1;
            spawn_local(&mut commands, &sounds, sample, false);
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
        observer.observe_opponents(0, &race.previous.cars, player, race.definition.tick_hz());
    }
    let last_observed = observer.frame;
    let mut emit = |snapshot: &nfm_sim::race::Snapshot, budget: &mut usize| {
        let frame = snapshot.frame;
        let cars = &snapshot.cars;
        if observer.begin_round(snapshot.race.restart.round) {
            for (voice, _) in &voices {
                commands.entity(voice).despawn();
            }
            *budget = 8;
            important_budget = 2;
        }
        let Some(car) = cars.get(player) else {
            return;
        };
        for sample in observer.observe(frame, car, race.definition.tick_hz()) {
            let important = sample == "powerup.wav";
            let available = if important {
                &mut important_budget
            } else {
                &mut *budget
            };
            if *available == 0 {
                continue;
            }
            *available -= 1;
            spawn_local(&mut commands, &sounds, sample, important);
        }
        let local_position = audio_position(
            cars.get(race.viewed_player(camera.spectated_player))
                .unwrap_or(car),
        );
        for impact in observer.observe_opponents(frame, cars, player, race.definition.tick_hz()) {
            if *budget == 0 || local_position.distance(impact.position) > NEARBY_OPPONENT_DISTANCE {
                continue;
            }
            *budget -= 1;
            commands.spawn((
                EffectVoice,
                OneShot,
                AudioPlayer(sounds.handles[impact.sample].clone()),
                sounds.spatial_settings(false),
                Transform::from_translation(impact.position),
            ));
        }
    };
    if matches!(race.mode, Mode::Offline(_)) || race.is_spectator() {
        emit(&race.current, &mut budget);
    } else {
        let Some(session) = race.mode.session() else {
            return;
        };
        let Some(confirmed) = session.confirmed_through() else {
            return;
        };
        // Consume available confirmed boundaries in order; never play speculative
        // or re-simulated one-shots. GGRS retains only bounded snapshot history.
        let end = confirmed.saturating_add(1);
        let start = last_observed
            .map_or(end.saturating_sub(255), |frame| frame.saturating_add(1))
            .max(end.saturating_sub(255));
        for frame in start..=end {
            if let Some(snapshot) = session.confirmed_snapshot(frame) {
                emit(&snapshot, &mut budget);
            }
        }
    }
}

fn spawn_local(commands: &mut Commands, sounds: &Sounds, sample: &str, important: bool) {
    let mut voice = commands.spawn((
        EffectVoice,
        OneShot,
        AudioPlayer(sounds.handles[sample].clone()),
        sounds.settings(false),
    ));
    if important {
        voice.insert(ImportantVoice);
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
type VolumeVoices<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static ContinuousVoice>,
        &'static mut PlaybackSettings,
        Option<&'static mut AudioSink>,
        Option<&'static mut SpatialAudioSink>,
    ),
    With<EffectVoice>,
>;
fn levels(
    values: Option<Res<crate::menu::settings::Values>>,
    mut sounds: ResMut<Sounds>,
    mut voices: VolumeVoices,
) {
    let Some(values) = values else {
        return;
    };
    if sounds.volume.to_bits() == values.effects_volume().to_bits() {
        return;
    }
    sounds.volume = values.effects_volume();
    for (voice, mut settings, regular, spatial) in &mut voices {
        let gain = voice.map_or(1.0, |v| v.gain * if v.spatial { 0.25 } else { 1.0 });
        settings.volume = Volume::Linear(sounds.volume * gain);
        if let Some(mut sink) = regular {
            sink.set_volume(settings.volume);
        }
        if let Some(mut sink) = spatial {
            sink.set_volume(settings.volume);
        }
    }
}
fn mute(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<crate::input::ControllerInput>,
    mut sounds: ResMut<Sounds>,
    menu: Option<Res<crate::menu::Page>>,
    mut settings: Query<&mut PlaybackSettings, With<EffectVoice>>,
    mut regular: Query<&mut AudioSink, With<EffectVoice>>,
    mut spatial: Query<&mut SpatialAudioSink, With<EffectVoice>>,
) {
    let keyboard = keys.just_pressed(KeyCode::KeyN);
    if menu.is_some()
        || !(keyboard || controller.just_pressed_action(crate::input::PromptAction::Effects))
    {
        return;
    }
    sounds.muted = !sounds.muted;
    for mut settings in &mut settings {
        settings.muted = sounds.muted;
    }
    for mut sink in &mut regular {
        if sounds.muted {
            sink.mute();
        } else {
            sink.unmute();
        }
    }
    for mut sink in &mut spatial {
        if sounds.muted {
            sink.mute();
        } else {
            sink.unmute();
        }
    }
}

// Virtual time freezes offline simulation, but audio sinks run independently.
// Pending voices need the same state so creation cannot leak a playing sound.
fn pause(
    time: Option<Res<Time<Virtual>>>,
    mut settings: Query<&mut PlaybackSettings, With<EffectVoice>>,
    regular: Query<&AudioSink, With<EffectVoice>>,
    spatial: Query<&SpatialAudioSink, With<EffectVoice>>,
) {
    let paused = time.is_some_and(|time| time.is_paused());
    for mut settings in &mut settings {
        if settings.paused != paused {
            settings.paused = paused;
        }
    }
    for sink in &regular {
        if sink.is_paused() != paused {
            if paused {
                sink.pause();
            } else {
                sink.play();
            }
        }
    }
    for sink in &spatial {
        if sink.is_paused() != paused {
            if paused {
                sink.pause();
            } else {
                sink.play();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::audio::Decodable;
    use nfm_sim::race::{Simulation, Track};

    #[test]
    fn pending_effects_follow_offline_pause_without_affecting_music() {
        let mut app = App::new();
        app.init_resource::<Time<Virtual>>()
            .add_systems(Update, pause);
        let effect = app
            .world_mut()
            .spawn((EffectVoice, PlaybackSettings::LOOP))
            .id();
        let music = app.world_mut().spawn(PlaybackSettings::LOOP).id();
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.update();
        assert!(app.world().get::<PlaybackSettings>(effect).unwrap().paused);
        assert!(!app.world().get::<PlaybackSettings>(music).unwrap().paused);
        app.world_mut().resource_mut::<Time<Virtual>>().unpause();
        app.update();
        assert!(!app.world().get::<PlaybackSettings>(effect).unwrap().paused);
    }

    fn car() -> CarSnapshot {
        Simulation::new(Track::default()).snapshot().cars.remove(0)
    }
    #[test]
    fn restart_rebaselines_events_without_checkpoint_or_repair_sounds() {
        let mut observer = EventObserver::default();
        let mut car = car();
        observer.begin_round(0);
        observer.observe(0, &car, 60);
        car.progress.next_checkpoint += 1;
        assert_eq!(observer.observe(1, &car, 60), ["checkpoint.wav"]);
        assert!(observer.begin_round(1));
        let reset = self::car();
        assert_eq!(observer.observe(2, &reset, 60), [] as [&str; 0]);
        assert!(!observer.begin_round(1));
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
    fn checkpoint_voice_plays_for_laps_but_not_the_race_finish() {
        let mut observer = EventObserver::default();
        let mut car = car();
        observer.observe(0, &car, 60);
        car.progress.completed_laps += 1;
        assert_eq!(observer.observe(1, &car, 60), ["checkpoint.wav"]);
        car.progress.completed_laps += 1;
        car.progress.finished_at = Some(2);
        assert_eq!(observer.observe(2, &car, 60), [] as [&str; 0]);
        assert_eq!(observer.observe(2, &car, 60), [] as [&str; 0]);
    }

    #[test]
    fn confirmed_events_do_not_repeat_on_replay_or_duplicate_boundaries() {
        let mut observer = EventObserver::default();
        let mut car = car();
        assert_eq!(observer.observe(0, &car, 60), [] as [&str; 0]);
        car.progress.next_checkpoint += 1;
        car.progress.repair.repairs += 1;
        car.physics.power += 10.0;
        car.physics.trcnt = 10;
        car.physics.travzy = 360.0;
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
    fn full_power_stunts_play_the_reward_once_and_engine_fades_are_time_based() {
        let mut observer = EventObserver::default();
        let mut car = car();
        car.physics.power = 98.0;
        observer.observe(0, &car, 120);
        car.physics.trcnt = 10;
        car.physics.travzy = 360.0;
        assert_eq!(observer.observe(1, &car, 120), ["powerup.wav"]);
        assert_eq!(observer.observe(2, &car, 120), [] as [&str; 0]);
        for hz in [30_u16, 60, 120, 240] {
            let mut gain = 0.0;
            for _ in 0..hz {
                gain = approach_gain(gain, 1.0, 1.0 / (f32::from(hz) * 0.08));
            }
            assert_eq!(gain, 1.0);
            for _ in 0..hz {
                gain = approach_gain(gain, 0.0, 1.0 / (f32::from(hz) * 0.08));
            }
            assert_eq!(gain, 0.0);
        }
    }
    #[test]
    fn busy_impact_voices_do_not_suppress_the_full_power_stunt_sound() {
        use bevy::ecs::system::RunSystemOnce;
        let definition = nfm_sim::definition::RaceDefinition::practice(
            nfm_sim::roster::PlayerCount::new(1).unwrap(),
        );
        let simulation = Simulation::from_definition(&definition);
        let mut before = simulation.snapshot();
        before.cars[0].physics.power = 98.0;
        let mut after = before.clone();
        after.frame = 1;
        after.cars[0].physics.trcnt = 10;
        after.cars[0].physics.travzy = 360.0;
        let mut world = World::new();
        world.insert_resource(Race {
            mode: Mode::Offline(Box::new(simulation)),
            previous: before,
            current: after,
            definition: definition.into(),
            error: None,
            start: crate::race::StartSequence::Running,
        });
        world.init_resource::<CameraSettings>();
        world.init_resource::<EventObserver>();
        world.insert_resource(Sounds {
            handles: BTreeMap::from([("powerup.wav".into(), Handle::default())]),
            volume: 0.7,
            muted: false,
        });
        for _ in 0..8 {
            world.spawn((EffectVoice, OneShot));
        }
        world.run_system_once(events).unwrap();
        world.run_system_once(events).unwrap();
        assert_eq!(
            world
                .query_filtered::<Entity, With<ImportantVoice>>()
                .iter(&world)
                .count(),
            1
        );
        assert_eq!(
            world
                .query_filtered::<Entity, With<OneShot>>()
                .iter(&world)
                .count(),
            9
        );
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
            assert_eq!(observer.observe(1 + hz / 10, &car, hz), ["lowcrash2.wav"]);
        }
    }
    #[test]
    fn collision_samples_rotate_after_each_accepted_impact() {
        assert_eq!(crash_sample(20, 0), "lowcrash1.wav");
        assert_eq!(crash_sample(20, 1), "lowcrash2.wav");
        assert_eq!(crash_sample(20, 2), "lowcrash3.wav");
        assert_eq!(crash_sample(200, 0), "crash1.wav");
        assert_eq!(crash_sample(200, 1), "crash2.wav");
        assert_eq!(crash_sample(200, 2), "crash3.wav");
    }
    #[test]
    fn source_skid_pulses_play_uncancelled_one_shots() {
        let mut observer = EventObserver::default();
        let mut car = car();
        observer.observe(0, &car, 120);
        car.physics.skid_events = 1;
        assert_eq!(observer.observe(1, &car, 120), ["skid1.wav"]);
        car.physics.skid_events = 2;
        assert_eq!(observer.observe(2, &car, 120), [] as [&str; 0]);
        // Releasing the steering/slip state does not emit a stop event; the
        // spawned one-shot owns its natural playback lifetime.
        car.physics.skid_events = 3;
        assert_eq!(observer.observe(3, &car, 120), [] as [&str; 0]);
        car.physics.skid_events = 4;
        assert_eq!(observer.observe(4, &car, 120), [] as [&str; 0]);
        car.physics.skid_events = 5;
        car.physics.skid_surface = 2;
        assert_eq!(observer.observe(205, &car, 120), ["dustskid1.wav"]);
    }
    #[test]
    fn opponent_impacts_are_positional_confirmed_events() {
        let mut observer = EventObserver::default();
        let local = car();
        let mut opponent = local.clone();
        opponent.id = nfm_sim::race::PlayerId(1);
        opponent.body.x = 2_000.0;
        let mut cars = vec![local, opponent];

        assert_eq!(observer.observe_opponents(0, &cars, 0, 120), []);
        cars[1].physics.hitmag += 200;
        assert_eq!(
            observer.observe_opponents(1, &cars, 0, 120),
            [SpatialImpact {
                sample: "crash1.wav",
                position: audio_position(&cars[1]),
            }]
        );
        assert_eq!(observer.observe_opponents(1, &cars, 0, 120), []);
        cars[1].physics.hitmag += 20;
        assert_eq!(observer.observe_opponents(2, &cars, 0, 120), []);
    }
    #[test]
    fn clean_tire_impacts_play_without_damage_and_respect_the_source_cooldown() {
        for hz in [21, 120] {
            let mut observer = EventObserver::default();
            let mut car = car();
            observer.observe(0, &car, hz);
            car.physics.tire_impact_events += 4;
            assert_eq!(observer.observe(1, &car, hz), ["tires.wav"]);
            assert_eq!(car.physics.hitmag, 0);
            assert_eq!(observer.observe(1, &car, hz), [] as [&str; 0]);
            car.physics.tire_impact_events += 1;
            assert_eq!(observer.observe(2, &car, hz), [] as [&str; 0]);
            car.physics.tire_impact_events += 1;
            assert_eq!(
                observer.observe(1 + java_updates(3, hz), &car, hz),
                ["tires.wav"]
            );
        }
    }

    #[test]
    fn full_power_uses_the_original_high_rev_engine_loops() {
        let mut car = car();
        car.physics.mtouch = true;
        car.physics.power = 97.0;
        car.physics.speed = 20.0;
        assert_eq!(
            loop_samples(&car, 3, [50.0, 100.0, 200.0])[0],
            Some("31.wav".into())
        );
        car.physics.power = 98.0;
        assert_eq!(
            loop_samples(&car, 3, [50.0, 100.0, 200.0])[0],
            Some("33.wav".into())
        );
        car.physics.speed = 150.0;
        assert_eq!(
            loop_samples(&car, 3, [50.0, 100.0, 200.0])[0],
            Some("34.wav".into())
        );
    }

    #[test]
    fn continuous_layers_follow_state_and_stop_at_destruction() {
        let mut car = car();
        car.physics.speed = 150.0;
        car.physics.wtouch = false;
        assert_eq!(
            loop_samples(&car, 3, [50.0, 100.0, 200.0]),
            [Some("34.wav".into()), Some("air0.wav".into())]
        );
        car.physics.wtouch = true;
        car.physics.skid = 2;
        assert_eq!(loop_samples(&car, 3, [50.0, 100.0, 200.0])[1], None);
        car.physics.dest = true;
        assert_eq!(loop_samples(&car, 3, [50.0, 100.0, 200.0]), [None, None]);
        assert_eq!(engine_bank(&["masheen".into()], 5), 4);
        assert_eq!(engine_bank(&["custom.rad".into()], 0), 0);
    }
}

fn cleanup(mut commands: Commands, voices: Query<Entity, With<EffectVoice>>) {
    for voice in &voices {
        commands.entity(voice).despawn();
    }
    commands.insert_resource(EventObserver::default());
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    #[test]
    fn menu_entry_stops_all_effect_voices_and_clears_event_history() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(crate::race::RacePhase::Racing)
            .init_resource::<EventObserver>()
            .add_systems(OnEnter(crate::race::RacePhase::Menu), cleanup);
        app.update();
        let voice = app.world_mut().spawn(EffectVoice).id();
        app.world_mut().resource_mut::<EventObserver>().frame = Some(80);
        app.world_mut()
            .resource_mut::<NextState<crate::race::RacePhase>>()
            .set(crate::race::RacePhase::Menu);
        app.update();
        assert!(app.world().get_entity(voice).is_err());
        assert_eq!(app.world().resource::<EventObserver>().frame, None);
    }
}

#[cfg(test)]
mod status_tests {
    use super::super::*;
    use bevy::ecs::system::RunSystemOnce;
    #[test]
    fn audio_status_follows_real_mute_controls_volume_and_pause() {
        let mut app = super::super::tests::menu_music_app();
        app.insert_resource(super::Sounds {
            handles: std::collections::BTreeMap::new(),
            volume: 0.8,
            muted: false,
        })
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::input::ControllerInput>()
        .init_resource::<crate::race::RaceUi>();
        app.world_mut().run_system_once(now_playing::spawn).unwrap();
        app.add_systems(
            Update,
            (super::super::mute, super::mute, now_playing::status).chain(),
        );
        let label = |app: &mut App| {
            app.world_mut()
                .query_filtered::<&Text, With<now_playing::Status>>()
                .single(app.world())
                .unwrap()
                .0
                .clone()
        };
        app.update();
        assert_eq!(label(&mut app), "Music: Off | Effects: On");
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyM);
            keys.press(KeyCode::KeyN);
        }
        app.update();
        assert_eq!(label(&mut app), "Music: On | Effects: Off");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().resource_mut::<crate::race::RaceUi>().page = crate::race::PausePage::Menu;
        app.update();
        assert_eq!(label(&mut app), "Music: Paused | Effects: Off");
        app.world_mut().resource_mut::<Soundtrack>().volume = 0.0;
        {
            let mut sounds = app.world_mut().resource_mut::<super::Sounds>();
            sounds.muted = false;
            sounds.volume = 0.0;
        }
        app.update();
        assert_eq!(label(&mut app), "Music: Off | Effects: Off");
    }
}
