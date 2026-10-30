//! The real movement schedule must invalidate the grip sample across skipped
//! controller updates. These fixtures prescribe support, not a bounce target.
use super::*;
use crate::{definition::RaceDefinition, legacy_physics::contact_trace};

fn simulation(hz: u32) -> Simulation {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(true);
    let mut sim = Simulation::from_definition(&definition);
    let mut start = sim.snapshot();
    let car = &mut start.cars[0];
    car.body.x = 0.0;
    car.body.z = 0.0;
    car.body.xz = 0.0;
    car.body.xy = 0.0;
    car.body.zy = 0.0;
    car.body.y = 250.0 - car.body.geometry.grat as f32;
    car.physics.pxy = 0.0;
    car.physics.pzy = 0.0;
    car.physics.txz = 0.0;
    car.physics.mtouch = true;
    car.physics.wtouch = true;
    car.physics.gtouch = true;
    car.physics.speed = 100.0;
    car.physics.scz = [100.0; 4];
    car.physics.scy = [0.0; 4];
    sim.restore(&start);
    sim
}

fn step_and_replay(sim: &mut Simulation) -> (bool, f32) {
    let before = sim.snapshot();
    let trace = contact_trace::capture_drive(|| sim.step([Input::NEUTRAL]));
    let after = sim.snapshot();
    sim.restore(&before);
    sim.step([Input::NEUTRAL]);
    assert_eq!(sim.snapshot(), after);
    trace
        .into_iter()
        .find_map(|e| {
            if let contact_trace::DriveEvent::Grip {
                enabled,
                heading_change,
            } = e
            {
                Some((enabled, heading_change))
            } else {
                None
            }
        })
        .expect("movement must report its grip decision")
}

#[test]
fn a_return_to_grip_keeps_aerial_heading_error_in_source_units_and_replays() {
    for hz in [21, 60, 120, 240] {
        let mut sim = simulation(hz);
        assert!(step_and_replay(&mut sim).0);
        assert!(sim.snapshot().cars[0].integration.grip_heading_sampled);
        let mut airborne = sim.snapshot();
        let car = &mut airborne.cars[0];
        car.body.y -= 1000.0;
        car.body.xz = 10.0;
        car.physics.mtouch = false;
        car.physics.wtouch = false;
        car.physics.gtouch = false;
        sim.restore(&airborne);
        for _ in 0..3 {
            assert!(!step_and_replay(&mut sim).0);
            assert!(!sim.snapshot().cars[0].integration.grip_heading_sampled);
        }
        let mut landing = sim.snapshot();
        let car = &mut landing.cars[0];
        assert!(
            (car.physics.txz - 0.0).abs() < f32::EPSILON,
            "airborne frames must retain the source heading memory"
        );
        car.body.y = 250.0 - car.body.geometry.grat as f32;
        car.physics.scy = [0.0; 4];
        car.physics.mtouch = true;
        car.physics.wtouch = true;
        car.physics.gtouch = true;
        sim.restore(&landing);
        let (enabled, change) = step_and_replay(&mut sim);
        assert!(enabled);
        assert!(
            (change + 10.0).abs() < 0.001,
            "{hz} Hz returning grip amplified finite heading error: {change}"
        );
        assert!(sim.snapshot().cars[0].integration.grip_heading_sampled);
        assert!((sim.snapshot().cars[0].physics.txz - 10.0).abs() < 0.001);
    }
}

#[test]
fn grip_sample_validity_is_part_of_the_snapshot_hash() {
    let mut sim = simulation(120);
    sim.step([Input::NEUTRAL]);
    let checkpoint = sim.snapshot();
    assert!(checkpoint.cars[0].integration.grip_heading_sampled);
    let mut changed = checkpoint.clone();
    changed.cars[0].integration.grip_heading_sampled = false;
    assert_ne!(checkpoint.digest(), changed.digest());
    sim.restore(&changed);
    assert_eq!(sim.snapshot(), changed);
    sim.restore(&checkpoint);
    assert_eq!(sim.snapshot(), checkpoint);
}
