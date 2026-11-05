//! Optional intentional landing refinement, independent of timestep conversion.
//! Source compression remains primary. Opposed vertical channels can retain
//! rotational movement even when their temporary edge stretches.
use super::chassis::{AlignmentFrame, physical_axes};

/// How transient wheel-pair motion becomes physical chassis rotation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandingRotation {
    /// Original compression response, including its unequal-channel minimum.
    #[default]
    Compression,
    /// Keep compression, adding transverse motion during unfinished contact responses.
    CompressionWithMotion,
}
/// Incoming channels remaining from an actual contact response. Once resolved,
/// gravity cannot reopen the episode without another real reflection.
#[expect(
    clippy::float_cmp,
    reason = "Source trick entry assigns exactly equal channels, explicitly discarding differential motion"
)]
pub(super) fn pending_channels(
    mut pending: u8,
    incoming: [f32; 4],
    outgoing: [f32; 4],
    touched: bool,
) -> u8 {
    if incoming.iter().all(|v| *v == incoming[0]) {
        pending = 0;
    }
    let reflected = touched && (0..4).any(|i| incoming[i] > 0.0 && outgoing[i] < 0.0);
    if pending == 0 && reflected {
        for (i, velocity) in incoming.into_iter().enumerate() {
            if velocity > 0.0 {
                pending |= 1 << i;
            }
        }
    }
    for (i, velocity) in outgoing.into_iter().enumerate() {
        if velocity <= 0.0 {
            pending &= !(1 << i);
        }
    }
    pending
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
// The transverse displacement supplies a rotation component. Keep the
// squared tangent length in the denominator: axial collapse/extension
// belongs to the source compression rule, not a spurious near-180° turn.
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
pub(super) fn include_transverse_motion(
    current: (f32, f32),
    pending: u8,
    velocity: [f32; 4],
    corrected: [[f32; 4]; 3],
    frame: AlignmentFrame,
) -> (f32, f32) {
    if pending == 0 || !velocity.iter().any(|v| *v < 0.0) || !velocity.iter().any(|v| *v > 0.0) {
        return current;
    }
    let axes = physical_axes(frame.orientation);
    let mut result = [current.0, current.1];
    for (axis, [i, j]) in [(0, [0, 2]), (0, [1, 3]), (1, [0, 1]), (1, [2, 3])] {
        if pending & ((1 << i) | (1 << j)) == 0
            || !((velocity[i] > 0.0 && velocity[j] < 0.0)
                || (velocity[i] < 0.0 && velocity[j] > 0.0))
        {
            continue;
        }
        let edge = |points: [[f32; 4]; 3]| points.map(|p| f64::from(p[j]) - f64::from(p[i]));
        let geometric =
            edge_turn(edge(frame.start), edge(corrected), axes[axis]) as f32 * frame.signs[axis];
        if geometric.abs() > result[axis].abs() {
            result[axis] = geometric;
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
    fn frame(heading: f32) -> AlignmentFrame {
        let pose = Orientation {
            heading,
            roll: 0.0,
            pitch: 0.0,
        };
        let points = wheel_points(
            Geometry {
                keyx: [-100, 100, -100, 100],
                keyz: [100, 100, -100, -100],
                grat: 0,
            },
            0,
            pose,
            [0.0; 3],
        );
        AlignmentFrame {
            orientation: pose,
            signs: [1.0; 2],
            free_velocity: [20.0, -20.0, 20.0, -20.0],
            start: points,
            geometric: points,
            java_bug_fixes: true,
        }
    }
    #[test]
    fn transverse_floor_is_derived_from_actual_pair_travel_and_heading_independent() {
        for heading in [0.0, 37.0, 90.0, 170.0] {
            for h in [1.0, 0.5, 0.173, 0.01] {
                let frame = frame(heading);
                let mut target = frame.start;
                for (y, v) in target[1].iter_mut().zip(frame.free_velocity) {
                    *y += v * h;
                }
                let result =
                    include_transverse_motion((0.0, -h), 15, frame.free_velocity, target, frame);
                let expected = -libm::atan(0.2 * f64::from(h)).to_degrees();
                assert!((f64::from(result.1) - expected).abs() < 1e-5);
                assert!(result.0.abs() < 1e-6);
                let stronger =
                    include_transverse_motion((0.0, -30.0), 15, frame.free_velocity, target, frame);
                assert!(
                    (stronger.1 + 30.0).abs() < 1e-6,
                    "source compression remains primary when stronger"
                );
            }
        }
    }
    #[test]
    fn common_translation_axial_stretch_and_axial_reversal_do_not_invent_rotation() {
        let f = frame(0.0);
        for scale in [1.0, 2.0, -1.0] {
            let mut target = f.start;
            for x in &mut target[0] {
                *x *= scale;
            }
            for axis in &mut target {
                for value in axis {
                    *value += 1234.0;
                }
            }
            let result = include_transverse_motion((0.0, -1.0), 15, f.free_velocity, target, f);
            assert!((result.1 + 1.0).abs() < 1e-6);
            assert!(result.0.abs() < 1e-6);
        }
    }
    #[test]
    fn same_direction_channels_retain_the_original_response() {
        let f = frame(0.0);
        let mut target = f.start;
        target[1] = [100.0, -100.0, 100.0, -100.0];
        for velocity in [
            [20.0, 10.0, 20.0, 10.0],
            [-20.0, -10.0, -20.0, -10.0],
            [0.0; 4],
        ] {
            assert_eq!(
                include_transverse_motion((2.0, -1.0), 15, velocity, target, f),
                (2.0, -1.0)
            );
        }
    }
    #[test]
    fn tangent_projection_never_turns_axial_collapse_into_a_half_turn() {
        for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            let along = axis.map(|x| x * 100.0);
            assert!(edge_turn(along, along.map(|x| -x), axis).abs() < 1e-9);
        }
    }
    #[test]
    fn inverted_source_conventions_map_back_to_the_same_physical_turn() {
        let mut f = frame(0.0);
        let mut target = f.start;
        target[1] = [20.0, -20.0, 20.0, -20.0];
        let normal = include_transverse_motion((0.0, -1.0), 15, f.free_velocity, target, f);
        f.signs = [-1.0; 2];
        let inverted = include_transverse_motion((0.0, 1.0), 15, f.free_velocity, target, f);
        assert!((normal.1 + inverted.1).abs() < 1e-6);
    }
}

#[cfg(test)]
mod lifetime_tests {
    use super::pending_channels;
    #[test]
    fn real_reflection_tracks_only_original_incoming_channels() {
        assert_eq!(
            pending_channels(0, [10., 20., 30., 40.], [10., -10., -20., -30.], true),
            1
        );
        assert_eq!(
            pending_channels(1, [12., -8., -18., -28.], [12., -8., -18., -28.], false),
            1
        );
        assert_eq!(
            pending_channels(1, [12., -8., -18., -28.], [-12., -8., -18., -28.], true),
            0
        );
        assert_eq!(
            pending_channels(0, [2., -8., -18., -28.], [2., -8., -18., -28.], false),
            0
        );
    }
    #[test]
    fn averaging_channels_discards_old_relative_motion() {
        assert_eq!(pending_channels(1, [10.; 4], [10.; 4], false), 0);
    }
    #[test]
    fn no_contact_cannot_start_a_response() {
        assert_eq!(
            pending_channels(0, [10., 20., 30., 40.], [-10., 20., 30., 40.], false),
            0
        );
    }
}
