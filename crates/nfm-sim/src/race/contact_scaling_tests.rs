//! Short contact episodes: qualify rebound release without a full-race target.
use super::*;
use crate::definition::RaceDefinition;

fn flat_impact(hz: u32, experimental: bool, fixes: bool, elevated: bool) -> Simulation {
    let track = Track {
        trackers: if elevated {
            vec![Tracker {
                source_object: None,
                x: 0,
                y: -250,
                z: 0,
                radx: 10_000,
                rady: 1_000,
                radz: 10_000,
                xy: 0,
                zy: 0,
                skid: 0,
                damage: 1,
                notwall: false,
            }]
        } else {
            vec![]
        },
        ..Track::default()
    };
    let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(experimental)
        .with_java_bug_fixes(fixes);
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.z = 0.0;
        body.y = if elevated { -250.0 } else { 250.0 } - body.geometry.grat as f32;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.scy = [100.0; 4];
        physics.mtouch = false;
        physics.wtouch = false;
    }
    sim
}

#[test]
fn source_margin_reproduces_a_high_rate_rebound_being_clamped_back_down() {
    for hz in [120, 240] {
        for elevated in [false, true] {
            let mut sim = flat_impact(hz, false, false, elevated);
            sim.step([Input::NEUTRAL]);
            let impact = sim.snapshot();
            assert!(impact.cars[0].physics.scy.iter().all(|v| *v < 0.0));
            sim.step([Input::NEUTRAL]);
            let after = sim.snapshot();
            assert!(
                (after.cars[0].body.y - impact.cars[0].body.y).abs() < 0.001,
                "fixture must reproduce a physical rebound clamped to its previous height"
            );
            assert!(after.cars[0].physics.wtouch);
        }
    }
}

#[test]
fn adapted_contact_skin_releases_departing_rebounds_at_every_rate() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for elevated in [false, true] {
            let mut sim = flat_impact(hz, true, true, elevated);
            sim.step([Input::NEUTRAL]);
            let impact = sim.snapshot();
            let car = &impact.cars[0];
            assert!(car.physics.wtouch);
            assert!(car.physics.scy.iter().all(|v| *v < 0.0));
            sim.step([Input::NEUTRAL]);
            let released = sim.snapshot();
            let car = &released.cars[0];
            let h = crate::legacy_physics::Step::at(hz).authored_dt;
            let travel = impact.cars[0].physics.scy[0] * h + 3.5 * h * h;
            assert!(travel < 0.0);
            assert!(!car.physics.wtouch);
            let expected = impact.cars[0].body.y + travel;
            assert!(
                (car.body.y - expected).abs() < 0.001,
                "{hz} Hz elevated={elevated}"
            );
        }
    }
}

#[test]
fn source_contact_skin_retains_resting_support_while_driving() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for elevated in [false, true] {
            let mut sim = flat_impact(hz, true, true, elevated);
            {
                let mut physics = sim
                    .world
                    .get_mut::<VehiclePhysics>(sim.entities[0])
                    .unwrap();
                physics.scy = [0.0; 4];
                physics.mtouch = true;
                physics.wtouch = true;
            }
            let throttle = Input::from_bits(Input::UP).unwrap();
            for _ in 0..hz * 2 {
                sim.step([throttle]);
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[0];
                assert!(
                    car.physics.wtouch,
                    "{hz} Hz elevated={elevated}: lost resting contact"
                );
                assert!(
                    (car.body.y + car.body.geometry.grat as f32
                        - if elevated { -250.0 } else { 250.0 })
                    .abs()
                        < 0.01
                );
            }
        }
    }
}
