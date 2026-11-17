//! Bounded collision-trajectory memory. This does not add an angular response.
//! Java regenerates its probes each update. Interpret that reset as one explicit
//! relaxation step: retain max(0, 1-h) of differential travel at finer resolution.
//! [Source reconstruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427).
use super::{Body, VehicleDynamics, chassis};

pub(crate) type Points = [[f32; 4]; 3];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ContactHistory {
    pub(crate) residual: Points,
    pub(crate) pose: [f32; 6],
    pub(crate) support_offset: i32,
}

fn pose(body: &Body, dynamics: &VehicleDynamics) -> [f32; 6] {
    [body.x, body.y, body.z, body.xz, dynamics.pxy, dynamics.pzy]
}

pub(super) fn rigid(body: &Body, dynamics: &VehicleDynamics, support_offset: i32) -> Points {
    chassis::wheel_points(
        body.geometry,
        support_offset,
        chassis::Orientation {
            heading: body.xz,
            roll: dynamics.pxy,
            pitch: dynamics.pzy,
        },
        [body.x, body.y, body.z],
    )
}

impl ContactHistory {
    #[allow(
        clippy::float_cmp,
        reason = "Exactly zero residual has no future effect; no tolerance discards real motion"
    )]
    pub(super) fn is_empty(&self) -> bool {
        self.residual.into_iter().flatten().all(|v| v == 0.0)
    }
    /// Exact continuity, not a fitted teleport-distance threshold. External
    /// pose corrections or support-layout changes invalidate the old trajectory.
    pub(super) fn continues(
        &self,
        body: &Body,
        dynamics: &VehicleDynamics,
        support_offset: i32,
    ) -> bool {
        self.support_offset == support_offset
            && self.pose.map(f32::to_bits) == pose(body, dynamics).map(f32::to_bits)
    }

    pub(super) fn capture(
        body: &Body,
        dynamics: &VehicleDynamics,
        support_offset: i32,
        projected: Points,
    ) -> Self {
        let rigid = rigid(body, dynamics, support_offset);
        let residual = std::array::from_fn(|a| {
            let delta = std::array::from_fn(|k| projected[a][k] - rigid[a][k]);
            let center = chassis::mean(delta);
            delta.map(|v| v - center)
        });
        Self {
            residual,
            pose: pose(body, dynamics),
            support_offset,
        }
    }

    pub(super) fn apply(&self, points: &mut Points, retained: f32) {
        for (axis, delta) in points.iter_mut().zip(self.residual) {
            for (p, d) in axis.iter_mut().zip(delta) {
                *p += retained * d;
            }
        }
    }
}
