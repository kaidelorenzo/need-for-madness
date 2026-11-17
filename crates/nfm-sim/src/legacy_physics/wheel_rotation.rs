//! Configurable extension of the source angular response into negative compression.
//! Temporary probes, individual impulses, pair arbitration and rigid reconstruction
//! retain their existing lifetimes. No additional dynamic state is introduced.
#[cfg(test)]
use super::chassis::{AlignmentFrame, physical_axes};

/// How transient wheel-pair motion becomes physical chassis rotation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WheelRotation {
    /// Original compression response and its configured timestep adaptations.
    Compression,
    /// Retain compression; extend the strain response within transverse travel limits.
    #[default]
    CompressionWithStretch,
}
/// Reciprocal-length continuation of the source response, before contact limits.
/// q = 1 - length²/rest²: compression uses acos(length/rest), and
/// stretch uses acos(rest/length). Both approach sqrt(|q|) at zero.
pub(super) fn strain_radians(shortening: f64) -> f64 {
    if shortening < 0.0 {
        libm::atan(libm::sqrt(-shortening))
    } else {
        super::chassis::compression_radians(shortening)
    }
}

/// Apply one strain-response clock, then restrict extra rotation to travel that
/// survived the geometric/contact limit. The original weak turn is unchanged.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Return the bounded angular increment to source f32 storage"
)]
pub(super) fn stretch_response(source: f32, shortening: f64, elapsed: f32, allowed: f32) -> f32 {
    #[cfg(test)]
    if super::contact_trace::simple_stretch::enabled() {
        return super::contact_trace::simple_stretch::scale(
            source,
            super::contact_trace::simple_stretch::response(source, shortening, elapsed),
        );
    }
    if shortening >= 0.0 {
        return source;
    }
    let response = (f64::from(elapsed) * strain_radians(shortening)).to_degrees() as f32;
    let magnitude = response.min(allowed.abs());
    let applied = if magnitude > source.abs() {
        magnitude * allowed.signum()
    } else {
        source
    };
    #[cfg(test)]
    let applied = super::contact_trace::simple_stretch::scale(source, applied);
    applied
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
// Only the part of the predictor beyond its original rigid length belongs
// to negative compression. If it first contracts and then expands, solve
// |start + f*delta|² = |start|² for the nonzero root. This is a geometric
// fraction, not an impact time, persistent contact state or extra clock.
fn stretch_turn(start: [f64; 3], target: [f64; 3], axis: [f64; 3]) -> f64 {
    let delta = std::array::from_fn(|a| target[a] - start[a]);
    let axial = 2.0 * dot(start, delta);
    let travel_squared = dot(delta, delta);
    if axial + travel_squared <= 0.0 {
        return 0.0;
    }
    let fraction = if axial < 0.0 {
        1.0 + axial / travel_squared
    } else {
        1.0
    };
    // Rotation is still applied to the saved rigid body. Do not use the
    // deformed crossing edge as a new lever arm: axial deformation could then
    // shorten that lever and amplify an unrelated transverse displacement.
    let stretched_target = std::array::from_fn(|a| start[a] + fraction * delta[a]);
    edge_turn(start, stretched_target, axis)
}

/// Bound an added turn by free transverse travel and its surviving projection.
/// This is a kinematic limit, not the strain-to-angle constitutive response.
/// Keep positive/zero compression and the original weak unequal-channel minimum.
/// `target` is the freely predicted edge, before positional contact projection:
/// clipping a probe is not extra relative channel motion. `projected` may only
/// restrict the free response, never create or increase it. The existing source
/// compression/contact response remains responsible for that projection.
#[expect(
    clippy::cast_possible_truncation,
    reason = "The bounded f64 turn returns to source f32 storage"
)]
pub(super) fn transverse_limit(
    source: f32,
    shortening: f64,
    start: [f64; 3],
    target: [f64; 3],
    projected: [f64; 3],
    axis: [f64; 3],
    sign: f32,
) -> f32 {
    if shortening >= 0.0 {
        return source;
    }
    let free_turn = stretch_turn(start, target, axis);
    // Projection can remove predicted relative travel. Retain only the part
    // of the free turn that points toward the actual constrained edge.
    // Contact cannot create a stretch turn or amplify one; the source
    // compression response still owns positional contact correction.
    let projected_turn = edge_turn(start, projected, axis);
    let retained = free_turn.clamp(projected_turn.min(0.0), projected_turn.max(0.0));
    let motion = retained as f32 * sign;
    if motion.abs() > source.abs() {
        motion
    } else {
        source
    }
}

#[cfg(test)]
#[path = "wheel_rotation_strain_tests.rs"]
mod strain_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_physics::{
        Geometry,
        chassis::{Orientation, wheel_points},
    };
    fn transverse_alignment(corrected: [[f32; 4]; 3], frame: AlignmentFrame) -> (f32, f32) {
        let axes = physical_axes(frame.orientation);
        let mut result = [0_f32; 2];
        for (axis, [i, j]) in [(0, [0, 2]), (0, [1, 3]), (1, [0, 1]), (1, [2, 3])] {
            let edge = |p: [[f32; 4]; 3]| p.map(|p| f64::from(p[j]) - f64::from(p[i]));
            #[expect(
                clippy::cast_possible_truncation,
                reason = "Match runtime angle storage"
            )]
            let turn = edge_turn(edge(frame.start), edge(corrected), axes[axis]) as f32
                * frame.signs[axis];
            if turn.abs() > result[axis].abs() {
                result[axis] = turn;
            }
        }
        (result[0], result[1])
    }
    pub(super) const GEOMETRY: Geometry = Geometry {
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
            wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
        }
    }
    pub(super) fn flat(heading: f32) -> AlignmentFrame {
        frame(Orientation {
            heading,
            roll: 0.0,
            pitch: 0.0,
        })
    }
    #[test]
    fn mixed_rebound_minimum_turn_can_reverse_an_uncontacted_corners_descent() {
        // Isolate the free update after three channels have rebounded. The
        // uncontacted corner is descending; the mean of the four is rising.
        // No floor, contact projection, visual follower or input is involved.
        for elapsed in [1.0, 0.173] {
            let velocity = [109.0, -90.0, -90.0, -90.0];
            let mut f = flat(0.0);
            f.free_velocity = velocity;
            let mut free = f.start;
            for (y, v) in free[1].iter_mut().zip(velocity) {
                *y += v * elapsed;
            }
            let rebuilt = |rotation| {
                let frame = AlignmentFrame {
                    wheel_rotation: rotation,
                    ..f
                };
                let (pitch, roll) = super::super::chassis::experimental_alignment(
                    GEOMETRY, velocity, free, free, elapsed, frame,
                );
                let orientation = Orientation {
                    roll,
                    pitch,
                    ..frame.orientation
                };
                let origin =
                    super::super::chassis::reconstruct_origin(GEOMETRY, 0, orientation, free);
                wheel_points(GEOMETRY, 0, orientation, origin)
            };
            let source = rebuilt(WheelRotation::Compression);
            let stretch = rebuilt(WheelRotation::CompressionWithStretch);
            assert!(free[1][0] > f.start[1][0], "the channel predicts descent");
            assert!(
                source[1][0] < f.start[1][0],
                "the rebuilt corner instead rises"
            );
            assert!(
                stretch[1][0] > f.start[1][0],
                "the optional response retains descent"
            );
            for points in [source, stretch] {
                let mean = |y: [f32; 4]| y.into_iter().sum::<f32>() / 4.0;
                assert!((mean(points[1]) - mean(free[1])).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn reconciling_channels_to_rigid_travel_can_reverse_a_pending_channel_without_contact() {
        // Characterize a proposed alternative, not a desired runtime rule.
        // There is no floor/contact here. The pending channel must stay down
        // under the existing source model, even if its rigid corner moves up.
        for elapsed in [1.0, 0.173] {
            let velocity = [109.0, -90.0, -90.0, -90.0];
            let mut f = flat(0.0);
            f.free_velocity = velocity;
            let mut free = f.start;
            for (y, v) in free[1].iter_mut().zip(velocity) {
                *y += v * elapsed;
            }
            let (pitch, roll) = super::super::chassis::experimental_alignment(
                GEOMETRY, velocity, free, free, elapsed, f,
            );
            let pose = Orientation {
                roll,
                pitch,
                ..f.orientation
            };
            let origin = super::super::chassis::reconstruct_origin(GEOMETRY, 0, pose, free);
            let rigid = wheel_points(GEOMETRY, 0, pose, origin);
            let inferred =
                std::array::from_fn::<_, 4, _>(|k| (rigid[1][k] - f.start[1][k]) / elapsed);
            assert!(
                velocity[0] > 0.0 && inferred[0] < 0.0,
                "a velocity fit would synthesize a sign reversal without collision"
            );
            let mean = |a: [f32; 4]| a.into_iter().sum::<f32>() / 4.0;
            assert!(
                (mean(inferred) - mean(velocity)).abs() < 0.0001,
                "centroid preservation does not preserve individual rebound channels"
            );
        }
    }

    #[test]
    #[ignore = "known failure: optional stretch interprets diagonal probe warp as rigid pitch/roll"]
    fn diagonal_probe_warp_does_not_add_rigid_body_rotation() {
        for h in [1.0, 0.173] {
            let velocity = [80.0, -80.0, -80.0, 80.0];
            let mut f = flat(0.0);
            f.free_velocity = velocity;
            let mut free = f.start;
            for (y, v) in free[1].iter_mut().zip(velocity) {
                *y += v * h;
            }
            let source =
                super::super::chassis::experimental_alignment(GEOMETRY, velocity, free, free, h, f);
            f.wheel_rotation = WheelRotation::CompressionWithStretch;
            let changed =
                super::super::chassis::experimental_alignment(GEOMETRY, velocity, free, free, h, f);
            assert!(
                (source.0 - changed.0).abs() < 1e-6 && (source.1 - changed.1).abs() < 1e-6,
                "pure diagonal warp has no additional rigid rotation: h={h} source={source:?} stretch={changed:?}"
            );
        }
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
                    let (pitch, roll) = transverse_alignment(target, f);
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
            let (pitch, roll) = transverse_alignment(target, f);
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
                let (pitch, roll) = transverse_alignment(target, f);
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
        let (pitch, roll) = transverse_alignment(target, f);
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
        let (pitch, roll) = transverse_alignment(f.start.map(|a| a.map(|v| v + 1234.0)), f);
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
                let (pitch, roll) = transverse_alignment(target, f);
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
    fn transverse_kernel_has_the_documented_vertical_degeneracy() {
        // Unlike constant angular velocity, fixed world-vertical channel motion
        // loses transverse leverage as the edge approaches vertical:
        // d_roll/dt = (40/200) * cos(roll). After ten authored time units,
        // roll = atan(sinh(2)) = 74.5853736 degrees. This exposes the model's
        // degeneracy of the transverse kernel. The full response now retains
        // source compression to escape exact vertical contact.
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
                let (pitch, roll) = transverse_alignment(target, f);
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
        let normal = transverse_alignment(target, f);
        f.signs = [-1.0; 2];
        let inverted = transverse_alignment(target, f);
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
    #[test]
    fn positive_compression_is_bit_identical_and_extension_requires_negative_strain() {
        use crate::legacy_physics::{chassis, contact_trace};
        let mut preserved = 0;
        let mut extended = 0;
        for roll in [-90.0, -45.0, -10.0, 0.0, 20.0, 60.0, 90.0] {
            for pitch in [-65.0, 0.0, 25.0] {
                for hz in [20_u16, 21, 60, 120, 240] {
                    let h = crate::race::LEGACY_UPDATES_PER_SECOND / f32::from(hz);
                    for velocity in [
                        [20.0, -20.0, 20.0, -20.0],
                        [-20.0, 20.0, -20.0, 20.0],
                        [95.0, 95.0, 155.0, 155.0],
                        [20.0, 30.0, 40.0, 50.0],
                        [-40.0, -20.0, -80.0, -10.0],
                    ] {
                        for project in [false, true] {
                            let mut f = frame(Orientation {
                                heading: 37.0,
                                roll,
                                pitch,
                            });
                            f.free_velocity = velocity;
                            let mut free = f.start;
                            for (y, v) in free[1].iter_mut().zip(velocity) {
                                *y += v * h;
                            }
                            let mut corrected = free;
                            let mut outgoing = velocity;
                            if project {
                                for k in 0..4 {
                                    f.geometric[1][k] = f.geometric[1][k].min(0.0);
                                    if corrected[1][k] > 0.0 {
                                        corrected[1][k] = 0.0;
                                        outgoing[k] = -velocity[k].abs() * 0.4;
                                    }
                                }
                            }
                            let source = contact_trace::capture_alignment(|| {
                                chassis::experimental_alignment(
                                    GEOMETRY, outgoing, free, corrected, h, f,
                                );
                            });
                            f.wheel_rotation = WheelRotation::CompressionWithStretch;
                            let changed = contact_trace::capture_alignment(|| {
                                chassis::experimental_alignment(
                                    GEOMETRY, outgoing, free, corrected, h, f,
                                );
                            });
                            assert_eq!(source.len(), changed.len());
                            for (a, b) in source.iter().zip(&changed) {
                                if a.combined_shortening >= 0.0 {
                                    assert_eq!(a.applied.to_bits(), b.applied.to_bits());
                                    assert!(b.stretch.abs() <= f64::EPSILON);
                                    preserved += 1;
                                }
                                if b.stretch.abs() > 0.0 {
                                    assert!(b.combined_shortening < 0.0);
                                    extended += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            preserved > 0 && extended > 0,
            "exercise both compression and extension"
        );
    }

    #[test]
    fn projection_only_stretch_does_not_create_additional_angular_motion() {
        use crate::legacy_physics::chassis;
        for elapsed in [1.0, 0.173, 0.087] {
            let mut f = flat(37.0);
            f.free_velocity = [20.0; 4];
            f.geometric[1][0] -= 200.0;
            let mut free = f.start;
            for y in &mut free[1] {
                *y += 20.0 * elapsed;
            }
            let mut projected = free;
            projected[1][0] = f.geometric[1][0];
            let outgoing = [-20.0, 20.0, 20.0, 20.0];
            let baseline =
                chassis::experimental_alignment(GEOMETRY, outgoing, free, projected, elapsed, f);
            let ordinary =
                chassis::corrected_source_alignment(GEOMETRY, outgoing, free, projected, f);
            f.wheel_rotation = WheelRotation::CompressionWithStretch;
            assert_eq!(
                baseline,
                chassis::experimental_alignment(GEOMETRY, outgoing, free, projected, elapsed, f),
                "positional projection did not add relative free-wheel motion"
            );
            assert_eq!(
                ordinary,
                chassis::corrected_source_alignment(GEOMETRY, outgoing, free, projected, f)
            );
        }
    }

    #[test]
    fn weak_response_and_zero_strain_are_retained_without_useful_transverse_motion() {
        let start = [200.0, 0.0, 0.0];
        let axis = [0.0, 0.0, 1.0];
        for source in [-1.0_f32, -0.173, 0.173, 1.0] {
            for shortening in [-1.0, -0.000_001, -0.0, 0.0, 0.000_001, 0.5] {
                let result = transverse_limit(
                    source,
                    shortening,
                    start,
                    [400.0, 0.0, 0.0],
                    [400.0, 0.0, 0.0],
                    axis,
                    1.0,
                );
                assert_eq!(source.to_bits(), result.to_bits());
            }
            for shortening in [-0.0, 0.0, 0.000_001, 0.5] {
                let result = transverse_limit(
                    source,
                    shortening,
                    start,
                    [200.0, 100.0, 0.0],
                    [200.0, 100.0, 0.0],
                    axis,
                    1.0,
                );
                assert_eq!(source.to_bits(), result.to_bits());
            }
        }
    }

    #[test]
    fn ordinary_and_corrected_source_paths_preserve_a_compressed_pair() {
        use crate::legacy_physics::chassis;
        for fixes in [false, true] {
            for h in [1.0, 0.173, 0.087] {
                let mut f = frame(Orientation {
                    heading: 37.0,
                    roll: 25.0,
                    pitch: 0.0,
                });
                f.java_bug_fixes = fixes;
                let velocity = [20.0, -20.0, 20.0, -20.0];
                let mut target = f.start;
                for (y, v) in target[1].iter_mut().zip(velocity) {
                    *y += v * h;
                }
                let expected =
                    chassis::corrected_source_alignment(GEOMETRY, velocity, target, target, f);
                f.wheel_rotation = WheelRotation::CompressionWithStretch;
                let actual =
                    chassis::corrected_source_alignment(GEOMETRY, velocity, target, target, f);
                assert_eq!(expected.0.to_bits(), actual.0.to_bits());
                assert_eq!(expected.1.to_bits(), actual.1.to_bits());
                if !fixes {
                    assert_eq!(
                        expected,
                        chassis::source_alignment(GEOMETRY, velocity, target)
                    );
                }
            }
        }
    }
    #[test]
    fn contact_can_remove_free_stretch_but_cannot_create_or_amplify_it() {
        let start = [200.0, 0.0, 0.0];
        let axis = [0.0, 0.0, 1.0];
        for direction in [-1.0, 1.0] {
            let free = [200.0, 100.0 * direction, 0.0];
            // No contact, partial removal, complete blocking, reversal, and
            // projection that would invent more rotation than free travel.
            for remaining in [-50.0_f64, 0.0, 50.0, 100.0, 200.0] {
                let projected = [200.0, remaining * direction, 0.0];
                let source = if direction > 0.0 { -1.0_f32 } else { 1.0 };
                let actual = transverse_limit(source, -0.25, start, free, projected, axis, 1.0);
                let geometric =
                    libm::atan(remaining.clamp(0.0, 100.0) / 200.0).to_degrees() * direction;
                let expected = if geometric.abs() > 1.0 {
                    geometric
                } else {
                    -direction
                };
                assert!((f64::from(actual) - expected).abs() < 1e-5);
            }
            // A contact-generated inclination is not a free stretch turn.
            let pure_axial = [400.0, 0.0, 0.0];
            assert_eq!(
                transverse_limit(1.0, -1.0, start, pure_axial, free, axis, 1.0),
                1.0
            );
        }
    }

    #[test]
    fn transverse_limit_uses_actual_travel_without_a_second_time_multiplier() {
        use crate::legacy_physics::chassis;
        for h in [1.0, 0.5, 0.173, 0.01] {
            for heading in [0.0, 37.0, 90.0] {
                let mut f = flat(heading);
                let velocity = [20.0, -20.0, 20.0, -20.0];
                f.free_velocity = velocity;
                f.wheel_rotation = WheelRotation::CompressionWithStretch;
                let mut free = f.start;
                for (y, v) in free[1].iter_mut().zip(velocity) {
                    *y += v * h;
                }
                // The limit is actual angular travel, not an authored angular
                // rate. The runtime strain response has its own shared clock.
                let edge = |p: [[f32; 4]; 3]| p.map(|a| f64::from(a[1]) - f64::from(a[0]));
                let axes = chassis::physical_axes(f.orientation);
                let roll = transverse_limit(
                    -h,
                    -0.04 * f64::from(h),
                    edge(f.start),
                    edge(free),
                    edge(free),
                    axes[1],
                    1.0,
                );
                let expected = -libm::atan(0.2 * f64::from(h)).to_degrees();
                assert!((f64::from(roll) - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn the_source_equal_channel_guard_still_applies_to_stretched_pairs() {
        use crate::legacy_physics::chassis;
        let mut f = flat(0.0);
        f.wheel_rotation = WheelRotation::CompressionWithStretch;
        let target = f.start.map(|a| a.map(|v| 2.0 * v));
        let source = chassis::corrected_source_alignment(GEOMETRY, [0.0; 4], target, target, f);
        let adapted = chassis::experimental_alignment(GEOMETRY, [0.0; 4], target, target, 0.173, f);
        assert_eq!(source, (0.0, 0.0));
        assert_eq!(adapted, (0.0, 0.0));
    }
    #[test]
    fn crossing_from_compression_to_stretch_does_not_reapply_the_compressed_travel() {
        let angle = 20_f64.to_radians();
        let start = [200.0 * libm::cos(angle), 200.0 * libm::sin(angle), 0.0];
        let axis = [0.0, 0.0, 1.0];
        // The reflected edge has regained its original length: there is no
        // negative-compression segment yet, despite a substantial total turn.
        let boundary = [start[0], -start[1], 0.0];
        assert!(edge_turn(start, boundary, axis).abs() > 30.0);
        assert!(stretch_turn(start, boundary, axis).abs() < 1e-9);
        let mut previous = f64::INFINITY;
        for excess in [0.1, 0.01, 0.001, 0.0001] {
            let target = [start[0], -start[1] * (1.0 + excess), 0.0];
            let contribution = stretch_turn(start, target, axis).abs();
            assert!(contribution < previous);
            previous = contribution;
            let response = transverse_limit(-1.0, -excess, start, target, target, axis, 1.0);
            if excess <= 0.01 {
                assert!(
                    (f64::from(response) + 1.0).abs() < 1e-6,
                    "keep the weak minimum near onset"
                );
            }
        }
        assert!(previous < 0.01);
    }

    #[test]
    fn an_already_expanding_predictor_uses_all_of_its_transverse_movement() {
        let start = [200.0, 0.0, 0.0];
        let target = [200.0, 40.0, 0.0];
        let axis = [0.0, 0.0, 1.0];
        assert_eq!(
            stretch_turn(start, target, axis).to_bits(),
            edge_turn(start, target, axis).to_bits()
        );
    }
    #[test]
    fn stretching_uses_the_original_rigid_lever_not_a_deformed_crossing_edge() {
        let start = [200.0, 0.0, 0.0];
        let target = [-100.0, 100.0, 400.0];
        let axis = [0.0, 0.0, 1.0];
        // The rest-length crossing consumes 6/13 of this predictor. Its
        // remaining y travel is 700/13, applied about the original 200 cm lever.
        // The 400 cm axial (z) travel must not create a shorter angular lever.
        let expected = libm::atan(7.0 / 26.0).to_degrees();
        assert!((stretch_turn(start, target, axis) - expected).abs() < 1e-9);
    }
}
