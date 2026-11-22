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
        let mut residual: Points = std::array::from_fn(|a| {
            let delta = std::array::from_fn(|k| projected[a][k] - rigid[a][k]);
            let center = chassis::mean(delta);
            delta.map(|v| v - center)
        });
        // Projected probes are advanced horizontally by the shared velocity;
        // the rebuilt body has separately applied yaw from wheel motion. Their
        // heading difference is therefore not necessarily wheel deformation.
        // Align their centered footprints by the least-squares planar rotation
        // before retaining the residual. This preserves non-rigid footprint
        // changes and all vertical displacement without adding a force.
        let [rigid_x, rigid_z] = [chassis::mean(rigid[0]), chassis::mean(rigid[2])];
        let [projected_x, projected_z] = [chassis::mean(projected[0]), chassis::mean(projected[2])];
        let rx = rigid[0].map(|v| v - rigid_x);
        let rz = rigid[2].map(|v| v - rigid_z);
        let px = projected[0].map(|v| v - projected_x);
        let pz = projected[2].map(|v| v - projected_z);
        let mut dot = 0.0_f64;
        let mut cross = 0.0_f64;
        for k in 0..4 {
            dot += f64::from(rx[k]) * f64::from(px[k]) + f64::from(rz[k]) * f64::from(pz[k]);
            cross += f64::from(rx[k]) * f64::from(pz[k]) - f64::from(rz[k]) * f64::from(px[k]);
        }
        let norm = libm::sqrt(dot * dot + cross * cross);
        if norm > 0.0 {
            #[allow(clippy::cast_possible_truncation, reason = "probe coordinates are f32")]
            let c = (dot / norm) as f32;
            #[allow(clippy::cast_possible_truncation, reason = "probe coordinates are f32")]
            let s = (cross / norm) as f32;
            for k in 0..4 {
                residual[0][k] = px[k] * c + pz[k] * s - rx[k];
                residual[2][k] = -px[k] * s + pz[k] * c - rz[k];
            }
        }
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
