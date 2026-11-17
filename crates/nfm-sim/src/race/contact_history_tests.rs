//! Runtime predictor state, lifecycle and rollback, independent of test-only TLS.
use super::*;
use crate::definition::RaceDefinition;

fn falling(hz: u32, enabled: bool) -> Simulation {
    let definition = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_contact_history(enabled);
    let mut sim = Simulation::from_definition(&definition);
    let mut state = sim.snapshot();
    let car = &mut state.cars[0];
    car.body.y = -1200.0;
    car.body.xy = 25.0;
    car.body.zy = 35.0;
    car.physics.pxy = 25.0;
    car.physics.pzy = 35.0;
    car.physics.scy = [170.0; 4];
    car.physics.scz = [200.0; 4];
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    sim.restore(&state);
    sim
}

#[test]
fn runtime_contact_history_is_hashed_and_replayed_at_every_tick() {
    for hz in [21, 60, 120, 240] {
        let mut sim = falling(hz, true);
        let mut saw_residual = false;
        for _ in 0..hz * 2 {
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let expected = sim.snapshot();
            if let Some(h) = &expected.cars[0].integration.contact_history {
                saw_residual |= h.residual.into_iter().flatten().any(|v| v.abs() > 0.01);
                let mut changed = expected.clone();
                changed.cars[0]
                    .integration
                    .contact_history
                    .as_mut()
                    .unwrap()
                    .residual[1][0] += 1.0;
                assert_ne!(expected.digest(), changed.digest());
            }
            sim.restore(&before);
            sim.step([Input::NEUTRAL]);
            assert_eq!(sim.snapshot(), expected);
        }
        assert!(saw_residual, "{hz}: qualify actual accumulated motion");
    }
}

#[test]
fn discontinuous_pose_or_support_geometry_discards_the_old_trajectory() {
    let mut sim = falling(120, true);
    for _ in 0..15 {
        sim.step([Input::NEUTRAL]);
    }
    let saved = sim.snapshot();
    assert!(saved.cars[0].integration.contact_history.is_some());
    for support in [false, true] {
        let mut changed = saved.clone();
        if support {
            changed.cars[0].body.geometry.grat += 1;
        } else {
            changed.cars[0].body.x += 10000.0;
        }
        sim.restore(&changed);
        sim.step([Input::NEUTRAL]);
        let actual = sim.snapshot();
        changed.cars[0].integration.contact_history = None;
        sim.restore(&changed);
        sim.step([Input::NEUTRAL]);
        assert_eq!(actual, sim.snapshot());
    }
}

#[test]
fn disabled_and_whole_authored_steps_keep_no_predictor_state() {
    for (hz, enabled) in [(120, false), (20, true)] {
        let mut sim = falling(hz, enabled);
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
            assert!(sim.snapshot().cars[0].integration.contact_history.is_none());
        }
    }
}

#[test]
fn repair_clears_contact_history() {
    let mut sim = falling(120, true);
    sim.step([Input::NEUTRAL]);
    let mut car = sim.snapshot().cars.remove(0);
    assert!(car.integration.contact_history.is_some());
    let pristine = car.body.polygons.clone();
    crate::legacy_physics::repair_vehicle(
        &mut car.physics,
        &mut car.body,
        &mut car.integration,
        &pristine,
    );
    assert!(car.integration.contact_history.is_none());
}

#[test]
fn centered_contact_history_does_not_add_shared_translation() {
    let sim = falling(120, true);
    let mut car = sim.snapshot().cars.remove(0);
    car.body.x = 0.0;
    car.body.y = 0.0;
    car.body.z = 0.0;
    car.physics.pxy = 0.0;
    car.physics.pzy = 0.0;
    let grat = car.body.geometry.grat;
    let rigid = crate::legacy_physics::contact_points(
        &car.body,
        &car.physics,
        crate::legacy_physics::TORNADO,
    );
    let differential = [
        [-3.0, -1.0, 1.0, 3.0],
        [4.0, -4.0, 4.0, -4.0],
        [-2.0, 2.0, 3.0, -3.0],
    ];
    let common = [10.0, -6.0, 4.0];
    let projected = std::array::from_fn(|a| {
        std::array::from_fn(|k| rigid[a][k] + common[a] + differential[a][k])
    });
    let mut timing = crate::legacy_physics::Step::at(120).with_contact_history(true);
    timing.experimental_scaling = true;
    let mut step = crate::legacy_physics::MotionStep::new(timing, &mut car.integration);
    step.finish_contact_history(&car.body, &car.physics, grat, projected);
    assert_eq!(
        car.integration.contact_history.as_ref().unwrap().residual,
        differential
    );
    // The shared [10,-6,4] displacement is deliberately absent from memory.
    for axis in car.integration.contact_history.unwrap().residual {
        assert_eq!(axis.into_iter().sum::<f32>(), 0.0);
    }
}
