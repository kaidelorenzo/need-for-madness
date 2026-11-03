//! Recorded physical state only: each scenario supplies AI, clocks, RNG and content.
use nfm_sim::{legacy_physics::VehicleDynamics, race::Snapshot};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VehicleSample {
    source_commit: String,
    pub hz: u32,
    frame: u32,
    pose: [f32; 7],
    physics: VehicleDynamics,
}
impl VehicleSample {
    pub fn provenance(&self) -> String {
        format!("{} frame {}", self.source_commit, self.frame)
    }
    pub fn apply(&self, state: &mut Snapshot, slot: usize) {
        let car = &mut state.cars[slot];
        [
            car.body.x,
            car.body.y,
            car.body.z,
            car.body.xz,
            car.body.xy,
            car.body.zy,
            car.body.wxz,
        ] = self.pose;
        car.physics = self.physics.clone();
    }
}
