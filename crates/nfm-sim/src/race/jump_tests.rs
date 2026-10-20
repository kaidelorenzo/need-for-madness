//! Full stage-26 jumps and isolated air controls from the same real launch.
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

fn approach(definition: &RaceDefinition) -> Simulation {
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
    sim
}

fn launch(definition: &RaceDefinition) -> Snapshot {
    let mut sim = approach(definition);
    for _ in 0..definition.tick_hz() * 5 {
        sim.step([Input::from_bits(Input::UP).unwrap()]);
        let state = sim.snapshot();
        if state.cars[0].body.z > 25_000.0 && !state.cars[0].physics.wtouch {
            return state;
        }
    }
    panic!("Tornado Shark did not leave the first stage-26 ramp");
}

#[derive(Clone, Copy, Debug)]
enum TrickEntry {
    Takeoff,
    BeyondRamp,
}

#[derive(Debug)]
struct Jump {
    launch_vertical: f32,
    launch_forward: f32,
    landing_z: f32,
    landing_time: f32,
}

fn independent_jump(definition: &RaceDefinition, entry: TrickEntry) -> Jump {
    let mut sim = approach(definition);
    let hz = definition.tick_hz();
    let mut takeoff = None;
    let mut trick_engaged = false;
    for tick in 1..=hz * 8 {
        let previous = sim.snapshot();
        let car = &previous.cars[0];
        trick_engaged |= match entry {
            TrickEntry::Takeoff => car.body.z >= 22_000.0 && !car.physics.wtouch,
            TrickEntry::BeyondRamp => car.body.z >= 25_000.0,
        };
        let trick = if trick_engaged { Input::HANDBRAKE } else { 0 };
        sim.step([Input::from_bits(Input::UP | trick).unwrap()]);
        let state = sim.snapshot();
        let car = &state.cars[0];
        if takeoff.is_none() && car.body.z >= 25_000.0 {
            assert!(
                !car.physics.wtouch,
                "{hz} Hz takeoff still touching the ramp"
            );
            takeoff = Some((
                car.physics.scy.iter().sum::<f32>() / 4.0,
                car.physics.scz.iter().sum::<f32>() / 4.0,
            ));
        }
        if car.body.z > 30_000.0 && car.physics.wtouch {
            let (launch_vertical, launch_forward) = takeoff.unwrap();
            return Jump {
                launch_vertical,
                launch_forward,
                landing_z: car.body.z,
                landing_time: tick as f32 / hz as f32,
            };
        }
    }
    panic!("{hz} Hz jump did not land");
}

#[test]
fn stage_26_full_speed_approach_and_trick_jump_preserve_recorded_handling() {
    let definition = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0).unwrap();
    // The support-transition trigger is retained; configured reconciliation
    // now measures speed in the same pitched basis as the drive target.
    // Per-rate recordings still expose unresolved contact/alignment sampling.
    // Columns: Hz, landing z with trick at takeoff, landing z beyond the ramp.
    let recordings = [
        (20, 42_572.34, 42_506.1),
        (30, 42_787.08, 42_724.605),
        (59, 42_159.93, 42_113.53),
        (60, 42_728.285, 42_637.824),
        (120, 42_306.875, 42_201.895),
        (144, 42_224.426, 42_153.47),
        (240, 42_986.652, 42_836.4),
    ];
    for (hz, takeoff, beyond_ramp) in recordings {
        for (entry, landing_z) in [
            (TrickEntry::Takeoff, takeoff),
            (TrickEntry::BeyondRamp, beyond_ramp),
        ] {
            let actual = independent_jump(&definition.clone().with_tick_hz(hz).unwrap(), entry);
            assert!(
                (actual.landing_z - landing_z).abs() < 1.0,
                "{entry:?} {hz} Hz full jump: {actual:?}, recorded landing z: {landing_z}"
            );
            assert!((4.5..5.5).contains(&actual.landing_time));
            assert!(actual.launch_vertical < 0.0);
            assert!(actual.launch_forward > 0.0);
        }
    }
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
        // Landing is sampled on ticks: allow one coarse reference tick of
        // forward travel in addition to the 1% integration-error allowance.
        let sampled_travel = launch.cars[0].physics.scz.iter().sum::<f32>().abs() / 4.0
            * super::LEGACY_UPDATES_PER_SECOND
            / 20.0;
        assert!(
            (range - reference_range).abs() < reference_range * 0.01 + sampled_travel,
            "{hz} Hz range: {range}, 20 Hz: {reference_range}"
        );
    }
}

#[test]
fn stage_26_trick_jump_replays_exactly_through_ggrs() {
    let stage = stage_26();
    for hz in [20, 120] {
        let definition = RaceDefinition::new(stage.clone(), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut reference = approach(&definition);
        let mut replay = crate::rollback::SyncTest::new(approach(&definition)).unwrap();
        for _ in 0..hz * 6 {
            let trick = if reference.snapshot().cars[0].body.z >= 25_000.0 {
                Input::HANDBRAKE
            } else {
                0
            };
            let input = Input::from_bits(Input::UP | trick).unwrap();
            reference.step([input]);
            replay.step([input]).unwrap();
            assert_eq!(reference.snapshot(), replay.snapshot());
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}

#[test]
fn stage_26_ramp_support_reconciliation_does_not_remove_slope_speed() {
    let base = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0).unwrap();
    for reserve in [0, 200] {
        let mut samples = Vec::new();
        for hz in [20, 120] {
            let definition = base.clone().with_tick_hz(hz).unwrap();
            let mut sim = approach(&definition);
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .xtpower = reserve;
            let mut reconciliations = 0;
            for _ in 0..hz * 4 {
                let before = sim.snapshot();
                let old = &before.cars[0];
                reconciliations += usize::from(old.physics.mtouch && old.physics.skid == 2);
                sim.step([Input::from_bits(Input::UP).unwrap()]);
                let state = sim.snapshot();
                let car = &state.cars[0];
                if car.body.z >= 25_000.0 {
                    assert!(!car.physics.wtouch && !car.physics.capsized);
                    samples.push((
                        car.physics.speed,
                        car.physics.scz.iter().sum::<f32>() / 4.0,
                        reconciliations,
                    ));
                    break;
                }
            }
        }
        assert_eq!(samples.len(), 2, "both approaches must leave the ramp");
        let (coarse, fine) = (samples[0], samples[1]);
        assert!(
            (fine.0 - coarse.0).abs() < coarse.0 * 0.01,
            "reserve={reserve}: scalar speed at 20/120 Hz: {samples:?}"
        );
        assert!(
            (fine.1 - coarse.1).abs() < coarse.1 * 0.02,
            "reserve={reserve}: forward wheel velocity at 20/120 Hz: {samples:?}"
        );
        assert!(
            fine.2 > coarse.2,
            "qualification must still encounter the additional high-rate support transitions"
        );
    }
}
