//! Short contact episodes: qualify rebound release without a full-race target.
use super::*;
use crate::definition::RaceDefinition;

fn flat_impact(hz: u32, experimental: bool, elevated: bool) -> Simulation {
    let track = Track {
        trackers: if elevated {
            vec![Tracker {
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
        .with_experimental_scaling(experimental);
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
            let mut sim = flat_impact(hz, false, elevated);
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
fn experimental_contact_reach_releases_real_rebounds_at_low_and_high_rates() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for elevated in [false, true] {
            let mut sim = flat_impact(hz, true, elevated);
            sim.step([Input::NEUTRAL]);
            let impact = sim.snapshot();
            let car = &impact.cars[0];
            assert!(car.physics.wtouch);
            assert!(car.physics.scy.iter().all(|v| *v < 0.0));
            sim.step([Input::NEUTRAL]);
            let released = sim.snapshot();
            let car = &released.cars[0];
            assert!(
                car.body.y < impact.cars[0].body.y,
                "{hz} Hz elevated={elevated}: outgoing motion must raise the actual car"
            );
            assert!(
                !car.physics.wtouch,
                "{hz} Hz elevated={elevated}: a rebound must leave support"
            );
        }
    }
}

#[test]
fn scaled_contact_reach_retains_resting_support_while_driving() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for elevated in [false, true] {
            let mut sim = flat_impact(hz, true, elevated);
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

#[test]
fn identical_side_contact_geometry_keeps_its_compression_correction() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        let dt = LEGACY_UPDATES_PER_SECOND / hz as f32;
        let mut angles = Vec::new();
        for experimental in [false, true] {
            let mut sim = flat_impact(hz, experimental, false);
            let entity = sim.entities[0];
            {
                let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                body.xy = 30.0;
                // Same moved/projected wheel patch at each rate, not the same
                // complete trajectory: the low side starts one cm above ground
                // and descends twenty cm during this update.
                body.y = 249.0
                    - body.geometry.grat as f32 * crate::legacy_physics::cos(30.0)
                    - 65.0 * crate::legacy_physics::sin(30.0);
            }
            {
                let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                physics.pxy = 30.0;
                physics.scy = [20.0 / dt - 7.0 * dt; 4];
            }
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let physics = &snapshot.cars[0].physics;
            assert!(
                physics.wtouch && !physics.mtouch,
                "exercise partial side contact"
            );
            assert!(physics.scy.iter().any(|v| *v < 0.0) && physics.scy.iter().any(|v| *v > 0.0));
            assert!(
                (physics.pxy - 30.0).abs() > 5.0,
                "exercise compression, not the one-degree fallback"
            );
            angles.push(physics.pxy);
        }
        assert!(
            (angles[0] - angles[1]).abs() < 0.001,
            "{hz} Hz identical contact geometry: baseline {} vs experimental {}",
            angles[0],
            angles[1]
        );
    }
}
