//! Separate source angular response from geometric wheel-motion preservation.
use super::*;
use crate::legacy_physics::chassis::{self, Orientation};
use std::fmt::Write;

#[test]
fn authored_free_response_matches_native_pair_turns_before_integer_narrowing() {
    for row in include_str!("../../tests/fixtures/free_rotation.csv")
        .lines()
        .skip(1)
    {
        let fields: Vec<_> = row.split(',').collect();
        let axis = fields[0].parse::<usize>().unwrap();
        let angle = fields[1].parse::<f32>().unwrap();
        let difference = fields[2].parse::<f32>().unwrap();
        let native = fields[3].parse::<f32>().unwrap();
        let (body, physics) = state(axis, angle, difference);
        let result = chassis::free_alignment(
            body.geometry,
            physics.scy,
            orientation(&body, &physics),
            1.0,
        );
        let actual = if axis == 0 { result.0 } else { result.1 };
        assert!(
            (actual - native).abs() < 1.001,
            "{row}: unrounded authored response {actual}"
        );
        if difference == 0.0 {
            assert_eq!(actual, 0.0);
        } else {
            assert_eq!(actual.signum(), native.signum());
        }
    }
}

fn orientation(body: &Body, physics: &VehicleDynamics) -> Orientation {
    Orientation {
        heading: body.xz,
        roll: physics.pxy,
        pitch: physics.pzy,
    }
}

#[test]
fn native_rigid_rebuilding_discards_pair_travel_even_without_four_corner_warp() {
    // Existing independent native row: pitch 3°, rear/front rate difference
    // -185, original turn -1°. The free pair passes through its shortest span
    // and stretches. Java deliberately uses its weak turn rather than fitting
    // the new edge's geometric inclination.
    let (mut body, mut physics) = state(0, 3.0, -185.0);
    let trace = contact_trace::capture(|| {
        advance_motion(
            &mut physics,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            &[],
            &mut PhysicsRandom::default(),
            &mut MotionStep::new(Step::SOURCE, &mut Integration::default()),
        );
    });
    let phase = |name| trace.iter().find(|s| s.stage == name).unwrap();
    let free = phase("free");
    let rebuilt = phase("reconstructed");
    let span = |points: [[f32; 4]; 3]| points[1][2] - points[1][0];
    let warp = |v: [f32; 4]| v[0] + v[3] - v[1] - v[2];
    assert!(!physics.wtouch);
    assert_eq!(physics.pzy, 2.0);
    assert!(warp(free.points[1]).abs() < 0.001);
    assert!(warp(rebuilt.points[1]).abs() < 0.001);
    assert!(span(free.points) < -170.0);
    assert!(span(rebuilt.points) > 0.0);
    assert!((span(rebuilt.points) - span(free.points)).abs() > 180.0);
    assert_eq!(free.velocity, rebuilt.velocity);
}

#[test]
#[ignore = "frozen pair transfer: response curves and discarded edge travel, no parity target"]
fn report_frozen_pair_transfer() {
    let mut csv = String::from(
        "axis,angle,velocity_difference,h,source_turn,authored_rate,current_rate,current_turn,rate_only_candidate_turn,free_span_ratio,start_dy,free_dy,rebuilt_dy\n",
    );
    for axis in [0, 1] {
        for angle in [3.0, 10.0, 30.0, 53.0, 60.0] {
            for difference in [-185.0, -20.0, 40.0] {
                let (body, physics) = state(axis, angle, difference);
                let pose = orientation(&body, &physics);
                let start =
                    chassis::wheel_points(body.geometry, body.geometry.grat, pose, [0.0; 3]);
                let j = if axis == 0 { 2 } else { 1 };
                let key = if axis == 0 {
                    body.geometry.keyz
                } else {
                    body.geometry.keyx
                };
                let rest = f64::from(key[0].abs() + key[j].abs());
                let authored = chassis::free_alignment(body.geometry, physics.scy, pose, 1.0);
                let authored = if axis == 0 { authored.0 } else { authored.1 };
                let mut authored_points = start;
                for (p, v) in authored_points[1].iter_mut().zip(physics.scy) {
                    *p += v;
                }
                let native = chassis::source_alignment(body.geometry, physics.scy, authored_points);
                let native = if axis == 0 { native.0 } else { native.1 };
                for h in [1.0, 0.5, 1.0 / 6.0, 1.0 / 12.0] {
                    let mut free = start;
                    for (p, v) in free[1].iter_mut().zip(physics.scy) {
                        *p += v * h;
                    }
                    let current = chassis::free_alignment(body.geometry, physics.scy, pose, h);
                    let turn = if axis == 0 { current.0 } else { current.1 };
                    let mut after = pose;
                    if axis == 0 {
                        after.pitch += turn;
                    } else {
                        after.roll += turn;
                    }
                    let rebuilt =
                        chassis::wheel_points(body.geometry, body.geometry.grat, after, [0.0; 3]);
                    let ratio = free
                        .into_iter()
                        .map(|a| f64::from(a[j] - a[0]).powi(2))
                        .sum::<f64>()
                        .sqrt()
                        / rest;
                    writeln!(csv,"{axis},{angle},{difference},{h},{native},{authored},{},{turn},{},{ratio},{},{},{}",
                        turn / h, authored * h, start[1][j] - start[1][0], free[1][j] - free[1][0], rebuilt[1][j] - rebuilt[1][0]).unwrap();
                }
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-frozen-pair-transfer.csv"),
        csv,
    )
    .unwrap();
}

#[test]
fn restoring_a_fixed_shape_preserves_the_mean_rather_than_an_individual_probe() {
    let geometry = crate::car::CarDefinition::tornado().geometry();
    let pose = Orientation {
        heading: 0.0,
        roll: 0.0,
        pitch: 0.0,
    };
    let mut points = chassis::wheel_points(geometry, geometry.grat, pose, [0.0; 3]);
    // Y is down: one temporary point at the floor, the other three 100 cm above.
    points[1] = [250.0, 150.0, 150.0, 150.0];
    for origin in [
        chassis::reconstruct_origin(geometry, geometry.grat, pose, points),
        chassis::reconstruct(
            geometry,
            geometry.grat,
            pose,
            false,
            &points[0],
            &points[1],
            &points[2],
        ),
    ] {
        let rebuilt = chassis::wheel_points(geometry, geometry.grat, pose, origin);
        assert_eq!(rebuilt[1], [175.0; 4]);
        // Keeping the first point on the floor with this SAME chosen orientation
        // requires shifting every point, changing the mean and whole body pose.
        let anchored = rebuilt[1].map(|p| p + (250.0 - rebuilt[1][0]));
        assert_eq!(anchored, [250.0; 4]);
        assert_eq!(chassis::mean(anchored) - chassis::mean(points[1]), 75.0);
    }
}

#[test]
fn saved_landing_pair_predictions_cross_compression_before_the_authored_endpoint() {
    let geometry = crate::car::CarDefinition::tornado().geometry();
    let pose = Orientation {
        heading: 0.0,
        roll: 10.0,
        pitch: 7.0,
    };
    let start = chassis::wheel_points(geometry, geometry.grat, pose, [0.0; 3]);
    let velocities: [f32; 4] = [109.0, -56.595_78, -90.200_01, -90.200_01];
    for j in [1, 2] {
        let edge = start.map(|p| f64::from(p[j]) - f64::from(p[0]));
        let u = f64::from(velocities[j]) - f64::from(velocities[0]);
        let shortest = -edge[1] / u;
        let returns = 2.0 * shortest;
        let length_sq = |h: f64| edge[0].powi(2) + (edge[1] + u * h).powi(2) + edge[2].powi(2);
        let initial = length_sq(0.0);
        assert!((length_sq(returns) - initial).abs() < 1e-8);
        assert!(length_sq(shortest) < initial);
        // Both source pairs compress and pass their minimum during the first
        // 120 Hz free prediction, but stretch again before one authored update.
        let fine = f64::from(crate::race::LEGACY_UPDATES_PER_SECOND) / 120.0;
        assert!(shortest < fine && fine < returns && returns < 1.0);
        assert!(length_sq(fine) < initial);
        assert!(length_sq(1.0) > initial);
        // Independent identity: the compression signal is geometric chord
        // shortening, not the change in the pair's inclination or momentum.
        for h in [shortest * 0.5, shortest, fine, returns, 1.0] {
            let expanded = initial + 2.0 * edge[1] * u * h + u * u * h * h;
            assert!((length_sq(h) - expanded).abs() < 1e-8);
        }
    }
}
