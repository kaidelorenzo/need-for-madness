//! Experimental travel retained through a staggered initial impact wave.
//! This is collision-probe deformation, not extra body velocity or suspension.
use super::{
    Geometry,
    chassis::{self, Orientation, rot},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProbeTravel {
    /// Body-local, centroid-free displacement of the corrected virtual probes.
    /// Transport with commanded body rotation rather than leaving it world-fixed.
    pub local: [[f32; 4]; 3],
    pub pending: u8,
    /// Changing the source wheel/roof support geometry ends this representation.
    pub support_offset: i32,
}

impl ProbeTravel {
    pub(super) fn apply(self, points: &mut [[f32; 4]; 3], pose: Orientation) {
        let [mut x, mut y, mut z] = self.local;
        rot(&mut x, &mut y, 0.0, 0.0, pose.roll);
        rot(&mut y, &mut z, 0.0, 0.0, pose.pitch);
        rot(&mut x, &mut z, 0.0, 0.0, pose.heading);
        for (axis, offset) in points.iter_mut().zip([x, y, z]) {
            for (point, offset) in axis.iter_mut().zip(offset) {
                *point += offset;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish(
        previous: Option<Self>,
        incoming: [f32; 4],
        outgoing: [f32; 4],
        corrected: [[f32; 4]; 3],
        geometry: Geometry,
        support_offset: i32,
        pose: Orientation,
        full_support: bool,
    ) -> Option<Self> {
        fn mask(predicate: impl Fn(usize) -> bool) -> u8 {
            (0..4).fold(0_u8, |m, k| m | if predicate(k) { 1 << k } else { 0 })
        }
        let reflected = mask(|k| incoming[k] > 0.0 && outgoing[k] < 0.0);
        if previous.is_none() && reflected == 0 {
            return None;
        }
        let pending =
            previous.map_or_else(|| mask(|k| incoming[k] > 0.0), |p| p.pending) & !reflected;
        // Event-based prototype release, explicitly still under qualification.
        // A fully settled patch also ends an episode without demanding a bounce.
        if pending == 0 || (full_support && outgoing.into_iter().all(|v| v >= 0.0)) {
            return None;
        }
        let rigid = chassis::wheel_points(geometry, support_offset, pose, [0.0; 3]);
        let residual = std::array::from_fn(|axis| {
            let mean = chassis::mean(corrected[axis]) - chassis::mean(rigid[axis]);
            std::array::from_fn(|k| corrected[axis][k] - rigid[axis][k] - mean)
        });
        let [mut x, mut y, mut z] = residual;
        rot(&mut x, &mut z, 0.0, 0.0, -pose.heading);
        rot(&mut y, &mut z, 0.0, 0.0, -pose.pitch);
        rot(&mut x, &mut y, 0.0, 0.0, -pose.roll);
        Some(Self {
            local: [x, y, z],
            pending,
            support_offset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GEOMETRY: Geometry = Geometry {
        keyx: [-65, 65, -65, 65],
        keyz: [55, 55, -147, -147],
        grat: 44,
    };
    fn pose(heading: f32, roll: f32, pitch: f32) -> Orientation {
        Orientation {
            heading,
            roll,
            pitch,
        }
    }

    #[test]
    fn retained_displacement_follows_rotation_and_preserves_centroid() {
        let local = [
            [3.0, -3.0, 7.0, -7.0],
            [-9.0, 9.0, -5.0, 5.0],
            [11.0, -11.0, -2.0, 2.0],
        ];
        let original = pose(32.0, 40.0, 25.0);
        let mut projected = chassis::wheel_points(GEOMETRY, 44, original, [120.0, -88.0, 900.0]);
        let state = ProbeTravel {
            local,
            pending: 7,
            support_offset: 44,
        };
        state.apply(&mut projected, original);
        let saved = ProbeTravel::finish(
            Some(state),
            [200.0; 4],
            [200.0; 4],
            projected,
            GEOMETRY,
            44,
            original,
            false,
        )
        .unwrap();
        for (a, b) in saved
            .local
            .into_iter()
            .flatten()
            .zip(local.into_iter().flatten())
        {
            assert!((a - b).abs() < 0.0002);
        }
        // Changing heading/trick orientation transports the same local residual,
        // instead of anchoring the collision deformation to a world direction.
        for next in [pose(180.0, -33.0, 70.0), pose(271.0, 140.0, -110.0)] {
            let rigid = chassis::wheel_points(GEOMETRY, 44, next, [-500.0, 10.0, 100.0]);
            let mut actual = rigid;
            saved.apply(&mut actual, next);
            for axis in 0..3 {
                assert!((chassis::mean(actual[axis]) - chassis::mean(rigid[axis])).abs() < 0.0001);
            }
            let energy = actual
                .into_iter()
                .zip(rigid)
                .map(|(a, b)| {
                    a.into_iter()
                        .zip(b)
                        .map(|(a, b)| f64::from(a - b).powi(2))
                        .sum::<f64>()
                })
                .sum::<f64>();
            let original_energy = local
                .into_iter()
                .flatten()
                .map(|v| f64::from(v).powi(2))
                .sum::<f64>();
            assert!((energy - original_energy).abs() < 0.01);
        }
    }

    #[test]
    fn contact_wave_tracks_only_unresolved_incoming_channels() {
        let p = pose(0.0, 40.0, 25.0);
        let points = chassis::wheel_points(GEOMETRY, 44, p, [0.0; 3]);
        let first = ProbeTravel::finish(
            None,
            [220.0; 4],
            [220.0, 220.0, 220.0, -120.0],
            points,
            GEOMETRY,
            44,
            p,
            false,
        )
        .unwrap();
        assert_eq!(first.pending, 0b0111);
        let second = ProbeTravel::finish(
            Some(first),
            [220.0, 220.0, 220.0, -120.0],
            [-120.0, 220.0, -120.0, -119.0],
            points,
            GEOMETRY,
            44,
            p,
            false,
        )
        .unwrap();
        assert_eq!(second.pending, 0b0010);
        assert!(
            ProbeTravel::finish(
                Some(second),
                [-120.0, 220.0, -120.0, -119.0],
                [-119.0, -120.0, -119.0, -118.0],
                points,
                GEOMETRY,
                44,
                p,
                false
            )
            .is_none()
        );
        assert!(
            ProbeTravel::finish(
                None,
                [220.0; 4],
                [-120.0; 4],
                points,
                GEOMETRY,
                44,
                p,
                false
            )
            .is_none()
        );
        assert!(
            ProbeTravel::finish(
                Some(first),
                [1.0; 4],
                [0.0; 4],
                points,
                GEOMETRY,
                44,
                p,
                true
            )
            .is_none()
        );
    }
}
