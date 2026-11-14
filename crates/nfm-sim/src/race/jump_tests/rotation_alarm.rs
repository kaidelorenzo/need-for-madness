//! Reduce the ordinary-path neutral-landing alarm to individual movement passes.
use super::*;
use crate::legacy_physics::contact_trace;

#[expect(
    clippy::cast_possible_truncation,
    reason = "Bounded f64 test geometry enters f32 simulation state"
)]
pub(super) fn falling(hz: u32, experimental: bool, fixes: bool, descent: f32) -> Simulation {
    let car = CarDefinition::tornado();
    let mut track = Track::default();
    track.trackers.clear();
    for checkpoint in &mut track.checkpoints {
        checkpoint.z += 1_000_000;
    }
    let definition = RaceDefinition::new(track, vec![car.clone()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        // These saved strain/minimum-turn and native-alarm controls measure
        // the compression baseline, independently of the playtest default.
        .with_wheel_rotation(crate::legacy_physics::WheelRotation::Compression)
        .with_experimental_scaling(experimental)
        .with_java_bug_fixes(fixes);
    let mut sim = Simulation::from_definition(&definition);
    let mut start = sim.snapshot();
    let vehicle = &mut start.cars[0];
    vehicle.body.x = 0.0;
    vehicle.body.y = 0.0;
    vehicle.body.z = 0.0;
    vehicle.body.zy = -60.0;
    vehicle.body.xy = 0.0;
    vehicle.physics.pzy = -60.0;
    vehicle.physics.pxy = 0.0;
    vehicle.physics.scy = [descent; 4];
    vehicle.physics.scz = [0.0; 4];
    vehicle.physics.speed = 0.0;
    vehicle.physics.mtouch = false;
    vehicle.physics.wtouch = false;
    let lowest = matrix_metrics::support_heights(vehicle, car.spec().flipy)
        .into_iter()
        .fold(f64::NEG_INFINITY, f64::max);
    vehicle.body.y = (250.0 - 20.0 - lowest) as f32;
    sim.restore(&start);
    sim
}

#[test]
fn ordinary_neutral_pitch_landing_reproduces_the_saved_motion_alarm() {
    let mut sim = falling(59, false, false, 40.0);
    let mut motion = motion_alarms::MotionTrace::new(59);
    let start = sim.snapshot();
    motion
        .observe(&start, &start.cars[0], Input::NEUTRAL)
        .unwrap();
    let mut alarm = None;
    for tick in 1..=118 {
        let before = sim.snapshot();
        let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
        let after = sim.snapshot();
        if (86..=93).contains(&tick) {
            let car = &before.cars[0];
            println!(
                "ALARM_ENTRY tick={tick} body=[{},{},{},{},{},{}] pose=[{},{}] vy={:?} touch={}/{} cntouch={} integration={:?}",
                car.body.x,
                car.body.y,
                car.body.z,
                car.body.xz,
                car.body.xy,
                car.body.zy,
                car.physics.pxy,
                car.physics.pzy,
                car.physics.scy,
                car.physics.wtouch,
                car.physics.mtouch,
                car.physics.cntouch,
                car.integration
            );
            for p in &phases {
                if ["free", "projected", "aligned", "reconstructed"].contains(&p.stage) {
                    println!(
                        "ALARM_PHASE tick={tick} phase={} pose={:?} vy={:?} y={:?} z={:?}",
                        p.stage, p.pose, p.velocity, p.points[1], p.points[2]
                    );
                }
            }
        }
        if let Err(error) = motion.observe(&after, &after.cars[0], Input::NEUTRAL) {
            alarm = Some((tick, error));
            break;
        }
    }
    let (tick, alarm) =
        alarm.expect("the unchanged ordinary-path fixture must reproduce its alarm");
    assert_eq!(tick, 93);
    assert!(alarm.contains("uncommanded upright-to-inverted"));
}

#[test]
fn repaired_ordinary_neutral_pitch_landing_has_no_saved_motion_alarm() {
    let mut sim = falling(59, false, true, 40.0);
    let mut motion = motion_alarms::MotionTrace::new(59);
    let start = sim.snapshot();
    motion
        .observe(&start, &start.cars[0], Input::NEUTRAL)
        .unwrap();
    for _ in 0..118 {
        sim.step([Input::NEUTRAL]);
        let after = sim.snapshot();
        motion
            .observe(&after, &after.cars[0], Input::NEUTRAL)
            .unwrap();
    }
}

#[test]
fn the_same_saved_contact_state_turns_toward_projection_with_java_bug_fixes() {
    let mut source = falling(59, false, false, 40.0);
    for _ in 0..88 {
        source.step([Input::NEUTRAL]);
    }
    let saved = source.snapshot();
    assert_eq!(saved.cars[0].physics.pzy, 25.0);
    let mut fixed = falling(59, false, true, 40.0);
    fixed.restore(&saved);
    let source_phases = contact_trace::capture(|| source.step([Input::NEUTRAL]));
    let fixed_phases = contact_trace::capture(|| fixed.step([Input::NEUTRAL]));
    let source_projected = source_phases
        .iter()
        .find(|p| p.stage == "projected")
        .unwrap();
    let fixed_projected = fixed_phases
        .iter()
        .find(|p| p.stage == "projected")
        .unwrap();
    assert_eq!(source_projected.points, fixed_projected.points);
    assert_eq!(source_projected.velocity, fixed_projected.velocity);
    let source_result = source.snapshot();
    let fixed_result = fixed.snapshot();
    assert_eq!(source_result.cars[0].physics.pzy, 39.0);
    assert_eq!(fixed_result.cars[0].physics.pzy, 11.0);
    // A rollback to the identical incoming state reproduces each policy exactly.
    source.restore(&saved);
    fixed.restore(&saved);
    source.step([Input::NEUTRAL]);
    fixed.step([Input::NEUTRAL]);
    assert_eq!(source.snapshot(), source_result);
    assert_eq!(fixed.snapshot(), fixed_result);
}
