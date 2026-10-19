//! Isolate air controls from rate-dependent ramp contact using one real launch.
use super::*;
use crate::{definition::RaceDefinition, legacy_physics::TORNADO};

fn stage_26() -> Track {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let mut models = std::collections::BTreeMap::new();
    Track::parse_stage(include_str!("../../../../assets/stages/26.txt"), |id| {
        let model = models.entry(id).or_insert_with(|| {
            let name = crate::catalog::OBJECT_NAMES[id - 10];
            let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
            Arc::new(crate::model::Model::parse_object(&source).unwrap())
        });
        Ok(model.clone())
    })
    .unwrap()
}

fn launch(definition: &RaceDefinition) -> Snapshot {
    let mut sim = Simulation::from_definition(definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.z = 16_000.0;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.power = 98.0;
        physics.speed = TORNADO.swits[2] as f32;
        physics.scz = [physics.speed; 4];
        physics.mtouch = true;
        physics.wtouch = true;
    }
    for _ in 0..definition.tick_hz() * 5 {
        sim.step([Input::from_bits(Input::UP).unwrap()]);
        let state = sim.snapshot();
        if state.cars[0].body.z > 25_000.0 && !state.cars[0].physics.wtouch {
            return state;
        }
    }
    panic!("Tornado Shark did not leave the first stage-26 ramp");
}

fn flight(definition: &RaceDefinition, launch: &Snapshot) -> (f32, f32, f32) {
    let mut sim = Simulation::from_definition(definition);
    sim.restore(launch);
    let hz = definition.tick_hz();
    let mut pitch_at_one_second = None;
    for tick in 1..=hz * 6 {
        sim.step([Input::from_bits(Input::UP | Input::HANDBRAKE).unwrap()]);
        let state = sim.snapshot();
        let car = &state.cars[0];
        if tick == hz {
            pitch_at_one_second = Some(car.physics.pzy);
        }
        if car.physics.wtouch {
            return (
                tick as f32 / hz as f32,
                car.body.z - launch.cars[0].body.z,
                pitch_at_one_second.expect("jump should last more than a second"),
            );
        }
    }
    panic!("{hz} Hz jump did not land");
}

#[test]
fn stage_26_trick_flight_from_the_same_full_speed_launch_stays_close_across_rates() {
    let definition = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(20)
        .unwrap();
    let launch = launch(&definition);
    let (reference_time, reference_range, reference_pitch) = flight(&definition, &launch);
    for hz in [30, 59, 60, 120, 144, 240] {
        let definition = definition.clone().with_tick_hz(hz).unwrap();
        let (time, range, pitch) = flight(&definition, &launch);
        assert!(
            (pitch - reference_pitch).abs() < 0.5,
            "{hz} Hz pitch: {pitch}, 20 Hz: {reference_pitch}"
        );
        // First contact is sampled on ticks. One 20-Hz interval is the
        // unavoidable measurement uncertainty of the reference landing.
        assert!(
            (time - reference_time).abs() <= 0.05,
            "{hz} Hz landing time: {time}, 20 Hz: {reference_time}"
        );
        assert!(
            (range / reference_range - 1.0).abs() < 0.01,
            "{hz} Hz range: {range}, 20 Hz: {reference_range}"
        );
    }
}
