//! Short landing observations separate physical response from body following.
use super::{contacts::before_contact, *};
use crate::legacy_physics::PhysicsMode;

fn angle_delta(before: f32, after: f32) -> f32 {
    (after - before + 180.0).rem_euclid(360.0) - 180.0
}

#[test]
fn a_rebounding_car_can_leave_flat_ground_even_with_a_small_step() {
    for hz in [20, 21, 60, 120, 240] {
        let definition = contacts::definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let entity = simulation.entities[0];
        {
            let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scy = [-20.0; 4];
            physics.mtouch = true;
            physics.wtouch = true;
        }
        let before = simulation.snapshot().cars[0].body.y;
        simulation.step([Input::NEUTRAL]);
        let state = simulation.snapshot();
        let car = &state.cars[0];
        assert!(car.physics.scy.iter().all(|v| *v < 0.0));
        assert!(
            car.body.y < before,
            "{hz} Hz clamped an upward-moving car to flat ground"
        );
        assert!(
            !car.physics.wtouch,
            "{hz} Hz retained contact while moving away from the ground"
        );
    }
}

#[test]
fn a_flat_landing_rebounds_instead_of_reacquiring_the_contact_margin() {
    for hz in [20, 21, 60, 120, 240] {
        let definition = contacts::definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let entity = simulation.entities[0];
        {
            let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scy = [100.0; 4];
            physics.mtouch = false;
            physics.wtouch = false;
        }
        simulation.step([Input::NEUTRAL]);
        let impact = simulation.snapshot();
        assert!(impact.cars[0].physics.wtouch);
        assert!(impact.cars[0].physics.scy.iter().all(|v| *v < 0.0));
        simulation.step([Input::NEUTRAL]);
        let rebound = simulation.snapshot();
        assert!(
            rebound.cars[0].body.y < impact.cars[0].body.y,
            "{hz} Hz absorbed the rebound by projecting the car back to the ground"
        );
        assert!(!rebound.cars[0].physics.wtouch);
    }
}

#[test]
#[ignore = "landing-response observations, not cross-rate trajectory targets"]
fn report_landing_response() {
    for (name, roll, pitch) in [
        ("rear20", 0.0, 20.0),
        ("rear45", 0.0, 45.0),
        ("side20", 20.0, 0.0),
        ("combined", 40.0, 20.0),
    ] {
        let base = contacts::definition();
        let state = before_contact(&base, roll, pitch);
        for speed in [0.0, 180.0] {
            for (mode, hz) in [
                (PhysicsMode::Legacy, 21),
                (PhysicsMode::Legacy, 120),
                (PhysicsMode::Revised, 21),
                (PhysicsMode::Revised, 120),
            ] {
                let definition = base.clone().with_tick_hz(hz).unwrap().with_physics(mode);
                let mut simulation = Simulation::from_definition(&definition);
                let mut state = state.clone();
                state.cars[0].physics.speed = speed;
                state.cars[0].physics.scz = [speed; 4];
                simulation.restore(&state);
                let mut physical_travel = 0.0;
                let mut visual_travel = 0.0;
                let mut peak_lag = 0.0_f32;
                let mut peak_up = 0.0_f32;
                let mut peak_physical_rate = 0.0_f32;
                let mut peak_visual_rate = 0.0_f32;
                for tick in 0..hz {
                    let before = simulation.snapshot();
                    simulation.step([Input::NEUTRAL]);
                    let after = simulation.snapshot();
                    let a = &before.cars[0];
                    let b = &after.cars[0];
                    let physical = angle_delta(a.physics.pxy, b.physics.pxy)
                        .hypot(angle_delta(a.physics.pzy, b.physics.pzy));
                    let visual =
                        angle_delta(a.body.xy, b.body.xy).hypot(angle_delta(a.body.zy, b.body.zy));
                    physical_travel += physical;
                    visual_travel += visual;
                    peak_physical_rate = peak_physical_rate.max(physical * hz as f32);
                    peak_visual_rate = peak_visual_rate.max(visual * hz as f32);
                    peak_lag = peak_lag.max(
                        angle_delta(b.body.xy, b.physics.pxy)
                            .hypot(angle_delta(b.body.zy, b.physics.pzy)),
                    );
                    peak_up = peak_up.max(-b.physics.scy.into_iter().sum::<f32>() / 4.0);
                    if tick + 1 == hz / 4 || tick + 1 == hz {
                        println!(
                            "LANDING_FEEL name={name} speed={speed} mode={mode:?} hz={hz} seconds={:.3} physical_travel={physical_travel:.2} visual_travel={visual_travel:.2} physical_rate={peak_physical_rate:.1} visual_rate={peak_visual_rate:.1} lag={peak_lag:.2} up={peak_up:.2} pitch={:.2} roll={:.2}",
                            (tick + 1) as f32 / hz as f32,
                            b.physics.pzy,
                            b.physics.pxy
                        );
                    }
                }
            }
        }
    }
}
