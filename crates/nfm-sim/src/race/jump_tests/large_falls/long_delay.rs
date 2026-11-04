//! Search beyond the first upward sample: a small early rebound must not hide
//! a later kick. Flat terrain excludes accidentally reaching the practice ramp.
use super::*;
mod display_layers;
mod handoff;
mod native_phase;
mod rotation;

#[derive(Clone, Copy, Debug)]
struct Case {
    mesh: bool,
    roll: f32,
    pitch: f32,
    descent: f32,
    spread: f32,
    buttons: u8,
    gap: f32,
}

fn seed(base: &Snapshot, case: Case) -> Snapshot {
    let mut start = base.clone();
    let c = &mut start.cars[0];
    if !case.mesh {
        c.body.polygons = Arc::from([]);
    }
    c.body.x = 0.0;
    c.body.y = 0.0;
    c.body.z = 0.0;
    c.body.xz = 0.0;
    c.body.xy = case.roll;
    c.body.zy = case.pitch;
    c.physics.pxy = case.roll;
    c.physics.pzy = case.pitch;
    c.physics.speed = 240.0;
    c.physics.power = 98.0;
    c.physics.scx.fill(0.0);
    c.physics.scz.fill(240.0);
    c.physics.scy = [
        case.descent - case.spread,
        case.descent - case.spread,
        case.descent + case.spread,
        case.descent + case.spread,
    ];
    c.physics.mtouch = false;
    c.physics.wtouch = false;
    let points = contact_trace::capture(|| {
        contact_trace::record("seed", &c.physics, &c.body, c.body.geometry.grat, None);
    });
    let low = points[0].points[1]
        .into_iter()
        .fold(f32::NEG_INFINITY, f32::max);
    c.body.y = (250.0 - low - case.gap).floor();
    start
}

#[derive(Clone, Copy)]
struct Frame {
    tick: u32,
    height: f32,
    rise: f32,
    velocity: [f32; 4],
    roll: f32,
    pitch: f32,
    contact: bool,
    settled: bool,
    mode: i32,
    damage: i32,
}

struct LandingHistory {
    frames: Vec<Frame>,
    contact: u32,
    substantial_rise: Option<u32>,
    first_rise: Option<u32>,
    reflected: Option<u32>,
    paused_rise: Option<u32>,
    longest_quiet: u32,
}

fn run(sim: &mut Simulation, start: &Snapshot, buttons: u8, source: bool) -> LandingHistory {
    let hz = sim.tick_hz();
    sim.restore(start);
    let mut frames = Vec::new();
    let mut contact = None;
    let mut minimum = f32::INFINITY;
    let mut substantial_rise = None;
    let mut first_rise = None;
    let mut pending = start.cars[0].physics.scy.map(|v| v > 0.0);
    let mut reflected = None;
    let mut previous = 250.0 - start.cars[0].body.y;
    let mut quiet = 0;
    let mut longest_quiet = 0;
    let mut armed = None;
    let mut paused_rise = None;
    for tick in 1..=hz * 3 {
        let input = Input::from_bits(buttons).unwrap();
        if source {
            sim.step_legacy_reference([input]);
        } else {
            sim.step([input]);
        }
        let snapshot = sim.snapshot();
        let c = &snapshot.cars[0];
        let height = 250.0 - c.body.y;
        let rise = height - previous;
        if c.physics.wtouch {
            contact.get_or_insert(tick);
        }
        if contact.is_some() {
            if rise > 0.01 {
                first_rise.get_or_insert(tick);
            }
            for (active, v) in pending.iter_mut().zip(c.physics.scy) {
                if v < 0.0 {
                    *active = false;
                }
            }
            if !pending.contains(&true) {
                reflected.get_or_insert(tick);
            }
            minimum = minimum.min(height);
            if height - minimum >= 20.0 && substantial_rise.is_none() {
                substantial_rise = Some(tick);
            }
            let flat = [c.body.xy, c.body.zy]
                .into_iter()
                .all(|a| ((a + 180.0).rem_euclid(360.0) - 180.0).abs() < 30.0);
            if (-150.0..=150.0).contains(&height) && flat && rise.abs() * (hz as f32) < 100.0 {
                quiet += 1;
                longest_quiet = longest_quiet.max(quiet);
                if quiet >= hz.div_ceil(10) {
                    armed = Some((tick, height));
                }
            } else {
                quiet = 0;
            }
            if let Some((since, level)) = armed
                && tick - since <= hz
                && height - level >= 20.0
                && paused_rise.is_none()
            {
                paused_rise = Some(tick);
            }
        }
        frames.push(Frame {
            tick,
            height,
            rise,
            velocity: c.physics.scy,
            roll: c.physics.pxy,
            pitch: c.physics.pzy,
            contact: c.physics.wtouch,
            settled: c.physics.mtouch,
            mode: c.physics.loop_state,
            damage: c.physics.hitmag,
        });
        previous = height;
    }
    LandingHistory {
        frames,
        contact: contact.unwrap_or(0),
        substantial_rise,
        first_rise,
        reflected,
        paused_rise,
        longest_quiet,
    }
}

#[test]
#[ignore = "search long large-fall delays and post-settle rises; bounded summary and top traces under /tmp"]
fn report_long_delayed_rebounds() {
    let car = Arc::new(
        CarDefinition::from_rad(
            include_str!("../../../../../../assets/models/2000tornados.rad"),
            crate::car::BUILTIN_SPECS[0],
        )
        .unwrap(),
    );
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![car],
        0,
    )
    .unwrap()
    .with_tick_hz(120)
    .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let base = sim.snapshot();
    let mut summary = String::from(
        "mesh,roll,pitch,descent,spread,buttons,gap,contact_tick,first_rise_tick,last_initial_reflection_tick,first_20cm_rise_tick,paused_rise_tick,longest_quiet_ticks\n",
    );
    let mut best = Vec::new();
    for mesh in [false, true] {
        for (roll, pitch) in [
            (0.0, 0.0),
            (0.0, 25.0),
            (25.0, 0.0),
            (40.0, 25.0),
            (25.0, 40.0),
            (55.0, 25.0),
            (25.0, 55.0),
            (65.0, 20.0),
            (20.0, 65.0),
            (80.0, 0.0),
            (0.0, 80.0),
        ] {
            for descent in [80.0, 125.0, 220.0, 350.0] {
                for spread in [0.0, 30.0, 100.0] {
                    for buttons in [
                        0,
                        Input::HANDBRAKE | Input::DOWN,
                        Input::HANDBRAKE | Input::UP | Input::DOWN,
                    ] {
                        for gap in [6.0, 75.0] {
                            let case = Case {
                                mesh,
                                roll,
                                pitch,
                                descent,
                                spread,
                                buttons,
                                gap,
                            };
                            let result = run(&mut sim, &seed(&base, case), case.buttons, false);
                            let delay = result.reflected.map_or(0, |t| t - result.contact);
                            // Retain the prompt-rebound controls too; keeping only
                            // delayed cases would hide what changes the outcome.
                            writeln!(summary,"{mesh},{roll},{pitch},{descent},{spread},{buttons},{gap},{},{:?},{:?},{:?},{:?},{}",result.contact,result.first_rise,result.reflected,result.substantial_rise,result.paused_rise,result.longest_quiet).unwrap();
                            if delay >= 24 || result.paused_rise.is_some() {
                                best.push((result.paused_rise.is_some(), delay, case, result));
                                best.sort_by_key(|r| std::cmp::Reverse((r.0, r.1)));
                                best.truncate(6);
                            }
                        }
                    }
                }
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-long-rebound-search.csv"),
        summary,
    )
    .unwrap();
    for (i, (_, delay, case, result)) in best.into_iter().enumerate() {
        write_report(i, delay, case, result);
    }
}

fn write_report(i: usize, delay: u32, case: Case, result: LandingHistory) {
    println!(
        "LONG_REBOUND rank={i} delay_ms={} first_rise={:?} last_initial_reflection={:?} pause={:?} quiet_ticks={} case={case:?}",
        f64::from(delay) * 1000.0 / 120.0,
        result.first_rise,
        result.reflected,
        result.paused_rise,
        result.longest_quiet
    );
    let mut csv =
        String::from("tick,height,rise,vy0,vy1,vy2,vy3,roll,pitch,contact,settled,mode,damage\n");
    for f in result.frames {
        writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            f.tick,
            f.height,
            f.rise,
            f.velocity[0],
            f.velocity[1],
            f.velocity[2],
            f.velocity[3],
            f.roll,
            f.pitch,
            f.contact,
            f.settled,
            f.mode,
            f.damage
        )
        .unwrap();
    }
    fs::write(
        std::env::temp_dir().join(format!("nfm-long-rebound-{i}.csv")),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "compare multi-contact rebound histories and every solver phase; CSVs under /tmp"]
fn report_long_rebound_phases() {
    rotation::report();
}

#[test]
fn uneven_wheel_large_fall_matches_native_java_before_comparing_rates() {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
    .with_tick_hz(21)
    .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let initial = seed(
        &sim.snapshot(),
        Case {
            mesh: false,
            roll: 20.0,
            pitch: 65.0,
            descent: 125.0,
            spread: 30.0,
            buttons: 0,
            gap: 75.0,
        },
    );
    sim.restore(&initial);
    let samples = contact_trace::capture(|| {
        for _ in 0..21 {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            sim.step_legacy_reference([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let c = &snapshot.cars[0];
            contact_trace::record("final", &c.physics, &c.body, c.body.geometry.grat, None);
        }
    });
    contact_trace::assert_java_phases(
        include_str!("../../../../tests/fixtures/landing_long_rebound_steps.csv"),
        &samples,
    );
    let finals = samples
        .iter()
        .filter(|s| s.stage == "final")
        .collect::<Vec<_>>();
    assert!(finals[1].velocity[0] > 0.0);
    assert!(finals[1].velocity[1..].iter().all(|v| *v < 0.0));
    assert!(finals[2].velocity.iter().all(|v| *v < 0.0));
    assert!(finals[2].origin[1] < finals[1].origin[1]);
}

#[test]
fn retained_contacts_reflect_floor_channels_only_at_actual_predicted_contact() {
    // Different heights/orientations exercise both immediate and late-corner
    // responses. Endpoint bounce height is deliberately not a correctness test.
    for hz in [21, 120, 240] {
        for (roll, pitch, gap, spread) in [
            (0.0, 55.0, 6.0, 0.0),
            (20.0, 65.0, 75.0, 30.0),
            (20.0, 65.0, 2000.0, 30.0),
        ] {
            let mut sim = rotation::simulation_with_contacts(
                hz,
                true,
                true,
                true,
                Case {
                    mesh: true,
                    roll,
                    pitch,
                    gap,
                    spread,
                    descent: 125.0,
                    buttons: 0,
                },
            );
            let mut impacts = 0;
            for _ in 0..hz * 3 {
                let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
                let collision = phase("collision");
                let projected = phase("projected");
                let start = phase("probe_start");
                for wheel in 0..4 {
                    if collision.velocity[wheel] > 0.0 && projected.velocity[wheel] < 0.0 {
                        impacts += 1;
                        assert!(collision.points[1][wheel] > 245.0);
                        assert!(collision.points[1][wheel] > start.points[1][wheel]);
                    }
                }
                assert!(sim.snapshot().cars[0].body.y.is_finite());
            }
            assert!(impacts > 0, "scenario must exercise a real impact");
        }
    }
}

#[test]
fn retained_contact_prediction_rejects_the_saved_airborne_late_wheel_impulse() {
    let case = Case {
        mesh: true,
        roll: 20.0,
        pitch: 65.0,
        gap: 2000.0,
        spread: 30.0,
        descent: 125.0,
        buttons: 0,
    };
    let mut baseline = rotation::simulation(120, true, true, case);
    for _ in 0..134 {
        baseline.step([Input::NEUTRAL]);
    }
    let saved = baseline.snapshot();
    let mut retained = rotation::simulation_with_contacts(120, true, true, true, case);
    retained.restore(&saved);
    assert_eq!(retained.snapshot(), saved);
    let old = contact_trace::capture(|| baseline.step([Input::NEUTRAL]));
    let new = contact_trace::capture(|| retained.step([Input::NEUTRAL]));
    let sample = |phases: &[contact_trace::Sample], stage: &str| {
        phases.iter().find(|p| p.stage == stage).unwrap().clone()
    };
    let old_in = sample(&old, "collision");
    let old_out = sample(&old, "projected");
    let new_in = sample(&new, "collision");
    let new_out = sample(&new, "projected");
    assert!(old_in.velocity[0] > 0.0 && old_out.velocity[0] < 0.0);
    assert!(old_in.points[1][0] > 245.0);
    assert!(
        new_in.points[1][0] < 240.0,
        "retained anchor is clear of the floor"
    );
    assert_eq!(
        new_in.velocity[0], new_out.velocity[0],
        "an airborne anchor must not receive the floor impulse"
    );
}
