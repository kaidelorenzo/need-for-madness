//! Predict checked commands once, then compare their real execution tick by tick.
use super::*;
use nfm_sim::{
    race::Snapshot,
    rollback::{RollbackState, SyncTest},
};

fn load(sim: &mut RollbackState, state: Snapshot) {
    let frame = i32::try_from(state.frame).unwrap();
    let cell = ggrs::GameStateCell::default();
    cell.save(frame, Some(state), None);
    sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame }])
        .unwrap();
}
fn step(sim: &mut RollbackState) {
    sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
        inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
    }])
    .unwrap();
}
fn prepared(hz: u32) -> (RaceDefinition, RollbackState, Vec<Input>) {
    let def = solo(17, hz, oracle_profile());
    let mut state = Simulation::from_definition(&def).snapshot();
    // Keep the inactive human away from contacts and their shared RNG draws.
    state.cars[0].body.y = -1_000_000.0;
    state.cars[0].physics.mtouch = false;
    state.cars[0].physics.wtouch = false;
    state.cars[0].physics.gtouch = false;
    let (recorded, gate, lap) = partial_sample(hz);
    recorded.apply(&mut state, 1);
    state.cars[1].progress.next_checkpoint = gate;
    state.cars[1].progress.completed_laps = lap;
    let mut sim = RollbackState::new(Simulation::from_definition(&def));
    load(&mut sim, state);
    for _ in 0..hz * 2 {
        step(&mut sim);
        let state = sim.snapshot();
        if let Some(plan) = state.cars[1].ai.as_ref().unwrap().planned_flight() {
            let inputs: Vec<_> = plan.inputs().collect();
            if !inputs.is_empty() {
                return (def, sim, inputs);
            }
        }
    }
    panic!("{hz} Hz: expected a checked flight plan");
}
fn pose(body: &nfm_sim::legacy_physics::Body) -> [f32; 6] {
    [body.x, body.y, body.z, body.xz, body.xy, body.zy]
}

#[test]
fn checked_partial_jumps_execute_the_forecast_until_the_actual_award() {
    for hz in [21, 120] {
        let (def, mut sim, inputs) = prepared(hz);
        let commands = inputs.len();
        let plan_id = sim.snapshot().cars[1]
            .ai
            .as_ref()
            .unwrap()
            .planned_flight()
            .unwrap()
            .id();
        let expected = {
            let mut forecast = sim
                .simulation()
                .forecast(nfm_sim::race::PlayerId(1))
                .unwrap();
            let mut states = Vec::new();
            for input in inputs {
                forecast.step(input);
                let physics = forecast.dynamics();
                states.push((
                    pose(forecast.body()),
                    physics.power,
                    physics.xtpower,
                    physics.hitmag,
                ));
                if physics.mtouch && physics.trcnt == 10 {
                    break;
                }
            }
            assert!(
                forecast.dynamics().mtouch && forecast.dynamics().trcnt == 10,
                "{hz} Hz: checked flight must include its settled award"
            );
            states
        };
        let mut start = sim.snapshot();
        start.frame = 0;
        start.planning.reset();
        load(&mut sim, start.clone());
        let mut replay = SyncTest::new(Simulation::from_definition(&def)).unwrap();
        load(&mut replay.state, start);
        for (tick, (expected_pose, power, reserve, damage)) in expected.into_iter().enumerate() {
            step(&mut sim);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let car = &state.cars[1];
            let plan = car
                .ai
                .as_ref()
                .unwrap()
                .planned_flight()
                .expect("checked commands remain active through the award");
            assert_eq!(plan.id(), plan_id);
            assert_eq!(plan.inputs().len(), commands - tick - 1);
            assert_eq!(
                pose(&car.body),
                expected_pose,
                "{hz} Hz: execution diverged at tick {tick}"
            );
            assert_eq!(
                (car.physics.power, car.physics.xtpower, car.physics.hitmag),
                (power, reserve, damage),
                "{hz} Hz tick={tick}: award/damage divergence"
            );
        }
        let state = sim.snapshot();
        let car = &state.cars[1];
        assert!(car.physics.power >= 98.0 && car.physics.xtpower > 0);
    }
}

#[test]
fn displacement_invalidates_a_checked_jump_without_breaking_rollback() {
    for hz in [21, 120] {
        let (def, mut sim, inputs) = prepared(hz);
        let plan_id = sim.snapshot().cars[1]
            .ai
            .as_ref()
            .unwrap()
            .planned_flight()
            .unwrap()
            .id();
        let commands = inputs.len();
        let predicted = {
            let mut forecast = sim
                .simulation()
                .forecast(nfm_sim::race::PlayerId(1))
                .unwrap();
            forecast.step(inputs[0]);
            pose(forecast.body())
        };
        let mut displaced = sim.snapshot();
        displaced.frame = 0;
        displaced.planning.reset();
        displaced.cars[1].body.x += 1500.0;
        load(&mut sim, displaced.clone());
        let mut replay = SyncTest::new(Simulation::from_definition(&def)).unwrap();
        load(&mut replay.state, displaced);
        step(&mut sim);
        replay.step([Input::NEUTRAL]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        let after = sim.snapshot();
        assert_ne!(pose(&after.cars[1].body), predicted);
        assert!(
            !after.cars[1]
                .ai
                .as_ref()
                .unwrap()
                .planned_flight()
                .is_some_and(|plan| plan.id() == plan_id && plan.inputs().len() == commands - 1),
            "displaced motion must not consume the old command"
        );
        for _ in 0..hz * 4 {
            step(&mut sim);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
        }
    }
}

#[test]
#[ignore = "real-race checked-flight execution and actual landing awards, not a pace target"]
fn report_checked_flight_execution() {
    for hz in [21, 120] {
        report_one_run(hz);
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "One sequential optional trace keeps prediction invalidation and landing accounting aligned"
)]
fn report_one_run(hz: u32) {
    let def = solo(17, hz, Profile::advanced_racer());
    let mut sim = Simulation::from_definition(&def);
    let mut trajectory = std::collections::hash_map::DefaultHasher::new();
    let mut expectation = None;
    let mut flight: Option<(f32, f32, bool)> = None;
    let (mut checked, mut deviations, mut damaged_deviations, mut awards, mut partial) =
        (0, 0, 0, 0, 0);
    let mut replaced = 0;
    let mut after_partial = 0;
    let mut unprotected = 0;
    let (mut total_ms, mut worst_ms) = (0.0_f64, 0.0_f64);
    for tick in 0..hz * 60 {
        let before = sim.snapshot();
        let car = &before.cars[1];
        if expectation.is_none()
            && let Some(plan) = car.ai.as_ref().unwrap().planned_flight()
        {
            let mut forecast = sim.forecast(nfm_sim::race::PlayerId(1)).unwrap();
            let mut points = Vec::new();
            for input in plan.inputs() {
                forecast.step(input);
                points.push((
                    pose(forecast.body()),
                    forecast.dynamics().power,
                    forecast.dynamics().xtpower,
                    forecast.dynamics().hitmag,
                ));
            }
            if !points.is_empty() {
                checked += 1;
                expectation = Some((plan.id(), points.into_iter(), car.physics.hitmag));
            }
        }
        let started = std::time::Instant::now();
        sim.step([Input::NEUTRAL]);
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        total_ms += elapsed;
        worst_ms = worst_ms.max(elapsed);
        let state = sim.snapshot();
        std::hash::Hasher::write_u64(&mut trajectory, state.digest());
        let car = &state.cars[1];
        if let Some((id, steps, damage)) = &mut expectation {
            if let Some((position, power, reserve, hitmag)) = steps.next() {
                if pose(&car.body).map(f32::to_bits) != position.map(f32::to_bits)
                    || (car.physics.power, car.physics.xtpower, car.physics.hitmag)
                        != (power, reserve, hitmag)
                {
                    deviations += 1;
                    if car
                        .ai
                        .as_ref()
                        .unwrap()
                        .planned_flight()
                        .is_some_and(|plan| plan.id() == *id && plan.inputs().len() == steps.len())
                    {
                        damaged_deviations += usize::from(car.physics.hitmag > *damage);
                    } else {
                        replaced += 1;
                    }
                    expectation = None;
                }
            } else {
                expectation = None;
            }
        }
        let supported = car.physics.wtouch || car.physics.mtouch;
        if !supported && flight.is_none() {
            flight = Some((car.physics.power, 0.0, false));
        }
        if let Some((_, height, planned)) = &mut flight {
            *height = height.max(250.0 - car.body.y);
            *planned |= car.ai.as_ref().unwrap().planned_flight().is_some();
        }
        if supported
            && car.physics.trcnt == 10
            && let Some((power, height, planned)) = flight.take()
            && height > 300.0
        {
            awards += 1;
            let full = car.physics.power >= 98.0 && car.physics.xtpower > 0;
            partial += usize::from(!full);
            after_partial = usize::from(!full);
            println!(
                "EXECUTION_AWARD hz={hz} tick={tick} before={power:.2} after={:.2} protection={} height={height:.0} checked={planned}",
                car.physics.power, car.physics.xtpower
            );
        }
        if car.physics.xtpower > 0 {
            after_partial = 0;
        }
        unprotected += after_partial;
    }
    println!(
        "EXECUTION_STATE_HASH hz={hz} hash={:016x}",
        std::hash::Hasher::finish(&trajectory)
    );
    println!(
        "EXECUTION_COST hz={hz} mean_step_ms={:.3} worst_step_ms={worst_ms:.3}",
        total_ms / f64::from(hz * 60)
    );
    println!(
        "EXECUTION_SUMMARY hz={hz} checked={checked} deviations={deviations} physics_deviations_with_new_damage={damaged_deviations} plan_replaced_or_interrupted={replaced} substantial_awards={awards} partial={partial} unprotected_after_partial_seconds={:.2}",
        f64::from(u32::try_from(unprotected).unwrap()) / f64::from(hz)
    );
}

#[path = "cost.rs"]
mod cost;
