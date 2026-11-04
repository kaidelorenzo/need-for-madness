//! Following is separate from physical movement; display clearance is tested by nfm-game.
use super::*;
use crate::legacy_physics::contact_trace;

#[test]
fn following_side_landings_does_not_move_physics_or_break_replay() {
    for hz in [60, 120, 240] {
        for bank in [-60.0, -30.0, 30.0, 60.0] {
            let definition = RaceDefinition::new(
                Track {
                    trackers: Vec::new(),
                    ..Track::default()
                },
                vec![CarDefinition::tornado()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_experimental_scaling(true);
            let mut sim = Simulation::from_definition(&definition);
            let mut initial = sim.snapshot();
            initial.cars[0].body.y = -1800.0;
            initial.cars[0].body.xy = bank;
            initial.cars[0].physics.pxy = bank;
            initial.cars[0].physics.scy.fill(220.0);
            sim.restore(&initial);
            let mut landed = false;
            let mut replayed = false;
            for _ in 0..hz * 3 {
                let before = sim.snapshot();
                let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                let state = sim.snapshot();
                let car = &state.cars[0];
                landed |= car.physics.wtouch;
                // Following must not lift the car or alter collision impulses.
                let reconstructed = phases.iter().find(|p| p.stage == "reconstructed").unwrap();
                let followed = phases.iter().find(|p| p.stage == "followed").unwrap();
                assert_eq!(reconstructed.origin, followed.origin);
                assert_eq!(reconstructed.velocity, followed.velocity);
                assert_eq!(reconstructed.pose, followed.pose);
                if car.physics.wtouch && !replayed {
                    sim.restore(&before);
                    sim.step([Input::NEUTRAL]);
                    assert_eq!(state, sim.snapshot());
                    replayed = true;
                }
            }
            assert!(landed && replayed);
        }
    }
}
