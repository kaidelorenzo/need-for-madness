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
fn free_rate_is_the_authored_virtual_motion_response_before_narrowing() {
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
                // Fractional response and continuous weak fallback deliberately
                // differ from Java's integer narrowing/minimum by at most 1°.
                assert!((source.1 - reference.1).abs() <= 1.001);
                assert_eq!(source.0, 0.0);
                assert_eq!(reference.0, 0.0);
                for elapsed in [0.125, 0.5, 1.0] {
                    let turn = free_alignment(geometry, velocity, pose, elapsed);
                    assert!((turn.1 - reference.1 * elapsed).abs() < 1.0e-5);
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
                    support_normal: None,
                },
            );
            assert!((source.1 - modern.1).abs() < 1.001);
            assert_eq!(source.0, 0.0);
            assert_eq!(modern.0, 0.0);
        }
    }
}
