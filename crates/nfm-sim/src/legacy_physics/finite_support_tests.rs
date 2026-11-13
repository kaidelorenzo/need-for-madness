//! Finite-support eligibility, restitution and reconstruction are separate contracts.
use super::*;
use crate::input::Input;

fn falling_car() -> (Body, VehicleDynamics) {
    let body = Body {
        x: 0.0,
        y: -350.0,
        z: 0.0,
        xz: 0.0,
        xy: -30.0,
        zy: 0.0,
        wxz: 0.0,
        geometry: crate::car::CarDefinition::tornado().geometry(),
        polygons: Vec::new().into(),
        max_radius: 220,
    };
    let dynamics = VehicleDynamics {
        pxy: -30.0,
        scy: [40.0; 4],
        mtouch: false,
        wtouch: false,
        ..VehicleDynamics::default()
    };
    (body, dynamics)
}

fn patch() -> Tracker {
    Tracker {
        source_object: None,
        x: 80,
        y: -250,
        z: 0,
        radx: 20,
        rady: 1000,
        radz: 1000,
        xy: 0,
        zy: 0,
        skid: 0,
        damage: 1,
        notwall: false,
    }
}

// Reduce the content-level raised-platform failure to the actual temporary
// probes. Rigid reconstruction is a separate phase, not a second collision.
#[test]
fn finite_raised_patch_only_projects_and_reflects_the_pair_inside_its_bounds() {
    use super::contact_trace;
    let tracker = patch();
    for step in std::iter::once(Step::SOURCE).chain(
        [20, 21, 59, 60, 120, 144, 240].into_iter().flat_map(|hz| {
            [false, true].into_iter().flat_map(move |experimental| {
                [false, true].map(|bug_fixes| {
                    Step::at(hz)
                        .with_experimental_scaling(experimental)
                        .with_java_bug_fixes(bug_fixes)
                })
            })
        }),
    ) {
        let (mut car, mut dynamics) = falling_car();
        let mut integration = Integration::default();
        let mut rng = PhysicsRandom::default();
        let mut found = false;
        for _ in 0..240 {
            let phases = contact_trace::capture(|| {
                advance_motion(
                    &mut dynamics,
                    &mut car,
                    Input::NEUTRAL,
                    TORNADO,
                    std::slice::from_ref(&tracker),
                    &mut rng,
                    &mut MotionStep::new(step, &mut integration),
                );
            });
            if !dynamics.wtouch {
                continue;
            }
            let incoming = phases.iter().find(|s| s.stage == "collision").unwrap();
            let projected = phases.iter().find(|s| s.stage == "projected").unwrap();
            for k in 0..4 {
                let inside = incoming.points[0][k] > 60.0 && incoming.points[0][k] < 100.0;
                assert_eq!(inside, k == 1 || k == 3);
                assert!(incoming.velocity[k] > 0.0);
                if inside {
                    assert_eq!(projected.points[1][k], -250.0);
                    let tilt = (f64::from(incoming.pose[0]).to_radians().sin().abs()
                        + f64::from(incoming.pose[1]).to_radians().sin().abs())
                        / 3.0;
                    let factor = (f64::from(TORNADO.bounce) + tilt.min(0.4)).max(1.1);
                    let expected = f64::from(incoming.velocity[k]) * (1.0 - factor);
                    assert!((f64::from(projected.velocity[k]) - expected).abs() < 0.002);
                    assert!(projected.velocity[k] < 0.0);
                } else {
                    assert_eq!(projected.points[1][k], incoming.points[1][k]);
                    assert_eq!(projected.velocity[k], incoming.velocity[k]);
                }
            }
            assert_eq!(incoming.points[0], projected.points[0]);
            assert_eq!(incoming.points[2], projected.points[2]);
            assert!(
                !dynamics.mtouch,
                "two-wheel patch must not mark full contact"
            );
            println!(
                "RAISED h={} incoming_y={:?} projected_y={:?} rebuilt_y={:?}",
                step.authored_dt,
                incoming.points[1],
                projected.points[1],
                phases
                    .iter()
                    .find(|s| s.stage == "reconstructed")
                    .unwrap()
                    .points[1]
            );
            found = true;
            break;
        }
        assert!(found, "fixture must actually impact the raised patch");
    }
}

#[test]
fn finite_raised_patch_source_reconstruction_matches_java() {
    let tracker = patch();
    let (mut car, mut dynamics) = falling_car();
    let mut rng = PhysicsRandom::default();
    for line in include_str!("../../tests/fixtures/finite_raised_patch.csv")
        .lines()
        .skip(1)
    {
        let fields: Vec<f32> = line.split(',').map(|v| v.parse().unwrap()).collect();
        dynamics.drive(
            Input::NEUTRAL,
            &mut car,
            TORNADO,
            std::slice::from_ref(&tracker),
            &mut rng,
        );
        let points = chassis::wheel_points(
            car.geometry,
            car.geometry.grat,
            chassis::Orientation {
                heading: car.xz,
                roll: dynamics.pxy,
                pitch: dynamics.pzy,
            },
            [car.x, car.y, car.z],
        );
        assert_eq!(fields.len(), 16);
        let actual = [dynamics.pxy, dynamics.pzy, car.x, car.y, car.z]
            .into_iter()
            .chain(dynamics.scy)
            .chain(points[1])
            .chain([
                f32::from(u8::from(dynamics.mtouch)),
                f32::from(u8::from(dynamics.wtouch)),
            ]);
        for (column, (observed, expected)) in actual.zip(&fields[1..]).enumerate() {
            assert!(
                (observed - expected).abs() < 0.002,
                "tick={} column={column}: {observed} vs {expected}",
                fields[0]
            );
        }
    }
}
