//! Equal-state contact cases: the Rust source-step path supplies a pre-impact state; each
//! configured rate runs the real simulation from that state for the same time.
use super::{
    local::{run_tick_window, run_window, window_ticks},
    *,
};

const POSES: [(&str, f32, f32); 15] = [
    ("level", 0.0, 0.0),
    ("rear20", 0.0, 20.0),
    ("front20", 0.0, -20.0),
    ("rear45", 0.0, 45.0),
    ("rear60", 0.0, 60.0),
    ("side20", 20.0, 0.0),
    ("side60", 60.0, 0.0),
    ("combined", 40.0, 20.0),
    ("steep_combined", 75.0, 65.0),
    ("before_side", 89.9, 0.0),
    ("side", 90.0, 0.0),
    ("past_side", 90.1, 0.0),
    ("roof", 180.0, 0.0),
    ("roof_pitch", 180.0, 20.0),
    ("inverted_pitch", 0.0, 180.0),
];

#[test]
#[ignore = "per-phase response investigation; writes a CSV under the temporary directory"]
fn report_front_landing_response() {
    use crate::legacy_physics::contact_trace;
    use std::fmt::Write;
    let definition = definition().with_tick_hz(120).unwrap();
    let state = before_contact(&definition, 0.0, -20.0);
    let mut sim = Simulation::from_definition(&definition);
    sim.restore(&state);
    let mut report = String::from(contact_trace::HEADER);
    report.push('\n');
    for tick in 0..480 {
        for phase in contact_trace::capture(|| sim.step([Input::NEUTRAL])) {
            writeln!(report, "{}", phase.row(tick)).unwrap();
        }
    }
    let path = std::env::temp_dir().join("nfm-front-landing-response.csv");
    std::fs::write(&path, report).unwrap();
    println!("{}", path.display());
}

pub(super) fn definition() -> RaceDefinition {
    RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap()
}

pub(super) fn before_contact(definition: &RaceDefinition, roll: f32, pitch: f32) -> Snapshot {
    let mut simulation = Simulation::from_definition(definition);
    let entity = simulation.entities[0];
    {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        body.y = -800.0;
        body.xy = roll;
        body.zy = pitch;
    }
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.pxy = roll;
        physics.pzy = pitch;
        physics.scy = [80.0; 4];
        physics.mtouch = false;
        physics.wtouch = false;
    }
    for _ in 0..30 {
        let before = simulation.snapshot();
        simulation.step_legacy_reference([Input::NEUTRAL]);
        if simulation.snapshot().cars[0].physics.wtouch {
            assert!(!before.cars[0].physics.wtouch);
            return before;
        }
    }
    panic!("{roll}/{pitch} did not reach the ground");
}

pub(super) fn flat_angle(angle: f32) -> f32 {
    let angle = angle.rem_euclid(180.0);
    angle.min(180.0 - angle)
}

pub(super) fn flat_ground_wheel_heights(car: &CarSnapshot) -> [f32; 4] {
    use crate::legacy_physics::{cos, sin};
    let roll = car.physics.pxy;
    let pitch = car.physics.pzy;
    std::array::from_fn(|k| {
        let y = car.body.geometry.keyx[k] as f32 * sin(roll)
            + car.body.geometry.grat as f32 * cos(roll);
        car.body.y + y * cos(pitch) - car.body.geometry.keyz[k] as f32 * sin(pitch)
    })
}

#[test]
fn neutral_rear_first_landing_does_not_balance_on_one_axle() {
    let definition = definition().with_tick_hz(240).unwrap();
    let state = before_contact(&definition, 0.0, 45.0);
    let mut simulation = Simulation::from_definition(&definition);
    simulation.restore(&state);
    for _ in 0..240 * 4 {
        simulation.step([Input::NEUTRAL]);
    }
    let state = simulation.snapshot();
    let car = &state.cars[0];
    let heights = flat_ground_wheel_heights(car);
    assert!(
        heights.iter().all(|y| (250.0 - y).abs() < 5.0),
        "neutral landing left an axle hovering: heights={heights:?}, pitch={}, velocity={:?}",
        car.physics.pzy,
        car.physics.scy,
    );
}

#[test]
fn oblique_landings_bring_unsupported_wheels_down_across_tick_rates() {
    for (roll, pitch) in [
        (0.0, -20.0),
        (0.0, 20.0),
        (0.0, 45.0),
        (0.0, 60.0),
        (20.0, 0.0),
        (60.0, 0.0),
        (40.0, 20.0),
    ] {
        for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
            let definition = definition().with_tick_hz(hz).unwrap();
            let mut simulation = Simulation::from_definition(&definition);
            simulation.restore(&before_contact(&definition, roll, pitch));
            for _ in 0..hz * 4 {
                simulation.step([Input::NEUTRAL]);
            }
            for _ in 0..hz / 2 {
                simulation.step([Input::NEUTRAL]);
                let state = simulation.snapshot();
                let car = &state.cars[0];
                let heights = flat_ground_wheel_heights(car);
                assert!(
                    heights.iter().all(|y| (250.0 - y).abs() < 5.0),
                    "{roll}/{pitch} at {hz} Hz did not remain supported: {heights:?}",
                );
            }
        }
    }
}

#[test]
fn rear_first_landing_replays_through_ggrs() {
    for hz in [120, 240] {
        let definition = definition().with_tick_hz(hz).unwrap();
        let mut state = before_contact(&definition, 0.0, 45.0);
        // Start GGRS at frame zero with the physical pre-impact state.
        state.frame = 0;
        let mut reference = Simulation::from_definition(&definition);
        reference.restore(&state);
        let mut predicted = Simulation::from_definition(&definition);
        predicted.restore(&state);
        let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
        for tick in 0..hz * 4 {
            reference.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(
                reference.snapshot(),
                replay.snapshot(),
                "{hz} Hz tick {tick}"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}

#[test]
#[ignore = "per-tick contact investigation; not a cross-rate trajectory target"]
fn trace_rear_first_landing() {
    for hz in [21, 120, 240] {
        let definition = definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        simulation.restore(&before_contact(&definition, 0.0, 45.0));
        for tick in 0..hz * 4 {
            simulation.step([Input::NEUTRAL]);
            let state = simulation.snapshot();
            let car = &state.cars[0];
            if tick % (hz / 10).max(1) == 0 {
                println!(
                    "CONTACT hz={hz} tick={tick} pitch={:.3} full={} any={} clock={:.3} heights={:?} vy={:?}",
                    car.physics.pzy,
                    car.physics.mtouch,
                    car.physics.wtouch,
                    car.integration.ground_contact_time,
                    flat_ground_wheel_heights(car),
                    car.physics.scy,
                );
            }
        }
    }
}

#[test]
#[ignore = "trace actual contact-latch entry; distinguish adaptation causes from a prescribed tilted-rest state"]
fn report_partial_contact_latch() {
    use crate::legacy_physics::{Step, contact_trace};
    let base = definition();
    let state = before_contact(&base, 0.0, 45.0);
    for (mode, step) in [
        ("source", Step::SOURCE),
        (
            "experimental_native",
            Step::SOURCE.with_experimental_scaling(true),
        ),
        (
            "experimental21",
            Step::at(21).with_experimental_scaling(true),
        ),
        (
            "experimental120",
            Step::at(120).with_experimental_scaling(true),
        ),
        (
            "experimental240",
            Step::at(240).with_experimental_scaling(true),
        ),
        (
            "experimental240_fixed",
            Step::at(240)
                .with_experimental_scaling(true)
                .with_java_bug_fixes(true),
        ),
    ] {
        let mut sim = Simulation::from_definition(&base);
        sim.restore(&state);
        let mut time = 0.0;
        let mut entries = 0;
        let mut tick = 0;
        while time < 83.0 {
            let before = sim.snapshot();
            let a = &before.cars[0];
            let mut phases = Vec::new();
            let pairs = contact_trace::capture_alignment(|| {
                phases = contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], step));
            });
            let after = sim.snapshot();
            let b = &after.cars[0];
            time += step.authored_dt;
            if !a.physics.mtouch && b.physics.mtouch {
                entries += 1;
                if entries <= 4 {
                    let phase = |stage| phases.iter().find(|p| p.stage == stage).unwrap();
                    println!(
                        "LATCH mode={mode} tick={tick} time={time:.5} pitch={:.6}->{:.6} contact_time={:.6} heights={:?} free={:?} after_grip={:?} after_contact={:?} pairs={pairs:?}",
                        a.physics.pzy,
                        b.physics.pzy,
                        b.integration.ground_contact_time,
                        flat_ground_wheel_heights(b),
                        phase("free").velocity,
                        phase("collision").velocity,
                        phase("projected").velocity
                    );
                }
                if mode == "experimental240" && entries == 1 {
                    report_source_handoff(&base, &after);
                }
            }
            tick += 1;
        }
        let final_state = sim.snapshot();
        let car = &final_state.cars[0];
        println!(
            "FINAL mode={mode} entries={entries} pitch={:.6} heights={:?} velocity={:?}",
            car.physics.pzy,
            flat_ground_wheel_heights(car),
            car.physics.scy
        );
    }
}

fn report_source_handoff(base: &RaceDefinition, after: &Snapshot) {
    // Normalize integer-valued Java fields before handing this
    // naturally reached state to the ordinary source step.
    let mut handoff = (*after).clone();
    let car = &mut handoff.cars[0];
    for value in [
        &mut car.body.x,
        &mut car.body.y,
        &mut car.body.z,
        &mut car.body.xz,
        &mut car.body.xy,
        &mut car.body.zy,
        &mut car.physics.pxy,
        &mut car.physics.pzy,
    ] {
        *value = value.trunc();
    }
    println!(
        "JAVA_HANDOFF origin={:?} angles={:?} physical={:?} velocity={:?} skid={}",
        [car.body.x, car.body.y, car.body.z],
        [car.body.xz, car.body.xy, car.body.zy],
        [car.physics.pxy, car.physics.pzy],
        car.physics.scy,
        car.physics.skid
    );
    let mut source = Simulation::from_definition(base);
    source.restore(&handoff);
    for _ in 0..50 {
        source.step_legacy_reference([Input::NEUTRAL]);
    }
    let carried = source.snapshot();
    let car = &carried.cars[0];
    println!(
        "SOURCE_HANDOFF pitch={:.6} heights={:?} velocity={:?}",
        car.physics.pzy,
        flat_ground_wheel_heights(car),
        car.physics.scy
    );
}

#[test]
fn shared_state_landings_settle_across_tick_rates() {
    let definition = definition();
    for (name, roll, pitch) in POSES {
        let state = before_contact(&definition, roll, pitch);
        for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
            // About four seconds after the shared pre-impact state. This checks
            // settling, not agreement with the source's rebound trajectory.
            let actual = run_window(&definition, &state, 83, Some(hz), Input::NEUTRAL);
            let car = &actual.cars[0];
            assert!(
                car.physics.mtouch && car.physics.wtouch,
                "{name} at {hz} Hz did not settle"
            );
            // Settled wheel velocities must be smaller than one authored
            // gravity increment, not merely have a transient support flag.
            assert!(
                car.physics.scy.iter().all(|v| v.abs() < 7.0),
                "{name} at {hz} Hz is still bouncing: {:?}",
                car.physics.scy
            );
            assert!(
                flat_angle(car.physics.pxy) < 10.0 && flat_angle(car.physics.pzy) < 10.0,
                "{name} at {hz} Hz settled at {}/{}",
                car.physics.pxy,
                car.physics.pzy
            );
            assert!(
                [car.body.x, car.body.y, car.body.z, car.physics.speed]
                    .into_iter()
                    .chain(car.physics.scx)
                    .chain(car.physics.scy)
                    .chain(car.physics.scz)
                    .all(f32::is_finite),
                "{name} at {hz} Hz produced non-finite state"
            );
            // An endpoint can conceal repeated contact/release. Once settled,
            // a neutral car on a flat plane must remain supported and at rest
            // in height, including roof and near-edge starting orientations.
            let definition = definition.clone().with_tick_hz(hz).unwrap();
            let mut simulation = Simulation::from_definition(&definition);
            simulation.restore(&actual);
            for _ in 0..hz {
                simulation.step([Input::NEUTRAL]);
                let next = simulation.snapshot();
                let next = &next.cars[0];
                assert!(
                    next.physics.mtouch && next.physics.wtouch,
                    "{name} at {hz} Hz lost support after settling"
                );
                assert!(
                    (next.body.y - car.body.y).abs() < 1.0,
                    "{name} at {hz} Hz resumed vertical motion after settling: {} -> {}",
                    car.body.y,
                    next.body.y
                );
            }
        }
    }
}

#[test]
#[ignore = "nearest-whole-tick landing diagnostic; does not assert cross-rate parity"]
fn report_short_landing_rates() {
    let definition = definition();
    println!(
        "LANDING case updates hz target_ms actual_ms position_error wheel_velocity_rms_error pitch_error roll_error speed_error support_diff"
    );
    println!("LANDING_COARSE compares nearest whole ticks with configured 21 Hz");
    println!("LANDING_REFINEMENT compares nearest whole ticks at successive configured rates");
    for (name, roll, pitch) in POSES {
        let state = before_contact(&definition, roll, pitch);
        for updates in [1, 2, 4, 8] {
            let reference = run_tick_window(&definition, &state, updates, None, Input::NEUTRAL);
            let coarse = run_tick_window(&definition, &state, updates, Some(21), Input::NEUTRAL);
            let mut coarser = None;
            for hz in [21, 30, 60, 120, 240] {
                let actual =
                    run_tick_window(&definition, &state, updates, Some(hz), Input::NEUTRAL);
                let actual = &actual.cars[0];
                print_comparison("LANDING", name, updates, hz, actual, &reference.cars[0]);
                if hz != 21 {
                    print_comparison("LANDING_COARSE", name, updates, hz, actual, &coarse.cars[0]);
                }
                if let Some(coarser) = &coarser {
                    print_comparison("LANDING_REFINEMENT", name, updates, hz, actual, coarser);
                }
                coarser = Some(actual.clone());
            }
        }
    }
}

fn print_comparison(
    label: &str,
    name: &str,
    updates: u32,
    hz: u32,
    actual: &CarSnapshot,
    reference: &CarSnapshot,
) {
    let [position, velocity, pitch, speed] = super::local::errors(actual, reference);
    let roll =
        ((actual.physics.pxy - reference.physics.pxy + 180.0).rem_euclid(360.0) - 180.0).abs();
    assert!(
        [position, velocity, pitch, roll, speed]
            .into_iter()
            .all(f32::is_finite)
    );
    let support = actual.physics.mtouch != reference.physics.mtouch;
    println!(
        "{label} {name} {updates} {hz} {:.6} {:.6} {position:.6} {velocity:.6} {pitch:.6} {roll:.6} {speed:.6} {support}",
        f64::from(updates) * 1000.0 / f64::from(LEGACY_UPDATES_PER_SECOND),
        f64::from(window_ticks(updates, hz)) * 1000.0 / f64::from(hz)
    );
}

#[test]
#[ignore = "search long-running neutral landing motion for the alternating-wheel report"]
fn report_long_landing_motion() {
    let base = definition();
    for (name, roll, pitch) in POSES {
        let start = before_contact(&base, roll, pitch);
        for hz in [21, 120] {
            let def = base.clone().with_tick_hz(hz).unwrap();
            let mut sim = Simulation::from_definition(&def);
            sim.restore(&start);
            let mut midpoint = None;
            let mut max_vertical = 0.0_f32;
            for tick in 0..hz * 10 {
                sim.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                let c = &state.cars[0];
                if tick == hz * 5 {
                    midpoint = Some((c.body.x, c.body.y, c.body.z, c.physics.pxy, c.physics.pzy));
                }
                if tick >= hz * 5 {
                    max_vertical = max_vertical.max(
                        c.physics
                            .scy
                            .iter()
                            .copied()
                            .map(f32::abs)
                            .fold(0.0, f32::max),
                    );
                }
            }
            let state = sim.snapshot();
            let c = &state.cars[0];
            let start = midpoint.unwrap();
            println!(
                "SETTLE {name} hz={hz} dx={} dy={} dz={} roll={} pitch={} vy={max_vertical}",
                c.body.x - start.0,
                c.body.y - start.1,
                c.body.z - start.2,
                c.physics.pxy - start.3,
                c.physics.pzy - start.4
            );
        }
    }
}

#[test]
#[ignore = "search moving and sideways landings for repeated near-ground oscillation"]
fn report_moving_landing_oscillation() {
    let base = RaceDefinition::new(
        Track {
            trackers: Vec::new(),
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap();
    let mut reported = 0;
    for (name, roll, pitch) in POSES {
        for speed in [0.0_f32, 120.0, 240.0] {
            for slip in [0.0_f32, 60.0] {
                let mut start = before_contact(&base, roll, pitch);
                start.cars[0].physics.speed = speed;
                start.cars[0].physics.scz.fill(speed);
                start.cars[0].physics.scx.fill(slip);
                for (hz, source) in [(21, true), (21, false), (120, false)] {
                    let def = base.clone().with_tick_hz(hz).unwrap();
                    let mut sim = Simulation::from_definition(&def);
                    sim.restore(&start);
                    let mut vertical = 0.0_f32;
                    let mut rotation = 0.0_f32;
                    let mut previous = None;
                    let mut position = None;
                    for tick in 0..hz * 10 {
                        if source {
                            sim.step_legacy_reference([Input::NEUTRAL]);
                        } else {
                            sim.step([Input::NEUTRAL]);
                        }
                        if tick < hz * 5 {
                            continue;
                        }
                        let state = sim.snapshot();
                        let c = &state.cars[0];
                        vertical = vertical.max(
                            c.physics
                                .scy
                                .iter()
                                .copied()
                                .map(f32::abs)
                                .fold(0.0, f32::max),
                        );
                        let angle = [c.physics.pxy, c.physics.pzy];
                        if let Some(old) = previous {
                            rotation += angle
                                .into_iter()
                                .zip(old)
                                .map(|(a, b): (f32, f32)| {
                                    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
                                })
                                .sum::<f32>();
                        }
                        previous = Some(angle);
                        position.get_or_insert([c.body.x, c.body.y, c.body.z]);
                    }
                    let end = sim.snapshot();
                    let c = &end.cars[0];
                    let initial = position.unwrap();
                    let distance = (c.body.x - initial[0]).hypot(c.body.z - initial[2]);
                    if vertical > 7.0 || rotation > 20.0 {
                        reported += 1;
                        println!(
                            "OSCILLATE pose={name} speed={speed} slip={slip} hz={hz} source={source} vertical={vertical:.2} rotation={rotation:.2} distance={distance:.2} y={:.2}",
                            c.body.y
                        );
                    }
                }
            }
        }
    }
    println!("OSCILLATE cases_reported={reported}");
}

#[test]
#[ignore = "survey sustained driving inputs after uneven landings"]
fn report_driven_landing_oscillation() {
    let base = RaceDefinition::new(
        Track {
            trackers: Vec::new(),
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
    .with_tick_hz(120)
    .unwrap();
    for (name, roll, pitch) in POSES {
        for speed in [60.0_f32, 120.0, 240.0] {
            for (bits, twist) in [
                Input::UP,
                Input::UP | Input::LEFT,
                Input::UP | Input::RIGHT,
                Input::UP | Input::HANDBRAKE,
            ]
            .into_iter()
            .flat_map(|bits| [0.0_f32, 30.0, -30.0].map(|twist| (bits, twist)))
            {
                let mut start = before_contact(&base, roll, pitch);
                start.cars[0].physics.speed = speed;
                start.cars[0].physics.scz.fill(speed);
                for (wheel, velocity) in start.cars[0].physics.scy.iter_mut().enumerate() {
                    *velocity += if wheel < 2 { twist } else { -twist };
                }
                let mut sim = Simulation::from_definition(&base);
                sim.restore(&start);
                let input = Input::from_bits(bits).unwrap();
                let mut rotation = 0.0_f32;
                let mut vertical = 0.0_f32;
                let mut previous = None;
                for tick in 0..1200 {
                    sim.step([input]);
                    if tick < 600 {
                        continue;
                    }
                    let state = sim.snapshot();
                    let c = &state.cars[0];
                    vertical = vertical.max(
                        c.physics
                            .scy
                            .iter()
                            .copied()
                            .map(f32::abs)
                            .fold(0.0, f32::max),
                    );
                    let angle = [c.physics.pxy, c.physics.pzy];
                    if let Some(old) = previous {
                        rotation += angle
                            .into_iter()
                            .zip(old)
                            .map(|(a, b): (f32, f32)| {
                                ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
                            })
                            .sum::<f32>();
                    }
                    previous = Some(angle);
                }
                if rotation > 20.0 {
                    let end = sim.snapshot();
                    let car = &end.cars[0];
                    println!(
                        "DRIVEN_OSCILLATION pose={name} speed={speed} bits={bits} twist={twist} rotation={rotation:.2} vertical={vertical:.2} position={:?} angles={:?} wheel_y={:?}",
                        [car.body.x, car.body.y, car.body.z],
                        [car.physics.pxy, car.physics.pzy],
                        car.physics.scy
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "search horizontal-spin landings for sustained wheel-contact oscillation"]
fn report_yaw_spin_landing_oscillation() {
    let base = RaceDefinition::new(
        Track {
            trackers: Vec::new(),
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap();
    let mut cases = 0;
    for (name, roll, pitch) in POSES {
        for yaw_rate in [-30.0_f32, -10.0, 10.0, 30.0] {
            for wheel_spin in [-0.5_f32, 0.0, 0.5] {
                for history in [false, true] {
                    for hz in [21, 120] {
                        let def = base
                            .clone()
                            .with_tick_hz(hz)
                            .unwrap()
                            .with_contact_history(history);
                        let mut state = before_contact(&def, roll, pitch);
                        let car = &mut state.cars[0];
                        car.physics.fxz = yaw_rate;
                        car.physics.speed = 120.0;
                        for k in 0..4 {
                            car.physics.scx[k] = -(car.body.geometry.keyz[k] as f32) * wheel_spin;
                            car.physics.scz[k] =
                                120.0 + car.body.geometry.keyx[k] as f32 * wheel_spin;
                        }
                        let mut sim = Simulation::from_definition(&def);
                        sim.restore(&state);
                        let mut last: Option<f32> = None;
                        let mut yaw = 0.0_f32;
                        let mut wheel_ticks = 0;
                        let mut partial_ticks = 0;
                        let mut max_height = 0.0_f32;
                        for tick in 0..hz * 10 {
                            sim.step([Input::NEUTRAL]);
                            if tick < hz * 7 {
                                continue;
                            }
                            let current = sim.snapshot();
                            let c = &current.cars[0];
                            if let Some(old) = last {
                                yaw +=
                                    ((c.body.xz - old + 180.0_f32).rem_euclid(360.0) - 180.0).abs();
                            }
                            last = Some(c.body.xz);
                            wheel_ticks += u32::from(c.physics.scy.iter().any(|v| v.abs() > 3.0));
                            partial_ticks += u32::from(!c.physics.mtouch);
                            max_height = max_height.max((206.0 - c.body.y).abs());
                        }
                        cases += 1;
                        if yaw > 180.0 && wheel_ticks > hz && max_height < 500.0 {
                            let end = sim.snapshot();
                            let c = &end.cars[0];
                            println!(
                                "YAW_LANDING pose={name} yaw_rate={yaw_rate} wheel_spin={wheel_spin} history={history} hz={hz} yaw={yaw:.1} wheel_ticks={wheel_ticks} partial={partial_ticks} height={max_height:.1} angles={:?} wheels={:?}",
                                [c.physics.pxy, c.physics.pzy, c.body.xz],
                                c.physics.scy
                            );
                        }
                    }
                }
            }
        }
    }
    println!("YAW_SUMMARY cases={cases}");
}

#[test]
#[ignore = "trace the reproduced spinning-top contact cycle"]
fn trace_yaw_spin_contact_cycle() {
    let base = RaceDefinition::new(
        Track {
            trackers: Vec::new(),
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap();
    for history in [false, true] {
        let def = base
            .clone()
            .with_tick_hz(120)
            .unwrap()
            .with_contact_history(history);
        let mut state = before_contact(&def, 0.0, 20.0);
        let car = &mut state.cars[0];
        car.physics.fxz = -10.0;
        car.physics.speed = 120.0;
        for k in 0..4 {
            car.physics.scx[k] = -(car.body.geometry.keyz[k] as f32) * 0.5;
            car.physics.scz[k] = 120.0 + car.body.geometry.keyx[k] as f32 * 0.5;
        }
        let mut sim = Simulation::from_definition(&def);
        sim.restore(&state);
        for tick in 0..1200 {
            sim.step([Input::NEUTRAL]);
            if tick % 60 == 0 {
                let state = sim.snapshot();
                let car = &state.cars[0];
                println!(
                    "YAW_TRACE history={history} tick={tick} pos={:?} yaw={} pitch={} roll={} mt={} wt={} fxz={} speed={} xvel={:?} yvel={:?} zvel={:?} history={:?}",
                    [car.body.x, car.body.y, car.body.z],
                    car.body.xz,
                    car.physics.pzy,
                    car.physics.pxy,
                    car.physics.mtouch,
                    car.physics.wtouch,
                    car.physics.fxz,
                    car.physics.speed,
                    car.physics.scx,
                    car.physics.scy,
                    car.physics.scz,
                    car.integration.contact_history
                );
            }
        }
    }
}

#[test]
fn spinning_top_landing_settles_with_contact_history() {
    let base = RaceDefinition::new(
        Track {
            trackers: Vec::new(),
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap();
    for hz in [21, 120, 240] {
        let def = base
            .clone()
            .with_tick_hz(hz)
            .unwrap()
            .with_contact_history(true);
        let mut state = before_contact(&def, 0.0, 20.0);
        let car = &mut state.cars[0];
        car.physics.fxz = -10.0;
        car.physics.speed = 120.0;
        for k in 0..4 {
            car.physics.scx[k] = -(car.body.geometry.keyz[k] as f32) * 0.5;
            car.physics.scz[k] = 120.0 + car.body.geometry.keyx[k] as f32 * 0.5;
        }
        state.frame = 0;
        let mut sim = Simulation::from_definition(&def);
        sim.restore(&state);
        let mut replay_sim = Simulation::from_definition(&def);
        replay_sim.restore(&state);
        let mut replay = crate::rollback::SyncTest::new(replay_sim).unwrap();
        let mut late_yaw = 0.0;
        let mut previous: Option<f32> = None;
        for tick in 0..hz * 10 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot(), "{hz} Hz tick {tick}");
            let car = &sim.snapshot().cars[0];
            if tick >= hz * 7 {
                if let Some(old) = previous {
                    late_yaw += ((car.body.xz - old + 180.0).rem_euclid(360.0) - 180.0).abs();
                }
                previous = Some(car.body.xz);
            }
        }
        let final_state = sim.snapshot();
        assert!(
            final_state.cars[0].physics.mtouch,
            "{hz} Hz should regain four-wheel contact"
        );
        assert!(
            late_yaw < 30.0,
            "{hz} Hz keeps spinning after landing: {late_yaw}°"
        );
        assert!(replay.state.rollbacks > 0);
    }
}
