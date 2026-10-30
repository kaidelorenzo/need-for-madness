//! A positional contact must not commit the rigid predictor as new momentum.
use super::*;
use crate::{
    definition::RaceDefinition,
    legacy_physics::{Step, contact_trace},
};

fn departing_overlap(hz: u32, roll: f32) -> Simulation {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(true);
    let mut sim = Simulation::from_definition(&definition);
    let mut state = sim.snapshot();
    let c = &mut state.cars[0];
    c.body.x = 0.0;
    c.body.z = 0.0;
    c.body.xy = roll;
    c.physics.pxy = roll;
    c.physics.scy = [-40.0, -45.0, -40.0, -45.0];
    c.physics.mtouch = false;
    c.physics.wtouch = false;
    let lowest = c
        .body
        .geometry
        .keyx
        .into_iter()
        .map(|x| {
            x as f32 * crate::legacy_physics::sin(roll)
                + c.body.geometry.grat as f32 * crate::legacy_physics::cos(roll)
        })
        .fold(f32::NEG_INFINITY, f32::max);
    c.body.y = 250.0 - lowest + 10.0;
    sim.restore(&state);
    sim
}

#[test]
fn separating_overlap_does_not_accelerate_subsequent_free_rotation() {
    let mut sim = departing_overlap(120, 40.0);
    let before = sim.snapshot();
    let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
    let free = phases.iter().find(|p| p.stage == "free").unwrap();
    let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
    assert!(
        free.velocity.iter().all(|v| *v < 0.0),
        "fixture must be departing at every point"
    );
    assert_eq!(
        free.velocity, projected.velocity,
        "fixture must have no velocity response"
    );
    assert_ne!(
        free.points, projected.points,
        "fixture must require geometric contact repair"
    );
    let mut actual = sim.snapshot();
    let mut expected = actual.clone();
    let h = Step::at(120).authored_dt;
    expected.cars[0].physics.scy = before.cars[0].physics.scy.map(|v| v + 7.0 * h);
    // Give both states the same repaired pose, well away from all contacts.
    // Only the velocity retained by the overlap pass is allowed to differ.
    for state in [&mut actual, &mut expected] {
        state.cars[0].body.y -= 1000.0;
        state.cars[0].physics.wtouch = false;
        state.cars[0].physics.mtouch = false;
    }
    sim.restore(&actual);
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
        .with_tick_hz(120)
        .unwrap()
        .with_experimental_scaling(true);
    let mut control = Simulation::from_definition(&definition);
    control.restore(&expected);
    for _ in 0..6 {
        sim.step([Input::NEUTRAL]);
        control.step([Input::NEUTRAL]);
    }
    let actual = sim.snapshot();
    let expected = control.snapshot();
    assert_eq!(
        actual.cars[0].physics.pxy,
        expected.cars[0].physics.pxy,
        "an outgoing, purely geometric overlap changed later free rotation: retained rates={:?}, gravity-only rates={:?}",
        projected.velocity,
        before.cars[0].physics.scy.map(|v| v + 7.0 * h)
    );
    assert!(
        actual == expected,
        "free-flight snapshots differ after a response-free contact"
    );
}

#[test]
fn geometric_overlap_retains_gravity_only_velocity_when_no_impulse_occurs() {
    for hz in [20, 21, 59, 120, 240] {
        for roll in [-70.0, -40.0, -20.0, 20.0, 40.0, 70.0] {
            let mut sim = departing_overlap(hz, roll);
            let before = sim.snapshot();
            let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
            let free = phases.iter().find(|p| p.stage == "free").unwrap();
            let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
            assert_eq!(
                free.velocity, projected.velocity,
                "{hz} Hz roll={roll}: no physical impulse is expected"
            );
            let after = sim.snapshot();
            let expected = before.cars[0]
                .physics
                .scy
                .map(|v| v + 7.0 * Step::at(hz).authored_dt);
            assert_eq!(
                after.cars[0].physics.scy, expected,
                "{hz} Hz roll={roll}: geometric contact manufactured a velocity change"
            );
        }
    }
}

#[test]
fn departing_overlap_replays_through_ggrs() {
    for hz in [21, 120, 240] {
        let mut reference = departing_overlap(hz, 40.0);
        let predicted = departing_overlap(hz, 40.0);
        let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
        for tick in 0..hz {
            reference.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert!(
                reference.snapshot() == replay.snapshot(),
                "{hz} Hz tick {tick}: overlap response did not replay exactly"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}

#[test]
#[allow(
    clippy::float_cmp,
    reason = "Identify the exact authored floor projection"
)]
fn side_impact_rebound_matches_contacted_points_motion_in_the_next_free_step() {
    let hz = 59;
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(true);
    let mut sim = Simulation::from_definition(&definition);
    let mut start = sim.snapshot();
    let c = &mut start.cars[0];
    c.body.x = 0.0;
    c.body.z = 0.0;
    c.body.xy = -30.0;
    c.physics.pxy = -30.0;
    c.physics.scy = [100.0; 4];
    c.physics.mtouch = false;
    c.physics.wtouch = false;
    let lowest = c
        .body
        .geometry
        .keyx
        .into_iter()
        .map(|x| {
            x as f32 * crate::legacy_physics::sin(-30.0)
                + c.body.geometry.grat as f32 * crate::legacy_physics::cos(-30.0)
        })
        .fold(f32::NEG_INFINITY, f32::max);
    c.body.y = 250.0 - 20.0 - lowest;
    sim.restore(&start);
    let impact = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
    let free = impact.iter().find(|p| p.stage == "free").unwrap();
    let projected = impact.iter().find(|p| p.stage == "projected").unwrap();
    let contacted: Vec<_> = (0..4)
        .filter(|&k| projected.points[1][k] == 250.0 && free.points[1][k] > 250.0)
        .collect();
    assert_eq!(
        contacted,
        vec![0, 2],
        "fixture must be a two-wheel side impact"
    );
    let requested = contacted
        .iter()
        .map(|&k| projected.velocity[k])
        .sum::<f32>()
        / 2.0;
    assert!(requested < 0.0);
    let mut airborne = sim.snapshot();
    airborne.cars[0].body.y -= 1000.0;
    airborne.cars[0].physics.wtouch = false;
    airborne.cars[0].physics.mtouch = false;
    sim.restore(&airborne);
    let flight = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
    // The saved experimental carry is part of the collision geometry. Measure
    // actual virtual travel from probe_start, rather than from rigid anchors
    // which deliberately omit that deformation.
    let entry = flight.iter().find(|p| p.stage == "probe_start").unwrap();
    let free = flight.iter().find(|p| p.stage == "free").unwrap();
    let actual = contacted
        .iter()
        .map(|&k| free.points[1][k] - entry.points[1][k])
        .sum::<f32>()
        / 2.0;
    let h = Step::at(hz).authored_dt;
    let expected = requested * h + 7.0 * h * h / 2.0;
    // Probe travel uses the incoming physical velocity and elapsed gravity;
    // retained deformation must not be counted as another velocity impulse.
    assert!(
        (actual - expected).abs() < 0.02,
        "{hz} Hz side impact: contacted points moved {actual} cm, expected {expected} from reflected rate {requested}; geometric pose correction must not consume rebound velocity"
    );
}
