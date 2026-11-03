//! Pure sound selection and confirmed-event history. No sinks, entities or I/O.
use bevy::{math::Vec3, prelude::Resource};
use nfm_sim::race::CarSnapshot;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layer {
    Engine,
    Surface,
}
pub(super) const NEARBY_OPPONENT_DISTANCE: f32 = 80.0;

pub(super) fn audio_position(car: &CarSnapshot) -> Vec3 {
    let [x, y, z] = car.world_pose().position;
    Vec3::new(x, y, z) * 0.01
}
// Presentation choice only: original CarDefine.enginsignature, in CAR_NAMES order.
const BANKS: [u8; 16] = [0, 1, 2, 1, 0, 3, 2, 2, 1, 0, 3, 4, 1, 4, 0, 3];
pub(super) fn engine_bank(names: &[String], player: usize) -> u8 {
    let name = names.get(if names.len() == 1 { 0 } else { player });
    name.and_then(|name| nfm_sim::catalog::CAR_NAMES.iter().position(|n| n == name))
        .map_or(0, |index| BANKS[index])
}

pub(super) fn crash_sample(damage: i32, variant: u8) -> &'static str {
    match (damage >= 170, variant % 3) {
        (true, 0) => "crash1.wav",
        (true, 1) => "crash2.wav",
        (true, _) => "crash3.wav",
        (false, 0) => "lowcrash1.wav",
        (false, 1) => "lowcrash2.wav",
        (false, _) => "lowcrash3.wav",
    }
}

pub(super) fn loop_samples(car: &CarSnapshot, bank: u8, switches: [f32; 3]) -> [Option<String>; 2] {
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
pub(super) struct DesiredLoop {
    pub(super) layer: Layer,
    pub(super) player: u8,
    pub(super) sample: String,
    pub(super) spatial: bool,
    pub(super) position: Vec3,
}

pub(super) fn desired_loops(
    snapshot: &nfm_sim::race::Snapshot,
    definitions: &[std::sync::Arc<nfm_sim::car::CarDefinition>],
    local: usize,
    viewed: usize,
    names: &[String],
) -> Option<Vec<DesiredLoop>> {
    let local_car = snapshot.cars.get(local)?;
    let local_position = audio_position(snapshot.cars.get(viewed).unwrap_or(local_car));
    let mut desired = Vec::new();
    for (index, car) in snapshot.cars.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let switches = definitions.get(index)?.spec().swits.map(|v| v as f32);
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
            });
        }
    }
    Some(desired)
}

#[derive(Resource, Default)]
pub(super) struct EventObserver {
    round: Option<u32>,
    pub(super) frame: Option<u32>,
    previous: Option<EventBaseline>,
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
    pub(super) start_label: Option<String>,
}
/// Keep only the deltas used by sound cues, not car geometry, integration or AI plans.
struct EventBaseline {
    id: nfm_sim::race::PlayerId,
    progress: (u8, usize),
    repairs: u32,
    trick_count: i32,
    destroyed: bool,
    tire_impacts: u32,
    damage: i32,
}
impl From<&CarSnapshot> for EventBaseline {
    fn from(car: &CarSnapshot) -> Self {
        Self {
            id: car.id,
            progress: (car.progress.completed_laps, car.progress.next_checkpoint),
            repairs: car.progress.repair.repairs,
            trick_count: car.physics.trcnt,
            destroyed: car.physics.dest,
            tire_impacts: car.physics.tire_impact_events,
            damage: car.physics.hitmag,
        }
    }
}
impl EventObserver {
    pub(super) fn begin_round(&mut self, round: u32) -> bool {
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
    pub(super) fn observe(&mut self, frame: u32, car: &CarSnapshot, hz: u32) -> Vec<&'static str> {
        if self.frame.is_some_and(|last| frame <= last) {
            return Vec::new();
        }
        self.frame = Some(frame);
        let mut samples = Vec::new();
        if let Some(old) = self.previous.as_ref().filter(|old| old.id == car.id) {
            if (car.progress.completed_laps, car.progress.next_checkpoint) != old.progress
                && car.progress.finished_at.is_none()
            {
                samples.push("checkpoint.wav");
            }
            if car.progress.repair.repairs > old.repairs {
                samples.push("carfixed.wav");
            }
            // A landed stunt can earn a reserve at maximum power, so a power
            // delta misses valid rewards. Observe the settled award boundary.
            if car.physics.trcnt == 10
                && old.trick_count != 10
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
            if car.physics.dest && !old.destroyed {
                samples.push("firewasted.wav");
            }
            if car.physics.tire_impact_events != old.tire_impacts && frame >= self.crash_ready_at {
                samples.push("tires.wav");
                self.crash_ready_at = frame.saturating_add(java_updates(3, hz));
            }
            let damage = car.physics.hitmag.saturating_sub(old.damage);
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
        self.previous = Some(car.into());
        samples
    }
    pub(super) fn observe_opponents(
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

pub(super) fn java_updates(updates: u32, hz: u32) -> u32 {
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
pub(super) struct SpatialImpact {
    pub(super) sample: &'static str,
    pub(super) position: Vec3,
}
pub(super) fn countdown_sample(label: Option<&str>) -> Option<&'static str> {
    match label {
        Some("3") => Some("three.wav"),
        Some("2") => Some("two.wav"),
        Some("1") => Some("one.wav"),
        Some("GO!") => Some("go.wav"),
        _ => None,
    }
}
