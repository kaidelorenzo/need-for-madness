//! Optional direct wheel-pair rotation, independent of the source compression clock.
//! Temporary probes, individual impulses, pair arbitration and rigid reconstruction
//! retain their existing lifetimes. No additional dynamic state is introduced.
use super::chassis::{AlignmentFrame, physical_axes};

/// How transient wheel-pair motion becomes physical chassis rotation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WheelRotation {
    /// Original compression response and its configured timestep adaptations.
    #[default]
    Compression,
    /// Derive each pair's rotation from transverse travel on every update.
    Motion,
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
// d_edge = (axis × edge) * d_angle. Project displacement onto that tangent;
// axial compression/stretch has no angular component. atan bounds the finite
// increment without treating axial collapse/reversal as a near-half-turn.
fn edge_turn(start: [f64; 3], target: [f64; 3], axis: [f64; 3]) -> f64 {
    let tangent = [
        axis[1] * start[2] - axis[2] * start[1],
        axis[2] * start[0] - axis[0] * start[2],
        axis[0] * start[1] - axis[1] * start[0],
    ];
    let displacement = std::array::from_fn(|a| target[a] - start[a]);
    libm::atan2(dot(displacement, tangent), dot(tangent, tangent)).to_degrees()
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "The bounded f64 angle is narrowed to the source f32 state boundary"
)]
pub(super) fn alignment(corrected: [[f32; 4]; 3], frame: AlignmentFrame) -> (f32, f32) {
    let axes = physical_axes(frame.orientation);
    let mut result = [0_f32; 2];
    // Preserve the source four pairs and strongest-pair arbitration.
    for (axis, [i, j]) in [(0, [0, 2]), (0, [1, 3]), (1, [0, 1]), (1, [2, 3])] {
        let edge = |points: [[f32; 4]; 3]| points.map(|p| f64::from(p[j]) - f64::from(p[i]));
        let turn =
            edge_turn(edge(frame.start), edge(corrected), axes[axis]) as f32 * frame.signs[axis];
        if turn.abs() > result[axis].abs() {
            result[axis] = turn;
        }
    }
    (result[0], result[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_physics::{
        Geometry,
        chassis::{Orientation, wheel_points},
    };
    const GEOMETRY: Geometry = Geometry {
        keyx: [-100, 100, -100, 100],
        keyz: [100, 100, -100, -100],
        grat: 0,
    };
    fn frame(orientation: Orientation) -> AlignmentFrame {
        let points = wheel_points(GEOMETRY, 0, orientation, [0.0; 3]);
        AlignmentFrame {
            orientation,
            signs: [1.0; 2],
            free_velocity: [0.0; 4],
            start: points,
            geometric: points,
            java_bug_fixes: true,
        }
    }
    fn flat(heading: f32) -> AlignmentFrame {
        frame(Orientation {
            heading,
            roll: 0.0,
            pitch: 0.0,
        })
    }
    #[test]
    fn compression_and_stretch_alone_do_not_invent_rotation() {
        for heading in [0.0, 37.0, 90.0] {
            for roll in [0.0, 25.0, 180.0] {
                let f = frame(Orientation {
                    heading,
                    roll,
                    pitch: 43.0,
                });
                for scale in [0.0, 0.5, 1.0, 2.0, -1.0] {
                    let target = f.start.map(|a| a.map(|v| v * scale + 1234.0));
                    let (pitch, roll) = alignment(target, f);
                    assert!(pitch.abs() < 0.0001 && roll.abs() < 0.0001);
                }
            }
        }
    }
    #[test]
    fn stretching_and_compressing_pairs_retain_the_same_transverse_turn() {
        for scale in [0.0, 0.5, 1.0, 2.0, -1.0] {
            let f = flat(0.0);
            let mut target = f.start.map(|a| a.map(|v| v * scale));
            target[1] = [20.0, -20.0, 20.0, -20.0];
            let (pitch, roll) = alignment(target, f);
            assert!(pitch.abs() < 1e-6);
            assert!((f64::from(roll) + 11.309_932_474).abs() < 1e-5);
        }
    }
    #[test]
    fn relative_motion_is_independent_of_common_fall_speed_or_channel_signs() {
        for common in [-100.0, 0.0, 100.0] {
            for heading in [0.0, 37.0, 90.0, 170.0] {
                let f = flat(heading);
                let mut target = f.start;
                for (y, delta) in target[1].iter_mut().zip([20.0, -20.0, 20.0, -20.0]) {
                    *y += common + delta;
                }
                let (pitch, roll) = alignment(target, f);
                assert!(pitch.abs() < 1e-6);
                assert!((f64::from(roll) + 11.309_932_474).abs() < 1e-5);
            }
        }
    }
    #[test]
    fn each_axis_retains_the_stronger_of_its_original_two_pairs() {
        let f = flat(0.0);
        let mut target = f.start;
        target[1] = [0.0, 0.0, 20.0, 40.0];
        let (pitch, roll) = alignment(target, f);
        assert!((f64::from(pitch) - 11.309_932_474).abs() < 1e-5);
        assert!((f64::from(roll) - 5.710_593_137).abs() < 1e-5);
    }
    #[test]
    fn uniform_translation_does_not_rotate_the_body() {
        let f = frame(Orientation {
            heading: 37.0,
            roll: 31.0,
            pitch: 52.0,
        });
        let (pitch, roll) = alignment(f.start.map(|a| a.map(|v| v + 1234.0)), f);
        assert!(pitch.abs() < 0.0001 && roll.abs() < 0.0001);
    }
    #[test]
    fn repeated_known_angular_motion_converges_under_subdivision() {
        // Impose 45 degrees/second of tangential roll motion for one second,
        // rebuilding exactly as runtime does. This checks the accumulated angle,
        // not a particular bounce endpoint or a duplicate of the scalar formula.
        for hz in [21_u16, 120, 240] {
            let mut orientation = Orientation {
                heading: 37.0,
                roll: 0.0,
                pitch: 0.0,
            };
            for _ in 0..hz {
                let f = frame(orientation);
                let axis = physical_axes(orientation)[1];
                let mut target = f.start;
                for i in 0..4 {
                    let r = f.start.map(|a| f64::from(a[i]));
                    let tangent = [
                        axis[1] * r[2] - axis[2] * r[1],
                        axis[2] * r[0] - axis[0] * r[2],
                        axis[0] * r[1] - axis[1] * r[0],
                    ];
                    for a in 0..3 {
                        #[expect(
                            clippy::cast_possible_truncation,
                            reason = "Match runtime fractional point storage"
                        )]
                        {
                            target[a][i] +=
                                (tangent[a] * (std::f64::consts::FRAC_PI_4 / f64::from(hz))) as f32;
                        }
                    }
                }
                let (pitch, roll) = alignment(target, f);
                assert!(pitch.abs() < 0.0001);
                orientation.roll += roll;
            }
            assert!(
                (orientation.roll - 45.0).abs() < 0.03,
                "hz={hz}, roll={}",
                orientation.roll
            );
        }
    }
    #[test]
    fn fixed_vertical_differential_converges_to_its_known_geometric_motion() {
        // Unlike constant angular velocity, fixed world-vertical channel motion
        // loses transverse leverage as the edge approaches vertical:
        // d_roll/dt = (40/200) * cos(roll). After ten authored time units,
        // roll = atan(sinh(2)) = 74.5853736 degrees. This exposes the model's
        // vertical attractor rather than hiding it behind a landing-only gate.
        let expected = 74.585_373_6_f64;
        let mut previous_error = f64::INFINITY;
        for subdivisions in [21_u16, 120, 240] {
            let mut orientation = Orientation {
                heading: 0.0,
                roll: 0.0,
                pitch: 0.0,
            };
            for _ in 0..subdivisions {
                let f = frame(orientation);
                let mut target = f.start;
                for (y, velocity) in target[1].iter_mut().zip([-20.0, 20.0, -20.0, 20.0]) {
                    *y += velocity * 10.0 / f32::from(subdivisions);
                }
                let (pitch, roll) = alignment(target, f);
                assert!(pitch.abs() < 1e-6);
                orientation.roll += roll;
            }
            let error = (f64::from(orientation.roll) - expected).abs();
            assert!(
                error < previous_error,
                "subdivisions={subdivisions}: {error}"
            );
            previous_error = error;
        }
        assert!(previous_error < 0.2);
    }
    #[test]
    fn inverted_source_conventions_only_change_the_returned_coordinate_sign() {
        let mut f = flat(0.0);
        let mut target = f.start;
        target[1] = [20.0, -20.0, 20.0, -20.0];
        let normal = alignment(target, f);
        f.signs = [-1.0; 2];
        let inverted = alignment(target, f);
        assert!((normal.1 + inverted.1).abs() < 1e-6);
    }
    #[test]
    fn degenerate_edges_cannot_create_a_half_turn() {
        for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            let along = axis.map(|x| x * 100.0);
            assert!(edge_turn(along, along.map(|x| -x), axis).abs() < 1e-9);
            assert!(edge_turn([0.0; 3], along, axis).abs() < 1e-9);
        }
    }
}
