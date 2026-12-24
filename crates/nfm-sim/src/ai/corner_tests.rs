//! Shared turn fixture for ground steering, ramp selection and airborne guidance.
use super::{Input, Track, config};
use crate::{car::CarDefinition, definition::RaceDefinition, race::Simulation};

pub(super) fn right_angle(bend: i32) -> Track {
    use crate::{
        race::{Axis, Checkpoint},
        stage::RoutePoint,
    };
    Track {
        trackers: vec![],
        checkpoints: vec![
            Checkpoint {
                x: -10000,
                z: bend,
                y: 250,
                axis: Axis::X,
            },
            Checkpoint {
                x: 0,
                z: 0,
                y: 250,
                axis: Axis::Z,
            },
        ],
        route: vec![
            RoutePoint {
                position: [0, 250, 0],
                kind: 0,
            },
            RoutePoint {
                position: [0, 250, bend],
                kind: 0,
            },
            RoutePoint {
                position: [-10000, 250, bend],
                kind: 1,
            },
            RoutePoint {
                position: [0, 250, 0],
                kind: 1,
            },
        ],
        ..Track::default()
    }
}

#[test]
fn advanced_racer_rounds_a_right_angle_at_speed() {
    for hz in [21, 120] {
        let track = right_angle(10000);
        let definition = RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[config::Profile::advanced_racer()])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        state.cars[0].body.x = 10_000.0;
        {
            let car = &mut state.cars[1];
            car.body.x = 0.0;
            car.body.z = 0.0;
            car.physics.power = 98.0;
            car.physics.speed = 240.0;
            car.physics.scz.fill(240.0);
            car.physics.wtouch = true;
            car.physics.mtouch = true;
        }
        sim.restore(&state);
        let mut wide = 0.0_f32;
        let mut cut = 0.0_f32;
        for _ in 0..hz * 6 {
            sim.step([Input::NEUTRAL]);
            let car = &sim.snapshot().cars[1];
            wide = wide.max(car.body.z - 10000.0);
            cut = cut.max((-car.body.x).min(10000.0 - car.body.z));
            if car.progress.next_checkpoint > 0 {
                break;
            }
        }
        assert!(wide < 500.0, "{hz} Hz ran wide by {wide}");
        assert!(
            cut < f32::from(config::Racing::default().corridor_width),
            "{hz} Hz cut inside by {cut}"
        );
        assert_eq!(sim.snapshot().cars[1].progress.next_checkpoint, 1);
    }
}
