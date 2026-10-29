//! Actual authored ramps, approached straight without trick inputs.
use super::*;
mod contact_report;
mod feedback;
mod prediction;

fn ramp_track(id: usize) -> Track {
    parse_track(&format!("set({id},0,9000,0)\nchk(40,0,20000,0)"))
}

fn parse_track(source: &str) -> Track {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    Track::parse_stage(source, |id| {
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
    roll: f32,
    overturned: bool,
    backwards: bool,
    exit_z: f32,
    max_rotation_step: f64,
    self_rights: u32,
}

fn drive(definition: &RaceDefinition, speed: f32, phase: f32, x: f32, source: bool) -> Entry {
    drive_heading(definition, speed, phase, x, 0.0, source)
}

fn drive_heading(
    definition: &RaceDefinition,
    speed: f32,
    phase: f32,
    x: f32,
    yaw: f32,
    source: bool,
) -> Entry {
    drive_controlled(
        definition,
        speed,
        phase,
        x,
        yaw,
        source,
        EntryControls::default(),
    )
}

#[derive(Clone, Copy)]
struct EntryControls {
    trick: Option<(f32, f32)>,
    finish_z: f32,
}
impl Default for EntryControls {
    fn default() -> Self {
        Self {
            trick: None,
            finish_z: 14000.0,
        }
    }
}
fn approach_state(
    definition: &RaceDefinition,
    speed: f32,
    phase: f32,
    x: f32,
    yaw: f32,
) -> Simulation {
    let mut simulation = Simulation::from_definition(definition);
    let entity = simulation.entities[0];
    {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = x;
        body.xz = yaw;
        body.z = 5000.0 + phase;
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
    simulation
}

fn drive_controlled(
    definition: &RaceDefinition,
    speed: f32,
    phase: f32,
    x: f32,
    yaw: f32,
    source: bool,
    controls: EntryControls,
) -> Entry {
    let mut simulation = approach_state(definition, speed, phase, x, yaw);
    let mut result = Entry {
        pitch: 0.0,
        roll: 0.0,
        overturned: false,
        backwards: false,
        exit_z: 5000.0 + phase,
        max_rotation_step: 0.0,
        self_rights: 0,
    };
    let mut started = None;
    let mut previous_roll = 0.0;
    let mut previous_recovery_time = 0.0;
    let mut previous_rotation =
        orientation(simulation.snapshot().cars[0].continuous_world_angles());
    for tick in 0..definition.tick_hz() * 6 {
        let mut bits = Input::UP;
        if let Some((z, seconds)) = controls.trick {
            if result.exit_z >= z && started.is_none() {
                started = Some(tick);
            }
            if started.is_some_and(|start| {
                (tick - start) as f32 / (definition.tick_hz() as f32) < seconds
            }) {
                bits |= Input::HANDBRAKE;
            }
        }
        let input = [Input::from_bits(bits).unwrap()];
        if source {
            simulation.step_legacy_reference(input);
        } else {
            simulation.step(input);
        }
        let state = simulation.snapshot();
        let car = &state.cars[0];
        let rotation = orientation(car.continuous_world_angles());
        let dot = rotation
            .iter()
            .zip(previous_rotation)
            .map(|(a, b)| a * b)
            .sum::<f64>()
            .abs()
            .clamp(0.0, 1.0);
        let roll_change = (car.physics.pxy - previous_roll + 180.0).rem_euclid(360.0) - 180.0;
        let self_righted = previous_recovery_time > 0.0
            && car.integration.capsized_time == 0.0
            && roll_change.abs() > 150.0
            && car.physics.speed == 0.0;
        if self_righted {
            result.self_rights += 1;
        } else {
            result.max_rotation_step = result
                .max_rotation_step
                .max((2.0 * libm::acos(dot)).to_degrees());
        }
        previous_roll = car.physics.pxy;
        previous_recovery_time = car.integration.capsized_time;
        previous_rotation = rotation;
        let pitch = (car.physics.pzy + 180.0).rem_euclid(360.0) - 180.0;
        if car.body.z > 6500.0 && car.body.z < controls.finish_z {
            let roll = (car.physics.pxy + 180.0).rem_euclid(360.0) - 180.0;
            result.roll = result.roll.max(roll.abs());
            result.pitch = result.pitch.max(pitch.abs());
            result.overturned |= car.physics.capsized || pitch.abs() >= 90.0 || roll.abs() >= 90.0;
            result.backwards |= car.body.z < result.exit_z;
        }
        result.exit_z = car.body.z;
        if result.exit_z > controls.finish_z {
            break;
        }
    }
    result
}

fn check_standard_and_table_ramps(mode: bool) {
    let mut failures = Vec::new();
    for id in [26, 28] {
        let track = ramp_track(id);
        for hz in [20, 21, 30, 60, 120, 144, 240] {
            let definition = RaceDefinition::new(track.clone(), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_experimental_scaling(mode)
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
fn standard_and_table_ramp_entries_remain_upright_and_clear_the_obstacle() {
    check_standard_and_table_ramps(false);
}
#[test]
fn experimental_standard_and_table_ramp_entries_remain_upright_and_clear_the_obstacle() {
    check_standard_and_table_ramps(true);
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
#[ignore = "compare launch impulses on the authored dirt ramp used by NFM 2 stage 1"]
fn report_dirt_ramp_launch() {
    for id in [26, 33, 34, 35] {
        for (layout, yaw) in [("isolated", 0.0), ("stage11", 0.0), ("stage11", 180.0)] {
            if layout == "stage11" && id != 33 && id != 35 {
                continue;
            }
            let track = if layout == "isolated" {
                ramp_track(id)
            } else {
                parse_track(include_str!("../../../../../assets/stages/11.txt"))
            };
            for speed in [150.0, 282.0] {
                for (mode, hz) in [
                    ("source", 21),
                    ("experimental", 21),
                    ("experimental", 120),
                    ("experimental", 240),
                ] {
                    let definition =
                        RaceDefinition::new(track.clone(), vec![CarDefinition::tornado()], 0)
                            .unwrap()
                            .with_tick_hz(hz)
                            .unwrap()
                            .with_experimental_scaling(true);
                    let mut sim = approach_state(&definition, speed, 0.0, 0.0, yaw);
                    if layout == "stage11" {
                        let mut body = sim.world.get_mut::<VehicleBody>(sim.entities[0]).unwrap();
                        body.x = if id == 33 { -4550.0 } else { -10220.0 };
                        let center = if id == 33 { 10000.0 } else { 17000.0 };
                        body.z = center + if yaw > 0.0 { 4000.0 } else { -4000.0 };
                    }
                    let mut height = 0.0_f32;
                    let mut upward = 0.0_f32;
                    for _ in 0..hz * 6 {
                        if mode == "source" {
                            sim.step_legacy_reference([Input::from_bits(Input::UP).unwrap()]);
                        } else {
                            sim.step([Input::from_bits(Input::UP).unwrap()]);
                        }
                        let state = sim.snapshot();
                        let car = &state.cars[0];
                        height = height.max(250.0 - car.body.y - car.body.geometry.grat as f32);
                        upward = upward.max(-car.physics.scy.iter().sum::<f32>() / 4.0);
                    }
                    println!(
                        "DIRT id={id} layout={layout} yaw={yaw} {mode} hz={hz} speed={speed} height_cm={height:.3} upward={upward:.3}"
                    );
                }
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

#[test]
#[ignore = "investigate intermittent ramp flips across cars and oblique approaches"]
fn report_oblique_ramp_entries() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let mut failures = 0;
    let mut high_rate_only = 0;
    let mut approaches = 0;
    let mut snaps = 0;
    let mut self_rights = 0;
    let mut max_rotation_step = 0.0_f64;
    for id in [26, 27, 28, 29, 32, 34, 35, 52] {
        let track = ramp_track(id);
        for slot in 0..16 {
            let name = crate::catalog::CAR_NAMES[slot];
            let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
            let car = Arc::new(
                CarDefinition::from_rad(&source, crate::car::BUILTIN_SPECS[slot]).unwrap(),
            );
            let definition = RaceDefinition::new(track.clone(), vec![car.clone()], 0)
                .unwrap()
                .with_tick_hz(120)
                .unwrap();
            let low = definition.clone().with_tick_hz(21).unwrap();
            for x in [-300.0, 0.0, 300.0] {
                for phase in [0.0, 47.0, 94.0, 141.0] {
                    for yaw in [-6.0, 0.0, 6.0] {
                        for speed in [0.0, 100.0, 200.0, car.spec().swits[2] as f32] {
                            approaches += 1;
                            let controls = EntryControls {
                                finish_z: 20000.0,
                                ..EntryControls::default()
                            };
                            let entry = drive_controlled(
                                &definition,
                                speed,
                                phase,
                                x,
                                yaw,
                                false,
                                controls,
                            );
                            self_rights += entry.self_rights;
                            max_rotation_step = max_rotation_step.max(entry.max_rotation_step);
                            if entry.max_rotation_step > 90.0 {
                                snaps += 1;
                                if snaps <= 8 {
                                    println!(
                                        "SNAP id={id} car={name} x={x} phase={phase} yaw={yaw} speed={speed} {entry:?}"
                                    );
                                }
                            }
                            if entry.overturned {
                                failures += 1;
                                let low_result =
                                    drive_controlled(&low, speed, phase, x, yaw, false, controls);
                                let original =
                                    drive_controlled(&low, speed, phase, x, yaw, true, controls);
                                if !low_result.overturned && !original.overturned {
                                    high_rate_only += 1;
                                    if high_rate_only <= 24 {
                                        println!(
                                            "HIGH_ONLY id={id} car={name} x={x} phase={phase} yaw={yaw} speed={speed} {entry:?}; low {low_result:?}; source {original:?}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "SUMMARY approaches={approaches} overturns={failures} high_rate_only={high_rate_only} snaps={snaps} self_rights={self_rights} max_rotation_step={max_rotation_step}"
    );
}

#[test]
#[ignore = "investigate trick-button transitions while entering and leaving ramps"]
fn report_ramp_trick_transitions() {
    for id in [26, 27, 28, 29, 32, 34, 35, 52] {
        let definition = RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(120)
            .unwrap();
        let low = definition.clone().with_tick_hz(21).unwrap();
        for speed in [100.0, 200.0, 282.0] {
            for trigger_z in (6500..11000).step_by(150) {
                let trick = EntryControls {
                    trick: Some((trigger_z as f32, 0.1)),
                    finish_z: 20000.0,
                };
                let entry = drive_controlled(&definition, speed, 0.0, 0.0, 0.0, false, trick);
                if entry.overturned {
                    let low_result = drive_controlled(&low, speed, 0.0, 0.0, 0.0, false, trick);
                    let original = drive_controlled(&low, speed, 0.0, 0.0, 0.0, true, trick);
                    println!(
                        "TRICK id={id} speed={speed} z={trigger_z} {entry:?}; low {low_result:?}; source {original:?}"
                    );
                }
            }
        }
    }
}

// The same Y-X-Z composition used by presentation, with sign-invariant quaternion
// distance so equivalent +/- quaternions and full angle wraps are not false snaps.
fn orientation([yaw, pitch, roll]: [f32; 3]) -> [f64; 4] {
    let (y, x, z) = (
        f64::from(yaw).to_radians() * 0.5,
        f64::from(pitch).to_radians() * 0.5,
        f64::from(roll).to_radians() * 0.5,
    );
    let (sy, cy, sx, cx, sz, cz) = (
        libm::sin(y),
        libm::cos(y),
        libm::sin(x),
        libm::cos(x),
        libm::sin(z),
        libm::cos(z),
    );
    [
        cy * sx * cz + sy * cx * sz,
        sy * cx * cz - cy * sx * sz,
        cy * cx * sz - sy * sx * cz,
        cy * cx * cz + sy * sx * sz,
    ]
}

#[test]
#[ignore = "bounded ramp rotation research: peak body/solver state window"]
fn trace_peak_experimental_ramp_rotation() {
    for hz in [21, 120, 240] {
        let definition = RaceDefinition::new(ramp_track(28), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_experimental_scaling(true);
        let mut sim = approach_state(&definition, 100.0, 70.0, 0.0, 0.0);
        let input = Input::from_bits(Input::UP).unwrap();
        let mut history = std::collections::VecDeque::new();
        let mut peak = 0.0_f64;
        let mut peak_window = String::new();
        for tick in 0..hz * 6 {
            let before = sim.snapshot();
            sim.step([input]);
            let after = sim.snapshot();
            let a = &before.cars[0];
            let b = &after.cars[0];
            let pa = orientation(a.continuous_world_angles());
            let pb = orientation(b.continuous_world_angles());
            let dot = pa
                .iter()
                .zip(pb)
                .map(|(x, y)| x * y)
                .sum::<f64>()
                .abs()
                .clamp(0.0, 1.0);
            let jump = (2.0 * libm::acos(dot)).to_degrees();
            let physical = (b.physics.pzy - a.physics.pzy + 180.0).rem_euclid(360.0) - 180.0;
            history.push_back(format!("RAMP_TICK hz={hz} tick={tick} z={:.2} y={:.2} body_pitch={:.3}->{:.3} solver_pitch={:.3}->{:.3} solver_roll={:.3}->{:.3} physical_delta={physical:.3} jump={jump:.3} support={}/{} speed={:.3} vy={:?}",
                b.body.z,b.body.y,a.body.zy,b.body.zy,a.physics.pzy,b.physics.pzy,a.physics.pxy,b.physics.pxy,
                b.physics.wtouch,b.physics.mtouch,b.physics.speed,b.physics.scy));
            if history.len() > 6 {
                history.pop_front();
            }
            let roll = (b.physics.pxy - a.physics.pxy + 180.0).rem_euclid(360.0) - 180.0;
            let scripted = a.integration.capsized_time > 0.0
                && b.integration.capsized_time == 0.0
                && roll.abs() > 150.0
                && b.physics.speed == 0.0;
            if jump > peak && !scripted {
                peak = jump;
                peak_window = history.iter().cloned().collect::<Vec<_>>().join("\n");
            }
            if b.body.z > 14_000.0 {
                break;
            }
        }
        println!("RAMP_PEAK hz={hz} body_jump={peak:.3}\n{peak_window}");
    }
}

#[test]
fn throttle_only_table_ramp_does_not_reproduce_the_saved_240_hz_flip() {
    let definition = RaceDefinition::new(ramp_track(28), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(240)
        .unwrap()
        .with_experimental_scaling(true);
    let entry = drive(&definition, 100.0, 70.0, 0.0, false);
    assert!(
        !entry.overturned && !entry.backwards && entry.exit_z > 14_000.0,
        "saved table-ramp case flipped or reversed: {entry:?}"
    );
    assert!(
        entry.max_rotation_step < 90.0,
        "saved abrupt rotation: {entry:?}"
    );
}
