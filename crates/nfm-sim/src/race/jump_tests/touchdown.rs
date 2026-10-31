//! The coarse Nimi touchdown distinguishes a physical target from a visual snap.
use super::*;
use crate::legacy_physics::contact_trace;

fn simulation() -> Simulation {
    let car = Arc::new(
        CarDefinition::from_rad(
            include_str!("../../../../../assets/models/nimi.rad"),
            crate::car::BUILTIN_SPECS[4],
        )
        .unwrap(),
    );
    let definition = RaceDefinition::new(stage_26(), vec![car], 0)
        .unwrap()
        .with_tick_hz(21)
        .unwrap()
        .with_experimental_scaling(true)
        .with_java_bug_fixes(true);
    Simulation::from_definition(&definition)
}

#[test]
fn nimi_stage_26_touchdown_and_rebound_have_no_visual_motion_alarm() {
    let mut sim = simulation();
    let throttle = Input::from_bits(Input::UP).unwrap();
    let mut motion = motion_alarms::MotionTrace::new(21);
    let initial = sim.snapshot();
    motion
        .observe(&initial, &initial.cars[0], throttle)
        .unwrap();
    for _ in 0..21 * 15 {
        sim.step([throttle]);
        let current = sim.snapshot();
        motion
            .observe(&current, &current.cars[0], throttle)
            .unwrap();
    }
}

#[test]
fn frozen_nimi_touchdown_preserves_impulses_and_follows_its_target_through_rollback() {
    let mut sim = simulation();
    let throttle = Input::from_bits(Input::UP).unwrap();
    // Freeze the pre-touchdown values from the v77 stage trace. Reaching
    // tick 205 again is not a contract when the ramp response changes.
    let mut before = sim.snapshot();
    let car = &mut before.cars[0];
    car.body.x = 0.0;
    car.body.y = 98.11158;
    car.body.z = 36_226.79;
    car.body.xy = 0.0;
    car.body.zy = 89.497_734;
    car.physics.pxy = 0.0;
    car.physics.pzy = 89.497_734;
    car.physics.speed = 252.62668;
    car.physics.power = 82.410_286;
    car.physics.scy = [247.02449, 247.02449, 252.72943, 252.72943];
    car.physics.scz = [191.44385, 191.44385, 172.66577, 172.66577];
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    sim.restore(&before);
    let phases = contact_trace::capture(|| sim.step([throttle]));
    let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
    let incoming = phase("collision");
    let projected = phase("projected");
    let compressed = phase("compressed");
    let target = phase("pose");
    let followed = phase("followed");
    assert!(incoming.velocity.into_iter().all(|v| v > 0.0));
    assert_eq!(projected.points[1], [250.0; 4]);
    assert!(projected.velocity.into_iter().all(|v| v < 0.0));
    assert_eq!(projected.velocity, target.velocity);
    assert_eq!(projected.velocity, followed.velocity);
    assert!(compressed.pose[1].abs() < 10.0);
    assert_eq!(target.pose[1], 0.0);
    // Java's full-turn normalization still adds/subtracts 360. Those float
    // operations may round the lagging pose, but must not replace its angle.
    let before_visual = f64::from(before.cars[0].body.zy);
    let visual_change =
        (f64::from(target.visual[1]) - before_visual + 180.0).rem_euclid(360.0) - 180.0;
    let normalization_roundoff = 2.0 * f64::from(f32::EPSILON) * (before_visual.abs() + 360.0);
    assert!(
        visual_change.abs() <= normalization_roundoff,
        "flat physical classification overwrote the followed model"
    );
    // Independent f64 evaluation of the declared follower: the remaining
    // error plus four halves over one authored update.
    let h = f64::from(LEGACY_UPDATES_PER_SECOND / 21.0);
    let error = f64::from(target.visual[1] - target.pose[1]);
    let remaining = ((error.abs() + 4.0) * 2.0_f64.powf(-h) - 4.0).max(0.0);
    let expected = f64::from(target.pose[1]) + error.signum() * remaining;
    let roundoff = 4.0 * f64::from(f32::EPSILON) * error.abs().max(1.0);
    assert!((f64::from(followed.visual[1]) - expected).abs() <= roundoff);
    println!(
        "NIMI_TOUCHDOWN physical_pitch={}->{}->{} visual_pitch={}->{}->{}",
        projected.pose[1],
        compressed.pose[1],
        target.pose[1],
        target.visual[1],
        followed.visual[1],
        sim.snapshot().cars[0].body.zy
    );
    let mut expected = vec![sim.snapshot()];
    for _ in 0..21 {
        sim.step([throttle]);
        expected.push(sim.snapshot());
    }
    sim.restore(&before);
    for state in expected {
        sim.step([throttle]);
        assert_eq!(sim.snapshot(), state, "saved touchdown replay changed");
    }
}
