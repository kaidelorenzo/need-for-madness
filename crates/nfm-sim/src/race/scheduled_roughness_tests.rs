//! The alternative roughness clock changes disturbances, never the physics clock.
use super::*;
use crate::{definition::RaceDefinition, legacy_physics::Step};

fn definition(hz: u32, scheduled: bool) -> RaceDefinition {
    RaceDefinition::new(
        super::rough_recovery_tests::road(),
        vec![CarDefinition::tornado()],
        17,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
    .with_scheduled_roughness(scheduled)
}
fn simulation(definition: &RaceDefinition) -> Simulation {
    let mut sim = Simulation::from_definition(definition);
    let mut start = sim.snapshot();
    let c = &mut start.cars[0];
    c.body.x = 0.0;
    c.body.z = 0.0;
    c.physics.speed = 200.0;
    c.physics.scz = [200.0; 4];
    c.physics.mtouch = true;
    c.physics.wtouch = true;
    sim.restore(&start);
    sim
}
fn throttle() -> Input {
    Input::from_bits(Input::UP).unwrap()
}

#[test]
fn scheduled_roughness_keeps_physics_running_between_whole_bursts() {
    let mut sim = simulation(&definition(120, true));
    let start = sim.snapshot();
    for tick in 1..=5 {
        sim.step([throttle()]);
        let state = sim.snapshot();
        assert_eq!(state.random, start.random, "tick {tick}: no burst is due");
        assert!(state.cars[0].body.z > start.cars[0].body.z);
        assert!(state.cars[0].physics.scz[0] >= start.cars[0].physics.scz[0]);
        assert!(state.cars[0].physics.mtouch && state.cars[0].physics.wtouch);
        assert_eq!(state.cars[0].physics.scy, start.cars[0].physics.scy);
    }
    assert!(
        sim.snapshot().cars[0].physics.scz[0] > start.cars[0].physics.scz[0],
        "normal grip must accelerate the car before the first burst (integer targets can delay the first change)"
    );
    let mut expected_random = start.random;
    for _ in 0..8 {
        expected_random.random();
    }
    sim.step([throttle()]);
    let burst = sim.snapshot();
    assert_eq!(
        burst.random, expected_random,
        "one burst uses all four ordered two-draw assignments"
    );
    assert!(burst.cars[0].physics.scy.iter().any(|v| *v < 0.0));
}

#[test]
fn native_updates_keep_the_same_ordered_response_with_scheduling_enabled() {
    for experimental in [false, true] {
        let config = definition(21, false);
        let mut baseline = simulation(&config);
        let mut scheduled = simulation(&config);
        for _ in 0..20 {
            let step = Step::SOURCE.with_experimental_scaling(experimental);
            baseline.step_with_timing(&[throttle()], step);
            scheduled.step_with_timing(&[throttle()], step.with_scheduled_roughness(true));
            assert_eq!(baseline.snapshot(), scheduled.snapshot());
        }
    }
}

#[test]
fn scheduled_roughness_does_not_queue_kicks_while_airborne() {
    let mut sim = simulation(&definition(120, true));
    let mut start = sim.snapshot();
    start.cars[0].body.y = -10000.0;
    start.cars[0].physics.mtouch = false;
    start.cars[0].physics.wtouch = false;
    sim.restore(&start);
    for _ in 0..12 {
        sim.step([Input::NEUTRAL]);
    }
    let mut landed = sim.snapshot();
    assert_eq!(landed.random, start.random);
    assert!(
        landed.cars[0].body.y > start.cars[0].body.y,
        "gravity must still advance between bursts"
    );
    let c = &mut landed.cars[0];
    c.body.y = 206.0;
    c.physics.scy = [0.0; 4];
    c.physics.mtouch = true;
    c.physics.wtouch = true;
    sim.restore(&landed);
    sim.step([Input::NEUTRAL]);
    assert_eq!(
        sim.snapshot().random,
        start.random,
        "landing must not release deferred disturbances"
    );
}

#[test]
fn scheduled_roughness_phase_is_hashed_and_restored_by_rollback() {
    for hz in [20, 21, 120, 240] {
        let config = definition(hz, true);
        let mut reference = simulation(&config);
        let mut replay = crate::rollback::SyncTest::new(simulation(&config)).unwrap();
        for tick in 0..hz {
            reference.step([throttle()]);
            replay.step([throttle()]).unwrap();
            let checkpoint = reference.snapshot();
            assert_eq!(checkpoint, replay.snapshot());
            if tick == 0 {
                let phase = checkpoint.cars[0].integration.roughness_phase;
                assert!((0.0..1.0).contains(&phase));
                let mut changed = checkpoint.clone();
                changed.cars[0].integration.roughness_phase += 0.01;
                assert_ne!(checkpoint.digest(), changed.digest());
                let mut restored = simulation(&config);
                restored.restore(&checkpoint);
                assert_eq!(restored.snapshot(), checkpoint);
            }
        }
        assert!(replay.state.rollbacks > 0 && replay.state.replayed_frames > 0);
    }
}

#[test]
fn roughness_clock_counts_complete_periods_without_random_thinning() {
    let mut integration = crate::legacy_physics::Integration::default();
    let timing = Step {
        authored_dt: 0.125,
        ..Step::SOURCE
    }
    .with_scheduled_roughness(true);
    for index in 1..=16 {
        let mut step = crate::legacy_physics::MotionStep::new(timing, &mut integration);
        assert_eq!(step.rough_bursts(), u32::from(index % 8 == 0));
    }
    assert_eq!(integration.roughness_phase, 0.0);
    let timing = Step {
        authored_dt: 1.25,
        ..Step::SOURCE
    }
    .with_scheduled_roughness(true);
    let total = (0..4)
        .map(|_| crate::legacy_physics::MotionStep::new(timing, &mut integration).rough_bursts())
        .sum::<u32>();
    assert_eq!(
        total, 5,
        "a coarse tick must not silently discard a complete burst"
    );
    assert_eq!(integration.roughness_phase, 0.0);
}

#[test]
fn a_coarse_tick_applies_every_due_burst_without_repeating_grip() {
    let mut sim = simulation(&definition(20, true));
    let mut start = sim.snapshot();
    start.cars[0].integration.roughness_phase = 0.99;
    start.cars[0].physics.speed = 230.0;
    let mut expected_random = start.random.clone();
    for _ in 0..16 {
        expected_random.random();
    }
    sim.restore(&start);
    sim.step([throttle()]);
    let after = sim.snapshot();
    assert_eq!(
        after.random, expected_random,
        "two due bursts require eight complete assignments"
    );
    let grip_bound = start.cars[0].physics.scz[0]
        + crate::legacy_physics::TORNADO.grip * Step::at(20).authored_dt;
    assert!(
        after.cars[0].physics.scz[0] <= grip_bound,
        "catching up roughness events must not repeat driving grip"
    );
}
