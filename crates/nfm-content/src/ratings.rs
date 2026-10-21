//! Relative selection-screen ratings derived from real handling definitions.
use nfm_sim::{car::BUILTIN_SPECS, legacy_physics::CarSpec};
#[derive(Clone, Copy, Debug)]
pub struct Ratings {
    pub speed: f32,
    pub acceleration: f32,
    pub handling: f32,
    pub stunts: f32,
    pub strength: f32,
    pub endurance: f32,
}
impl Ratings {
    #[must_use]
    pub fn from_spec(spec: CarSpec) -> Self {
        #[allow(clippy::cast_precision_loss)]
        fn measures(spec: CarSpec) -> [f32; 6] {
            [
                spec.swits[2] as f32,
                spec.acelf.iter().sum(),
                spec.grip * spec.turn as f32,
                spec.airs * spec.airc as f32,
                spec.moment,
                spec.maxmag as f32,
            ]
        }
        let values = measures(spec);
        let maximum = BUILTIN_SPECS.iter().fold([0.0_f32; 6], |mut max, &spec| {
            for (slot, value) in max.iter_mut().zip(measures(spec)) {
                *slot = slot.max(value);
            }
            max
        });
        let values = std::array::from_fn::<_, 6, _>(|slot| {
            (100.0 * values[slot] / maximum[slot]).clamp(0.0, 100.0)
        });
        let [speed, acceleration, handling, stunts, strength, endurance] = values;
        Self {
            speed,
            acceleration,
            handling,
            stunts,
            strength,
            endurance,
        }
    }
}
