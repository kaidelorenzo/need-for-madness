//! Actual authored ramps, approached straight without trick inputs.
use super::*;

fn ramp_track(id: usize) -> Track {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    Track::parse_stage(&format!("set({id},0,9000,0)\nchk(40,0,20000,0)"), |id| {
        let name = crate::catalog::OBJECT_NAMES[id - 10];
        let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
        Ok(Arc::new(
            crate::model::Model::parse_object(&source).unwrap(),
        ))
    })
    .unwrap()
}

#[derive(Debug)]
struct Entry {
    pitch: f32,
    overturned: bool,
    backwards: bool,
    exit_z: f32,
}

fn drive(definition: &RaceDefinition, speed: f32, phase: f32, x: f32, source: bool) -> Entry {
    let mut simulation = Simulation::from_definition(definition);
    let entity = simulation.entities[0];
    {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = x;
        body.z = 5000.0 + phase;
    }
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.power = 98.0;
        physics.xtpower = 200;
        physics.speed = speed;
        physics.scz = [speed; 4];
        physics.mtouch = true;
        physics.wtouch = true;
    }
    let mut result = Entry {
        pitch: 0.0,
        overturned: false,
        backwards: false,
        exit_z: 5000.0 + phase,
    };
    for _ in 0..definition.tick_hz() * 6 {
        let input = [Input::from_bits(Input::UP).unwrap()];
        if source {
            simulation.step_legacy_reference(input);
        } else {
            simulation.step(input);
        }
        let state = simulation.snapshot();
        let car = &state.cars[0];
        let pitch = (car.physics.pzy + 180.0).rem_euclid(360.0) - 180.0;
        if car.body.z > 6500.0 && car.body.z < 14_000.0 {
            result.pitch = result.pitch.max(pitch.abs());
            result.overturned |= car.physics.capsized || pitch.abs() >= 90.0;
            result.backwards |= car.body.z < result.exit_z;
        }
        result.exit_z = car.body.z;
        if result.exit_z > 14_000.0 {
            break;
        }
    }
    result
}

#[test]
fn standard_and_table_ramp_entries_remain_upright_and_clear_the_obstacle() {
    let mut failures = Vec::new();
    for id in [26, 28] {
        let track = ramp_track(id);
        for hz in [20, 21, 30, 60, 120, 144, 240] {
            let definition = RaceDefinition::new(track.clone(), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            for speed in [100.0, 282.0] {
                for phase in [0.0, 70.0, 140.0] {
                    let entry = drive(&definition, speed, phase, 0.0, false);
                    if entry.overturned || entry.backwards || entry.exit_z <= 14_000.0 {
                        let reference = drive(&definition, speed, phase, 0.0, true);
                        failures.push(format!("ramp {id}, {hz} Hz, speed {speed}, phase {phase}: {entry:?}; reference {reference:?}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "diagnose authored ramp entry; no trajectory fitting"]
fn report_authored_ramp_entry() {
    for id in [26, 28, 29] {
        for speed in [100.0, 282.0] {
            for hz in [0, 21, 120, 240] {
                let definition =
                    RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
                        .unwrap()
                        .with_tick_hz(if hz == 0 { 21 } else { hz })
                        .unwrap();
                let entry = drive(&definition, speed, 0.0, 0.0, hz == 0);
                println!("RAMP id={id} speed={speed} hz={hz} {entry:?}");
            }
        }
    }
}

#[test]
#[ignore = "diagnose table-ramp entry across car geometry and approach lanes"]
fn report_table_ramp_lanes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let track = ramp_track(28);
    for slot in [0, 1, 3, 5, 11, 13, 15] {
        let name = crate::catalog::CAR_NAMES[slot];
        let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
        let car =
            Arc::new(CarDefinition::from_rad(&source, crate::car::BUILTIN_SPECS[slot]).unwrap());
        for hz in [21, 120] {
            let definition = RaceDefinition::new(track.clone(), vec![car.clone()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            for x in [-300.0, 0.0, 300.0] {
                for phase in [0.0, 70.0, 140.0] {
                    let speed = car.spec().swits[2] as f32;
                    let entry = drive(&definition, speed, phase, x, false);
                    if entry.overturned || entry.backwards || entry.exit_z <= 14_000.0 {
                        let original = drive(&definition, speed, phase, x, true);
                        println!(
                            "TABLE car={name} hz={hz} x={x} phase={phase} {entry:?}; source {original:?}"
                        );
                    }
                }
            }
        }
    }
}

#[derive(Debug, Default)]
struct TableEntry {
    overturned: bool,
    submerged: bool,
    max_pitch: f32,
    exit_z: f32,
}

fn stage_two_entry(
    definition: &RaceDefinition,
    x: f32,
    phase: f32,
    yaw: f32,
    source: bool,
) -> TableEntry {
    let mut simulation = Simulation::from_definition(definition);
    let entity = simulation.entities[0];
    let speed = definition.cars()[0].spec().swits[2] as f32;
    {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = -11100.0 + x;
        body.z = 30536.0 + phase;
        body.xz = yaw;
    }
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.power = 98.0;
        physics.xtpower = 200;
        physics.speed = speed;
        physics.scz = [speed * crate::legacy_physics::cos(yaw); 4];
        physics.scx = [-speed * crate::legacy_physics::sin(yaw); 4];
        physics.mxz = yaw;
        physics.cxz = yaw;
        physics.txz = yaw;
        physics.mtouch = true;
        physics.wtouch = true;
    }
    let mut result = TableEntry::default();
    for _ in 0..definition.tick_hz() * 6 {
        let input = [Input::from_bits(Input::UP).unwrap()];
        if source {
            simulation.step_legacy_reference(input);
        } else {
            simulation.step(input);
        }
        let snapshot = simulation.snapshot();
        let car = &snapshot.cars[0];
        result.exit_z = car.body.z;
        if car.body.z < 29000.0 && car.body.z > 24000.0 {
            let pitch = ((car.physics.pzy + 180.0).rem_euclid(360.0) - 180.0).abs();
            result.max_pitch = result.max_pitch.max(pitch);
            result.overturned |= car.physics.capsized || pitch >= 90.0;
            result.submerged |= (car.body.x + 11100.0).abs() < 500.0
                && (car.body.z - 26536.0).abs() < 200.0
                && car.body.y > 0.0;
        }
        if car.body.z < 22536.0 {
            break;
        }
    }
    result
}

#[test]
#[ignore = "reproduce intermittent table-ramp failures in the actual stage-2 layout"]
fn report_stage_2_table_ramp() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let track = Track::parse_stage(include_str!("../../../../../assets/stages/2.txt"), |id| {
        let name = crate::catalog::OBJECT_NAMES[id - 10];
        let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
        Ok(Arc::new(
            crate::model::Model::parse_object(&source).unwrap(),
        ))
    })
    .unwrap();
    for slot in 0..16 {
        let name = crate::catalog::CAR_NAMES[slot];
        let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
        let car =
            Arc::new(CarDefinition::from_rad(&source, crate::car::BUILTIN_SPECS[slot]).unwrap());
        for hz in [21, 120] {
            let definition = RaceDefinition::new(track.clone(), vec![car.clone()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            for x in [-300.0, 0.0, 300.0] {
                for phase in (0..282).step_by(47) {
                    for yaw in [177.0, 180.0, 183.0] {
                        let result = stage_two_entry(&definition, x, phase as f32, yaw, false);
                        if result.overturned || result.submerged || result.exit_z >= 22536.0 {
                            let reference =
                                stage_two_entry(&definition, x, phase as f32, yaw, true);
                            println!(
                                "STAGE2 car={name} hz={hz} x={x} phase={phase} yaw={yaw} {result:?}; source {reference:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
