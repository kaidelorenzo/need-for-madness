//! Isolate Mad.java L1274–1338 without gravity, grip, reconstruction or a
//! replacement contact model. These characterize an operator, not a whole bounce.
use super::{
    AlignmentFrame, Geometry, Orientation, compression_radians, experimental_alignment,
    free_alignment, source_alignment, wheel_angle, wheel_points,
};

// A 200 cm pair, tilted 30 degrees, with its lower probe on a Y-down floor.
// Both probes travel downward at 20 cm/authored update. Project only the lower
// one back to the floor. The resulting edge is (100*sqrt(3), 100 - 20*h, 0).
fn projected_pair(elapsed: f32) -> [[f32; 4]; 3] {
    [
        [0.0, 100.0 * libm::sqrtf(3.0), 0.0, 0.0],
        [20.0 * elapsed, 100.0, 0.0, 0.0],
        [0.0; 4],
    ]
}

fn source_turn(elapsed: f32, lower_rate: f32, upper_rate: f32) -> f32 {
    let [x, y, z] = projected_pair(elapsed);
    wheel_angle(lower_rate, upper_rate, &x, &y, &z, 0, 1, [-100, 100, 0, 0])
}

// Derived directly by expanding |projected_edge|^2 / 200^2, independently of
// the production angle helper. No fitted exponent or endpoint measurement.
fn shortening(elapsed: f64) -> f64 {
    0.1 * elapsed - 0.01 * elapsed * elapsed
}

#[test]
fn compression_is_not_the_change_in_edge_orientation() {
    let elapsed = 1.0;
    let source = source_turn(elapsed, -10.0, 20.0);
    let compression = libm::acos(libm::sqrt(1.0 - shortening(f64::from(elapsed))));
    let edge_change = 30.0 - libm::atan2(80.0, 100.0 * libm::sqrt(3.0)).to_degrees();
    assert_eq!(source, -17.0); // Java narrows toward zero, after choosing sign.
    assert!((compression.to_degrees() - 17.457_603_123_722_095).abs() < 1.0e-10);
    assert!(edge_change > 5.0 && edge_change < 5.3);
    assert!((compression_radians(shortening(1.0)) - compression).abs() < 1.0e-14);
}

#[test]
fn projected_geometry_does_not_determine_source_turn_direction() {
    // Identical points: reflected rate ordering alone selects sign or suppresses
    // the response. Replacing this with a plane fit changes the source model.
    assert_eq!(source_turn(1.0, -10.0, 20.0), -17.0);
    assert_eq!(source_turn(1.0, 20.0, -10.0), 17.0);
    assert_eq!(source_turn(1.0, 20.0, 20.0), 0.0);
}

#[test]
fn making_the_virtual_pair_rigid_removes_its_compression_signal() {
    let [mut x, mut y, z] = projected_pair(1.0);
    let angle = libm::atan2f(y[1] - y[0], x[1] - x[0]);
    // Keep the same edge direction and origin, but restore its rest length.
    x[1] = x[0] + 200.0 * libm::cosf(angle);
    y[1] = y[0] + 200.0 * libm::sinf(angle);
    let rigid_turn = wheel_angle(-10.0, 20.0, &x, &y, &z, 0, 1, [-100, 100, 0, 0]);
    assert_eq!(source_turn(1.0, -10.0, 20.0), -17.0);
    assert_eq!(rigid_turn, -1.0);
}

#[test]
fn compression_has_a_square_root_small_step_limit() {
    let limit = libm::sqrt(0.1);
    for subdivisions in [1_u32, 2, 6, 12, 48, 1_000_000] {
        let elapsed = 1.0 / f64::from(subdivisions);
        let response = libm::acos(libm::sqrt(1.0 - shortening(elapsed)));
        let normalized = response / libm::sqrt(elapsed);
        assert!((normalized - limit).abs() < 0.012);
        if subdivisions == 1_000_000 {
            assert!((normalized - limit).abs() < 1.0e-7);
            // Repeated evaluations from this *same frozen state*, not a
            // simulated trajectory, reveal why interpreting Phi as a rate fails.
            assert!(response / elapsed > 300.0);
        }
        println!(
            "subdivisions={subdivisions} raw_deg={:.6} sqrt_clock_deg={:.6} authored_rate_deg={:.6}",
            response.to_degrees(),
            normalized.to_degrees(),
            libm::acos(libm::sqrt(1.0 - shortening(1.0))).to_degrees(),
        );
    }
}

#[test]
fn source_weak_branch_survives_arbitrarily_small_unequal_motion() {
    // Below the source 0.9998 ratio threshold, decreasing travel cannot reduce
    // the turn below one degree. Equal rates still suppress it completely.
    for elapsed in [0.001, 0.000_001, 0.0] {
        assert_eq!(source_turn(elapsed, -10.0, 20.0), -1.0);
        assert_eq!(source_turn(elapsed, 20.0, 20.0), 0.0);
    }
}

#[test]
fn free_clock_keeps_the_native_response_and_measures_fractional_motion() {
    for half_span in [50, 100, 200] {
        let geometry = Geometry {
            keyx: [-half_span, half_span, -half_span, half_span],
            keyz: [150, 150, -150, -150],
            grat: 0,
        };
        for roll in [-60.0, -30.0, 0.0, 30.0, 60.0] {
            let pose = Orientation {
                heading: 0.0,
                pitch: 0.0,
                roll,
            };
            for relative_rate in [-40.0, -5.0, 0.0, 5.0, 40.0] {
                let velocity = [20.0, 20.0 + relative_rate, 20.0, 20.0 + relative_rate];
                let mut virtual_points = wheel_points(geometry, 0, pose, [0.0; 3]);
                for (point, rate) in virtual_points[1].iter_mut().zip(velocity) {
                    *point += rate;
                }
                let source = source_alignment(geometry, velocity, virtual_points);
                let reference = free_alignment(geometry, velocity, pose, 1.0);
                // Fractional response and the authored weak minimum
                // differ from Java's integer narrowing/minimum by at most 1°.
                assert!((source.1 - reference.1).abs() <= 1.001);
                assert_eq!(source.0, 0.0);
                assert_eq!(reference.0, 0.0);
                for elapsed in [0.125, 0.5, 1.0] {
                    let turn = free_alignment(geometry, velocity, pose, elapsed);
                    let span = f64::from(half_span * 2);
                    let u = f64::from(relative_rate);
                    let dy = span * f64::from(roll).to_radians().sin();
                    let q = -(2.0 * dy * u + u * u * f64::from(elapsed)) / (span * span);
                    let strong = q.clamp(0.0, 1.0).sqrt().asin().to_degrees();
                    let weak = 1.0;
                    let expected = if u == 0.0 {
                        0.0
                    } else {
                        u.signum() * strong.max(weak) * f64::from(elapsed)
                    };
                    assert!((f64::from(turn.1) - expected).abs() < 0.0001);
                }
            }
        }
    }
}

#[test]
fn authored_unit_contact_composition_retains_the_virtual_source_response() {
    let geometry = Geometry {
        keyx: [-100, 100, -100, 100],
        keyz: [150, 150, -150, -150],
        grat: 0,
    };
    for roll in [15.0, 30.0, 60.0] {
        let pose = Orientation {
            heading: 0.0,
            pitch: 0.0,
            roll,
        };
        for descent in [5.0, 20.0] {
            let initial = wheel_points(geometry, 0, pose, [0.0; 3]);
            let floor = initial[1][1];
            let mut free = initial;
            for y in &mut free[1] {
                *y += descent;
            }
            let mut projected = free;
            for y in &mut projected[1] {
                *y = y.min(floor);
            }
            let post_velocity = [descent, -descent * 0.5, descent, -descent * 0.5];
            let source = source_alignment(geometry, post_velocity, projected);
            let modern = experimental_alignment(
                geometry,
                post_velocity,
                free,
                projected,
                1.0,
                AlignmentFrame {
                    orientation: pose,
                    signs: [1.0; 2],
                    free_velocity: [descent; 4],
                    start: initial,
                    geometric: initial,
                    java_bug_fixes: true,
                    wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
                },
            );
            assert!((source.1 - modern.1).abs() < 1.001);
            assert_eq!(source.0, 0.0);
            assert_eq!(modern.0, 0.0);
        }
    }
}

#[test]
fn contact_motion_and_existing_overlap_share_the_squared_shortening_clock() {
    for half_span in [100, 200] {
        let geometry = Geometry {
            keyx: [-half_span, half_span, -half_span, half_span],
            keyz: [150, 150, -150, -150],
            grat: 0,
        };
        for roll in [15.0, 30.0, 60.0] {
            let pose = Orientation {
                heading: 0.0,
                pitch: 0.0,
                roll,
            };
            let resting = wheel_points(geometry, 0, pose, [0.0; 3]);
            let floor = resting[1][1];
            for overlap in [0.0, 8.0] {
                let mut start = resting;
                for y in &mut start[1] {
                    *y += overlap;
                }
                let mut geometric = start;
                for y in &mut geometric[1] {
                    *y = y.min(floor);
                }
                let span = f64::from(half_span * 2);
                let strain = |points: [[f32; 4]; 3]| {
                    1.0 - points
                        .into_iter()
                        .map(|a| (f64::from(a[1]) - f64::from(a[0])).powi(2))
                        .sum::<f64>()
                        / (span * span)
                };
                for descent in [5.0, 20.0] {
                    for elapsed in [1.0, 0.5, 0.125, 0.01] {
                        let mut free = start;
                        for y in &mut free[1] {
                            *y += descent * elapsed;
                        }
                        let mut corrected = free;
                        for y in &mut corrected[1] {
                            *y = y.min(floor);
                        }
                        let (_, actual) = experimental_alignment(
                            geometry,
                            [descent, -descent * 0.5, descent, -descent * 0.5],
                            free,
                            corrected,
                            elapsed,
                            AlignmentFrame {
                                orientation: pose,
                                signs: [1.0; 2],
                                free_velocity: [descent; 4],
                                start,
                                geometric,
                                java_bug_fixes: true,
                                wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
                            },
                        );
                        let h = f64::from(elapsed);
                        let contact_strain =
                            strain(geometric) + (strain(corrected) - strain(geometric)) / h;
                        let response = |q: f64| q.clamp(0.0, 1.0).sqrt().asin();
                        let expected = -h * (response(contact_strain)).to_degrees();
                        assert!(
                            (f64::from(actual) - expected).abs() < 0.005,
                            "span={span} roll={roll} overlap={overlap} descent={descent} h={elapsed}: {actual} versus {expected}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn initial_slope_repair_removes_only_normal_overlap_and_preserves_tangent() {
    for axis in [0, 2] {
        for slope in [-60, -30, 15, 45] {
            let tracker = super::super::Tracker {
                source_object: None,
                x: 100,
                y: -500,
                z: 300,
                radx: 1000,
                rady: 1000,
                radz: 1000,
                xy: if axis == 0 { slope } else { 0 },
                zy: if axis == 2 { slope } else { 0 },
                skid: 0,
                damage: 0,
                notwall: false,
            };
            let angle = f64::from(slope).to_radians();
            let center = f64::from(if axis == 0 { tracker.x } else { tracker.z });
            for depth in [-20.0, 20.0, 220.0] {
                let mut points = [[0.0; 4]; 3];
                points[1][0] =
                    (f64::from(tracker.y) + depth * angle.cos() + 70.0 * angle.sin()) as f32;
                points[axis][0] = (center - depth * angle.sin() + 70.0 * angle.cos()) as f32;
                let before = points;
                super::project_initial_slope(&mut points, 0, &tracker, axis);
                if depth < 0.0 || depth >= 200.0 {
                    assert_eq!(points, before);
                } else {
                    let y = f64::from(points[1][0]) - f64::from(tracker.y);
                    let across = f64::from(points[axis][0]) - center;
                    assert!((y * angle.cos() - across * angle.sin()).abs() < 0.001);
                    assert!((y * angle.sin() + across * angle.cos() - 70.0).abs() < 0.001);
                    let mut outside = before;
                    let transverse = if axis == 0 { 2 } else { 0 };
                    outside[transverse][0] = if axis == 0 {
                        (tracker.z + tracker.radz + 1) as f32
                    } else {
                        (tracker.x + tracker.radx + 1) as f32
                    };
                    let untouched = outside;
                    super::project_initial_slope(&mut outside, 0, &tracker, axis);
                    assert_eq!(
                        outside, untouched,
                        "finite tracker's extension is not initial support"
                    );
                }
            }
        }
    }
}

#[test]
fn contact_turn_is_directed_from_the_current_body_not_the_deformed_free_edge() {
    let geometry = Geometry {
        keyx: [-50, 50, -50, 50],
        keyz: [50, 50, -50, -50],
        grat: 0,
    };
    // Rigid edge (80,60) moves to (80,-60), crossing horizontal. The
    // floor lifts the left point, leaving (80,-30). Its turn from the rigid
    // pose is negative, though its turn from the free edge is positive.
    let start = [
        [-40.0, 40.0, -40.0, 40.0],
        [-30.0, 30.0, -30.0, 30.0],
        [50.0, 50.0, -50.0, -50.0],
    ];
    let free = [start[0], [30.0, -30.0, 30.0, -30.0], start[2]];
    let corrected = [start[0], [0.0, -30.0, 0.0, -30.0], start[2]];
    let channels = [-30.0, -60.0, -30.0, -60.0];
    let (_, roll) = experimental_alignment(
        geometry,
        channels,
        free,
        corrected,
        1.0,
        AlignmentFrame {
            orientation: Orientation {
                heading: 0.0,
                roll: 36.869_896,
                pitch: 0.0,
            },
            signs: [1.0; 2],
            free_velocity: [60.0, -60.0, 60.0, -60.0],
            start,
            geometric: start,
            java_bug_fixes: true,
            wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
        },
    );
    let expected = -(73.0_f64.sqrt() / 10.0).acos().to_degrees();
    assert!(
        (f64::from(roll) - expected).abs() < 0.0001,
        "turn={roll}, expected={expected}"
    );
    let (_, source_roll) = source_alignment(geometry, channels, corrected);
    assert!((roll - source_roll).abs() < 1.0);
}

// A 3-4-5 rigid edge (80,60), with two different support heights and opposing
// lateral constraints. All constraints already overlap at the start. Their
// projected edge is fixed at (30,80), while free relative vertical travel is
// -60*h. At h=1/2 the free and corrected edges have equal length, although their
// authored reference endpoints do not. This isolates clocks, not bounce height.
fn mixed_constraint_pair(elapsed: f32) -> (Geometry, [[f32; 4]; 3], [[f32; 4]; 3], AlignmentFrame) {
    let geometry = Geometry {
        keyx: [-50, 50, -50, 50],
        keyz: [50, 50, -50, -50],
        grat: 0,
    };
    let start = [
        [-40.0, 40.0, -40.0, 40.0],
        [70.0, 130.0, 70.0, 130.0],
        [50.0, 50.0, -50.0, -50.0],
    ];
    let velocity = [30.0, -30.0, 30.0, -30.0];
    let project = |mut points: [[f32; 4]; 3]| {
        for x in &mut points[0] {
            *x = x.clamp(-15.0, 15.0);
        }
        for (k, y) in points[1].iter_mut().enumerate() {
            *y = y.min(if k % 2 == 0 { 20.0 } else { 100.0 });
        }
        points
    };
    let mut free = start;
    for k in 0..4 {
        free[1][k] += velocity[k] * elapsed;
    }
    let corrected = project(free);
    let frame = AlignmentFrame {
        orientation: Orientation {
            heading: 0.0,
            roll: 36.869_896,
            pitch: 0.0,
        },
        signs: [1.0; 2],
        free_velocity: velocity,
        start,
        geometric: project(start),
        java_bug_fixes: true,
        wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
    };
    (geometry, free, corrected, frame)
}

fn mixed_constraint_turn(elapsed: f32) -> (f32, f32) {
    let (geometry, free, corrected, frame) = mixed_constraint_pair(elapsed);
    experimental_alignment(
        geometry,
        [-15.0, -30.0, -15.0, -30.0],
        free,
        corrected,
        elapsed,
        frame,
    )
}

#[test]
fn equal_substep_lengths_do_not_elide_the_contact_response() {
    let (_, free, corrected, _) = mixed_constraint_pair(0.5);
    let squared = |p: [[f32; 4]; 3]| {
        p.map(|a| f64::from(a[1]) - f64::from(a[0]))
            .into_iter()
            .map(|v| v * v)
            .sum::<f64>()
    };
    assert_eq!(
        squared(free).to_bits(),
        squared(corrected).to_bits(),
        "fixture must exercise the equality shortcut"
    );
    let trace = crate::legacy_physics::contact_trace::capture_alignment(|| {
        mixed_constraint_turn(0.5);
    });
    let pair = trace
        .iter()
        .find(|s| s.axis == 1 && s.pair == [0, 1])
        .unwrap();
    // Corrected squared shortening is 1-(30²+80²)/100² = 0.27.
    // The free/contact decomposition must compose to that response even
    // though equal actual lengths could incorrectly elide the contact part.
    // The fixture's ideal 3-4-5 points do not exactly match degree-table sine,
    // so assert their composed response rather than an idealized free angle.
    let expected = 0.5 * 0.27_f64.sqrt().asin().to_degrees();
    assert!(pair.contact.abs() > 0.0);
    assert!(
        ((pair.free + pair.contact).abs() - expected).abs() < 1e-9,
        "equal substep lengths erased the contact contribution: free={} contact={} vs total={expected}",
        pair.free,
        pair.contact
    );
}

#[test]
fn fixed_mixed_projection_has_the_same_total_response_rate() {
    let reference = mixed_constraint_turn(1.0).1;
    assert!(reference < 0.0);
    for elapsed in [0.25, 0.5, 0.75, 1.0] {
        let (pitch, roll) = mixed_constraint_turn(elapsed);
        assert_eq!(pitch, 0.0);
        let rate = roll / elapsed;
        let roundoff = 8.0 * f32::EPSILON * reference.abs();
        assert!(
            (rate - reference).abs() <= roundoff,
            "fixed reference geometry and channel ordering changed angular rate with duration: h={elapsed}, rate={rate}, reference={reference}"
        );
    }
}

#[test]
fn reference_contact_keeps_the_native_mixed_projection_response() {
    let (geometry, _, corrected, _) = mixed_constraint_pair(1.0);
    let source = source_alignment(geometry, [-15.0, -30.0, -15.0, -30.0], corrected);
    let modern = mixed_constraint_turn(1.0);
    assert_eq!(source.0, modern.0);
    // Source integer narrowing accounts for at most one authored degree.
    assert!((source.1 - modern.1).abs() < 1.001);
}

#[test]
fn projection_direction_uses_the_saved_pose_for_wall_entry() {
    let elapsed = 0.25;
    let (geometry, _, _, mut frame) = mixed_constraint_pair(elapsed);
    let velocity = [60.0, -60.0, 60.0, -60.0];
    frame.free_velocity = velocity;
    frame.geometric = frame.start;
    let mut free = frame.start;
    for x in &mut free[0] {
        *x += 170.0 * elapsed;
    }
    for (y, v) in free[1].iter_mut().zip(velocity) {
        *y += v * elapsed;
    }
    let mut corrected = free;
    // A wall at x=70 is entered during this tick: the initial right probe was
    // at x=40 and the free right probe is at x=82.5. There is no initial repair.
    for x in &mut corrected[0] {
        *x = x.min(70.0);
    }
    assert!(source_alignment(geometry, velocity, corrected).1 < 0.0);
    let (_, roll) = experimental_alignment(geometry, velocity, free, corrected, elapsed, frame);
    // The target (67.5,30) is below the saved rigid edge (80,60), but above
    // the deformed free edge (80,30). Direction belongs to the saved pose;
    // neither a free-probe tangent nor a future-reference tangent is its pivot.
    assert!(
        roll < 0.0,
        "wall correction turned the saved rigid pose away from the target: {roll}"
    );
}
