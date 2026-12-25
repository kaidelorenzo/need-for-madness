//! Check the experimental boundary without prescribing cross-rate trajectories.
use super::*;
use crate::input::Input;

fn body() -> Body {
    crate::race::Simulation::new(crate::race::Track::default())
        .snapshot()
        .cars
        .remove(0)
        .body
}

#[test]
fn angled_ground_impacts_keep_the_java_restitution_coefficient() {
    for hz in [21, 60, 120, 240] {
        for enabled in [false, true] {
            for angle in [0.0, 20.0, 60.0] {
                let timing = Step::at(hz).with_experimental_scaling(enabled);
                let mut body = body();
                body.y = 300.0;
                body.xy = angle;
                let mut physics = VehicleDynamics {
                    pxy: angle,
                    scy: [80.0; 4],
                    ..Default::default()
                };
                let mut integration = Integration::default();
                let mut random = PhysicsRandom::new(0);
                advance_motion(
                    &mut physics,
                    &mut body,
                    Input::NEUTRAL,
                    TORNADO,
                    &[],
                    &mut random,
                    &mut MotionStep::new(timing, &mut integration),
                );
                let incoming = 80.0 + 7.0 * timing.authored_dt;
                let factor = (TORNADO.bounce + (sin(angle).abs() / 3.0).min(0.4)).max(1.1);
                let expected = incoming - (incoming * factor).abs();
                for velocity in physics.scy {
                    assert!(
                        (velocity - expected).abs() < 0.001,
                        "{hz} Hz experimental={enabled} angle={angle}: {velocity} vs {expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn experimental_corrections_and_noise_use_separate_scalings() {
    let timing = Step {
        car_impact: Step::SOURCE.car_impact,
        authored_dt: 0.25,
        experimental_scaling: true,
        contact_history: false,
        scheduled_roughness: false,
        java_bug_fixes: false,
    };
    let mut integration = Integration::default();
    let mut step = MotionStep::new(timing, &mut integration);
    assert!((step.legacy_increment(8.0) - 2.0).abs() < 1e-6);
    assert!((step.random_walk_increment(8.0) - 4.0).abs() < 1e-6);
    step.grip_heading_change(0.0, true);
    assert!((step.grip_heading_change(8.0, true) - 32.0).abs() < 1e-6);
    let mut integration = Integration::default();
    let mut baseline = MotionStep::new(timing.with_experimental_scaling(false), &mut integration);
    assert!((baseline.legacy_increment(8.0) - 8.0).abs() < 1e-6);
    assert!((baseline.random_walk_increment(8.0) - 8.0).abs() < 1e-6);
    assert!((baseline.grip_heading_change(8.0, true) - 8.0).abs() < 1e-6);
}

#[test]
fn static_slope_overlap_applies_the_affine_controller_without_a_rate_dependent_kick() {
    for longitudinal in [false, true] {
        let response = |timing: Step| {
            let mut body = body();
            body.x = 0.0;
            body.z = 0.0;
            body.y =
                -1000.0 - f32::from(i16::try_from(body.geometry.grat).unwrap()) / cos(30.0) + 20.0;
            body.xy = if longitudinal { 0.0 } else { 30.0 };
            body.zy = if longitudinal { 30.0 } else { 0.0 };
            let mut physics = VehicleDynamics {
                pxy: body.xy,
                pzy: body.zy,
                ..Default::default()
            };
            let tracker = Tracker {
                source_object: None,
                y: -1000,
                xy: if longitudinal { 0 } else { 30 },
                zy: if longitudinal { -30 } else { 0 },
                radx: 2000,
                rady: 1000,
                radz: 2000,
                x: 0,
                z: 0,
                skid: 0,
                damage: 0,
                notwall: false,
            };
            advance_motion(
                &mut physics,
                &mut body,
                Input::NEUTRAL,
                TORNADO,
                &[tracker],
                &mut PhysicsRandom::new(0),
                &mut MotionStep::new(timing, &mut Integration::default()),
            );
            assert!(physics.wtouch);
            physics.scy.iter().sum::<f32>() / 4.0 - 7.0 * timing.authored_dt
        };
        for hz in [21, 60, 120, 240] {
            let step = Step::at(hz).with_experimental_scaling(true);
            let actual = response(step);
            // Static initial vertical channels, no forward travel. The source
            // construction puts normal depth at 20*cos(30°), while damping
            // integrates gravity continuously over the contacting interval.
            let c = f64::from(cos(30.0));
            let divisor = 1.0 + 20.0 / 30.0;
            let rate = -(1.0 - c / divisor).ln();
            let h = f64::from(step.authored_dt);
            let fade = 1.0 - (-rate * h).exp();
            let expected = -(20.0 * fade + 7.0 * (h - fade / rate));
            assert!(
                (f64::from(actual) - expected).abs() < 0.001,
                "{hz} Hz longitudinal={longitudinal}: {actual} vs affine flow {expected}"
            );
        }
    }
}

#[test]
fn java_bug_fix_controls_down_release_even_at_authored_time() {
    for scaling in [false, true] {
        let mut pitches = Vec::new();
        for enabled in [false, true] {
            let mut body = body();
            body.y = -1_000_000.0;
            let mut physics = VehicleDynamics {
                loop_state: 2,
                ucomp: -2.0,
                dcomp: 4.0,
                ..Default::default()
            };
            let mut integration = Integration::default();
            advance_motion(
                &mut physics,
                &mut body,
                Input::NEUTRAL,
                TORNADO,
                &[],
                &mut PhysicsRandom::new(0),
                &mut MotionStep::new(
                    Step::SOURCE
                        .with_experimental_scaling(scaling)
                        .with_java_bug_fixes(enabled),
                    &mut integration,
                ),
            );
            let expected = if enabled { 3.5 } else { 4.0 };
            assert!((physics.dcomp - expected).abs() < 1e-6);
            pitches.push(physics.pzy);
        }
        assert!(
            pitches[1] < pitches[0],
            "the guard fix must change actual pitch response too"
        );
    }
}

#[test]
fn source_air_control_rules_match_independently_executed_java() {
    let rows: Vec<_> = include_str!("../../tests/fixtures/behavior_policy.csv")
        .lines()
        .filter(|line| line.starts_with("air,"))
        .collect();
    for scenario in 0..4 {
        let mut body = body();
        body.y = -1_000_000.0;
        let mut physics = VehicleDynamics {
            loop_state: 2,
            ..Default::default()
        };
        match scenario {
            0 => {
                physics.ucomp = -2.0;
                physics.dcomp = 4.0;
            }
            1 => physics.dcomp = 0.1,
            2 => physics.lcomp = 0.1,
            3 => physics.rcomp = 19.9,
            _ => unreachable!(),
        }
        let input = if scenario == 3 {
            Input::from_bits(Input::RIGHT).unwrap()
        } else {
            Input::NEUTRAL
        };
        let mut integration = Integration::default();
        let mut random = PhysicsRandom::default();
        for tick in 0..3 {
            advance_motion(
                &mut physics,
                &mut body,
                input,
                TORNADO,
                &[],
                &mut random,
                &mut MotionStep::new(Step::SOURCE, &mut integration),
            );
            let fields: Vec<_> = rows[scenario * 3 + tick].split(',').collect();
            for (actual, field) in [physics.ucomp, physics.dcomp, physics.lcomp, physics.rcomp]
                .into_iter()
                .zip(&fields[3..])
            {
                let java: f32 = field.parse().unwrap();
                assert!(
                    (actual - java).abs() < 0.0001,
                    "scenario={scenario} tick={tick}: Rust={actual}, Java={java}"
                );
            }
        }
    }
}
