//! Isolate geometric capture from restitution, gravity and later landing behavior.
#![allow(
    clippy::cast_precision_loss,
    clippy::float_cmp,
    reason = "Bounded source geometry and exact unchanged-channel fixture contracts"
)]
use super::{contact_trace, *};
use crate::input::Input;

struct Rig {
    body: Body,
    physics: VehicleDynamics,
    trackers: Vec<Tracker>,
    random: PhysicsRandom,
    integration: Integration,
}
impl Rig {
    fn new(surface: f32, gap: f32, velocity: f32) -> Self {
        let car = crate::car::CarDefinition::tornado();
        let body = Body {
            x: 0.0,
            y: surface - car.geometry().grat as f32 - gap,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            geometry: car.geometry(),
            polygons: Vec::new().into(),
            max_radius: 220,
        };
        let mut physics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
        physics.scy.fill(velocity);
        Self {
            body,
            physics,
            trackers: if surface == 250.0 {
                vec![]
            } else {
                vec![Tracker {
                    source_object: None,
                    x: 0,
                    y: -250,
                    z: 0,
                    radx: 10_000,
                    rady: 1000,
                    radz: 10_000,
                    xy: 0,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                }]
            },
            random: PhysicsRandom::default(),
            integration: Integration::default(),
        }
    }
    fn step(&mut self, timing: Step) -> Vec<contact_trace::Sample> {
        contact_trace::capture(|| {
            advance_motion(
                &mut self.physics,
                &mut self.body,
                Input::NEUTRAL,
                TORNADO,
                &self.trackers,
                &mut self.random,
                &mut MotionStep::new(timing, &mut self.integration),
            );
        })
    }
}
fn phase<'a>(trace: &'a [contact_trace::Sample], name: &str) -> &'a contact_trace::Sample {
    trace.iter().find(|sample| sample.stage == name).unwrap()
}
fn timing(parts: u16) -> Step {
    Step {
        authored_dt: 1.0 / f32::from(parts),
        ..Step::SOURCE
    }
    .with_experimental_scaling(true)
    .with_java_bug_fixes(true)
}

#[test]
fn native_skin_boundary_matches_java_for_approach_departure_and_raised_planes() {
    let fixture = include_str!("../../tests/fixtures/contact_skin.csv");
    for row in fixture.lines().skip(1) {
        let v: Vec<f32> = row.split(',').map(|v| v.parse().unwrap()).collect();
        assert_eq!(v.len(), 7, "source fixture schema changed: {row}");
        let mut rig = Rig::new(v[0], v[1], v[2]);
        rig.step(Step::SOURCE);
        for (actual, expected) in [
            rig.body.y,
            rig.physics.scy[0],
            f32::from(rig.physics.wtouch),
            f32::from(rig.physics.mtouch),
        ]
        .into_iter()
        .zip(&v[3..])
        {
            assert!(
                (actual - expected).abs() < 0.002,
                "{row}: Rust={actual}, Java={expected}"
            );
        }
    }
}

#[test]
fn only_unadapted_skin_cancels_departure_displacement_without_a_second_impulse() {
    for surface in [250.0, -250.0] {
        for parts in [1, 2, 4, 6, 12] {
            for experimental in [false, true] {
                let step = timing(parts).with_experimental_scaling(experimental);
                let h = step.authored_dt;
                let mut rig = Rig::new(surface, 0.0, -20.0);
                let trace = rig.step(step);
                let free = phase(&trace, "free");
                let collision = phase(&trace, "collision");
                let projected = phase(&trace, "projected");
                let travel = -20.0 * h + if experimental { 3.5 } else { 7.0 } * h * h;
                let captured = !experimental && travel > -5.0;
                for wheel in 0..4 {
                    assert!((free.points[1][wheel] - (surface + travel)).abs() < 0.002);
                    assert!((free.velocity[wheel] - (-20.0 + 7.0 * h)).abs() < 0.002);
                    assert_eq!(projected.velocity[wheel], collision.velocity[wheel]);
                    assert!(projected.velocity[wheel] < 0.0);
                    let expected = if captured { surface } else { surface + travel };
                    assert!((projected.points[1][wheel] - expected).abs() < 0.002);
                }
                assert_eq!(rig.physics.wtouch, captured);
            }
        }
    }
}

#[test]
fn equal_elapsed_time_preserves_rebound_travel_under_subdivision() {
    for surface in [250.0, -250.0] {
        for parts in [1, 2, 4, 6, 12] {
            let step = timing(parts);
            let mut rig = Rig::new(surface, 0.0, 100.0 - 7.0 * step.authored_dt);
            rig.step(step);
            assert!(rig.physics.wtouch);
            assert!(rig.physics.scy.iter().all(|v| (*v + 20.0).abs() < 0.002));
            let origin = rig.body.y;
            let mut cancelled_rise = 0.0;
            for _ in 0..parts {
                let trace = rig.step(timing(parts));
                let free = phase(&trace, "collision");
                let projected = phase(&trace, "projected");
                cancelled_rise += projected.points[1][0] - free.points[1][0];
                assert_eq!(projected.velocity, free.velocity);
                assert_eq!([rig.physics.pxy, rig.physics.pzy], [0.0, 0.0]);
            }
            let rise = origin - rig.body.y;
            println!(
                "surface={surface}, substeps={parts}, rise_cm={rise:.4}, cancelled_cm={cancelled_rise:.4}, final_vy={:.4}",
                rig.physics.scy[0]
            );
            // One authored unit of constant-acceleration free travel: 20 - 7/2.
            assert!(
                (rise + cancelled_rise - 16.5).abs() < 0.01,
                "{parts} subdivisions: rise={rise}, cancelled={cancelled_rise}"
            );
            assert!((rig.physics.scy[0] + 13.0).abs() < 0.002);
            assert!((rise - 16.5).abs() < 0.01);
            assert!(cancelled_rise.abs() < 0.01);
            assert!(!rig.physics.wtouch);
        }
    }
}

#[test]
fn adapted_skin_retains_approach_rest_and_penetration_independent_of_source_fixes() {
    for fixes in [false, true] {
        for experimental in [false, true] {
            let mut state = Integration::default();
            let step = MotionStep::new(
                Step::SOURCE
                    .with_experimental_scaling(experimental)
                    .with_java_bug_fixes(fixes),
                &mut state,
            );
            for surface in [250.0, -250.0] {
                for (before, after, captured) in [
                    (-6.0, -4.0, true),  // Approaching inside the unchanged band.
                    (-4.0, -4.0, true),  // Stationary support.
                    (2.0, 1.0, true),    // Separating, still penetrating.
                    (2.0, 0.0, true),    // Exactly on the plane.
                    (-6.0, -5.0, false), // Original strict outer boundary.
                    (0.0, -4.0, !experimental),
                    (1.0, -4.0, !experimental), // Crossed out of penetration.
                ] {
                    assert_eq!(
                        step.horizontal_contact(surface + after, surface + before, surface),
                        captured
                    );
                }
            }
        }
    }
}

#[test]
fn outward_penetration_is_repaired_without_reflecting_or_strengthening_velocity() {
    for surface in [250.0, -250.0] {
        let mut rig = Rig::new(surface, -3.0, -2.0);
        let trace = rig.step(timing(12));
        let free = phase(&trace, "collision");
        let projected = phase(&trace, "projected");
        assert!(free.points[1].iter().all(|height| *height > surface));
        assert!(free.velocity.iter().all(|velocity| *velocity < 0.0));
        assert_eq!(projected.points[1], [surface; 4]);
        assert_eq!(projected.velocity, free.velocity);
        assert!(rig.physics.wtouch);
    }
}

#[test]
fn released_rebound_reenters_horizontal_support_with_the_original_response() {
    for surface in [250.0, -250.0] {
        for parts in [1, 2, 4, 6, 12] {
            let step = timing(parts);
            let mut rig = Rig::new(surface, 0.0, 100.0 - 7.0 * step.authored_dt);
            rig.step(step);
            assert!(rig.physics.wtouch);
            rig.step(step);
            assert!(!rig.physics.wtouch);
            let mut landed = false;
            for _ in 0..parts * 8 {
                let trace = rig.step(step);
                if !rig.physics.wtouch {
                    continue;
                }
                let before = phase(&trace, "collision");
                let after = phase(&trace, "projected");
                assert!(before.velocity.iter().all(|v| *v >= 0.0));
                assert_eq!(after.points[1], [surface; 4]);
                for wheel in 0..4 {
                    let expected =
                        impacts::horizontal_rebound(before.velocity[wheel], TORNADO.bounce);
                    assert_eq!(after.velocity[wheel], expected);
                }
                landed = true;
                break;
            }
            assert!(
                landed,
                "surface={surface}, substeps={parts}: no return contact"
            );
        }
    }
}
