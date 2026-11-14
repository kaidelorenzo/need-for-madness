//! Follow the approach to a low-rate touchdown alarm, not just its final turn.
use super::*;
use crate::legacy_physics::{WheelRotation, contact_trace};
use std::fmt::Write;

fn definition(hz: u32, rotation: WheelRotation) -> RaceDefinition {
    RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_wheel_rotation(rotation)
}

fn observed_step(
    sim: &mut Simulation,
) -> (
    Vec<contact_trace::Sample>,
    Vec<contact_trace::AlignmentSample>,
) {
    let mut phases = Vec::new();
    let pairs = contact_trace::capture_alignment(|| {
        phases = contact_trace::capture(|| sim.step([Input::from_bits(Input::UP).unwrap()]));
    });
    (phases, pairs)
}

fn write_observation(
    phases_csv: &mut String,
    pairs_csv: &mut String,
    mode: &str,
    tick: u32,
    phases: &[contact_trace::Sample],
    pairs: &[contact_trace::AlignmentSample],
) {
    for p in phases {
        writeln!(
            phases_csv,
            "{mode},{}",
            p.row(usize::try_from(tick).unwrap())
        )
        .unwrap();
    }
    for a in pairs {
        writeln!(
            pairs_csv,
            "{tick},{mode},{},{}-{},{},{},{},{},{},{}",
            a.axis,
            a.pair[0],
            a.pair[1],
            a.free_shortening,
            a.combined_shortening,
            a.free,
            a.contact,
            a.stretch,
            a.applied
        )
        .unwrap();
    }
}

#[test]
#[ignore = "whole-track physical/visual timelines and identical-state pair/phase comparisons"]
fn report_stage_26_touchdown_approach() {
    let mut timeline = String::from(
        "hz,mode,tick,x,y,z,pitch,visual_pitch,v0,v2,mean_v,contact,full,capsized,turn\n",
    );
    let mut phases_csv = format!("mode,{}\n", contact_trace::HEADER);
    let mut pairs_csv =
        String::from("tick,mode,axis,pair,free_q,combined_q,free,contact,stretch,applied\n");
    for hz in [20, 21, 60, 120, 240] {
        for rotation in [
            WheelRotation::Compression,
            WheelRotation::CompressionWithStretch,
        ] {
            let def = definition(hz, rotation);
            let mut sim = Simulation::from_definition(&def);
            let mut control = Simulation::from_definition(
                &def.clone().with_wheel_rotation(WheelRotation::Compression),
            );
            let mode = if rotation == WheelRotation::Compression {
                "compression"
            } else {
                "stretch"
            };
            let mut largest = (0.0_f32, 0, 0.0, 0.0);
            let mut first_air = None;
            let mut first_steep = None;
            for tick in 1..=hz * 15 {
                let before = sim.snapshot();
                let (phases, pairs) = observed_step(&mut sim);
                let after = sim.snapshot();
                let c = &after.cars[0];
                let turn =
                    (c.physics.pzy - before.cars[0].physics.pzy + 180.0).rem_euclid(360.0) - 180.0;
                if turn.abs() > largest.0 {
                    largest = (turn.abs(), tick, before.cars[0].physics.pzy, c.physics.pzy);
                }
                if !c.physics.wtouch {
                    first_air.get_or_insert(tick);
                }
                if ((c.physics.pzy + 180.0).rem_euclid(360.0) - 180.0).abs() > 75.0 {
                    first_steep.get_or_insert(tick);
                }
                let mean = c.physics.scy.into_iter().sum::<f32>() / 4.0;
                writeln!(
                    timeline,
                    "{hz},{mode},{tick},{},{},{},{},{},{},{},{mean},{},{},{},{turn}",
                    c.body.x,
                    c.body.y,
                    c.body.z,
                    c.physics.pzy,
                    c.body.zy,
                    c.physics.scy[0],
                    c.physics.scy[2],
                    c.physics.wtouch,
                    c.physics.mtouch,
                    c.physics.capsized
                )
                .unwrap();
                if hz == 20 && rotation == WheelRotation::CompressionWithStretch {
                    write_observation(
                        &mut phases_csv,
                        &mut pairs_csv,
                        "stretch",
                        tick,
                        &phases,
                        &pairs,
                    );
                    control.restore(&before);
                    let (control_phases, control_pairs) = observed_step(&mut control);
                    write_observation(
                        &mut phases_csv,
                        &mut pairs_csv,
                        "same-state-compression",
                        tick,
                        &control_phases,
                        &control_pairs,
                    );
                }
            }
            println!(
                "APPROACH hz={hz} mode={mode} first_air={first_air:?} first_steep={first_steep:?} largest={largest:?}"
            );
        }
    }
    for (name, csv) in [
        ("timeline", timeline),
        ("phases", phases_csv),
        ("pairs", pairs_csv),
    ] {
        std::fs::write(
            std::env::temp_dir().join(format!("nfm-stage26-approach-{name}.csv")),
            csv,
        )
        .unwrap();
    }
}

#[test]
fn recorded_second_ramp_approach_is_identical_after_sharing_the_flat_road_state() {
    let def = definition(20, WheelRotation::CompressionWithStretch);
    let mut stretch = Simulation::from_definition(&def);
    let throttle = Input::from_bits(Input::UP).unwrap();
    for _ in 0..70 {
        stretch.step([throttle]);
    }
    let saved = stretch.snapshot();
    assert!(saved.cars[0].physics.wtouch);
    let mut compression =
        Simulation::from_definition(&def.clone().with_wheel_rotation(WheelRotation::Compression));
    compression.restore(&saved);
    // This recorded approach has no additional stretch turn through takeoff.
    // It is an observation about this shared state, not every ramp approach.
    for _ in 70..141 {
        stretch.step([throttle]);
        compression.step([throttle]);
        assert_eq!(stretch.snapshot().digest(), compression.snapshot().digest());
    }
    let start = stretch.snapshot();
    assert!(!start.cars[0].physics.wtouch);
    let mut samples = Vec::new();
    let pairs = contact_trace::capture_alignment(|| {
        samples = contact_trace::capture(|| stretch.step([throttle]));
    });
    compression.step([throttle]);
    let free = samples.iter().find(|s| s.stage == "free").unwrap();
    let projected = samples.iter().find(|s| s.stage == "projected").unwrap();
    assert_eq!(free.points, projected.points);
    let a = stretch.snapshot();
    let b = compression.snapshot();
    assert_eq!(a.cars[0].physics.scy, b.cars[0].physics.scy);
    assert_eq!(a.cars[0].physics.scx, b.cars[0].physics.scx);
    assert_eq!(a.cars[0].physics.scz, b.cars[0].physics.scz);
    let pitch = pairs
        .iter()
        .filter(|p| p.axis == 0)
        .max_by(|a, b| a.applied.abs().total_cmp(&b.applied.abs()))
        .unwrap();
    assert!(pitch.free_shortening < 0.0 && pitch.stretch < 0.0);
    let added = a.cars[0].physics.pzy - b.cars[0].physics.pzy;
    assert!((f64::from(added) - pitch.stretch).abs() < 0.00001);
}

#[test]
fn near_vertical_grouped_touchdown_matches_unmodified_java_through_the_turn_and_snap() {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap();
    let mut sim = Simulation::from_definition(&def);
    let mut start = sim.snapshot();
    let car = &mut start.cars[0];
    car.body.polygons = Arc::from([]);
    car.body.x = 0.0;
    car.body.y = 0.0;
    car.body.z = 0.0;
    car.body.zy = -91.0;
    car.physics.pzy = -91.0;
    car.physics.power = 98.0;
    car.physics.speed = 210.0;
    car.physics.scz.fill(210.0);
    car.physics.scy = [276.5, 276.5, 267.5, 267.5];
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    let points = contact_trace::rigid_points(&car.physics, &car.body, car.body.geometry.grat);
    let lowest = points[1].into_iter().fold(f32::NEG_INFINITY, f32::max);
    car.body.y = (250.0 - lowest - 37.0).floor();
    sim.restore(&start);
    let external_sample = |sim: &Simulation, stage| {
        let state = sim.snapshot();
        let c = &state.cars[0];
        let support = if c.physics.capsized {
            TORNADO.flipy + c.physics.squash
        } else {
            c.body.geometry.grat
        };
        contact_trace::capture(|| contact_trace::record(stage, &c.physics, &c.body, support, None))
            .remove(0)
    };
    let mut samples = Vec::new();
    for _ in 0..4 {
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .power = 98.0;
        // Java's runner samples entry outside drive. Rust's internal entry
        // follows capsized classification, which can switch the support offset.
        // Observe the same external boundary for this upside-down fixture.
        let entry = external_sample(&sim, "entry");
        let mut step = contact_trace::capture(|| {
            sim.step_legacy_reference([Input::from_bits(Input::UP).unwrap()]);
        });
        assert_eq!(step[0].stage, "entry");
        step[0] = entry;
        samples.extend(step);
        samples.push(external_sample(&sim, "final"));
    }
    contact_trace::assert_java_phases(
        include_str!("../../../../tests/fixtures/landing_vertical_touchdown_steps.csv"),
        &samples,
    );
    let first = |name| samples.iter().find(|s| s.stage == name).unwrap();
    assert_eq!(first("projected").points[1], [250.0; 4]);
    assert_eq!(first("projected").pose[1], -91.0);
    assert_eq!(first("aligned").pose[1], -179.0);
    assert_eq!(first("reconstructed").pose[1], 180.0);
    assert!(first("projected").velocity.iter().all(|v| *v < 0.0));
}

#[test]
#[ignore = "retime the identical pre-touchdown state; report contact grouping and physical/visual turns"]
fn report_stage_26_shared_touchdown() {
    let mut source =
        Simulation::from_definition(&definition(20, WheelRotation::CompressionWithStretch));
    let throttle = Input::from_bits(Input::UP).unwrap();
    for _ in 0..205 {
        source.step([throttle]);
    }
    let saved = source.snapshot();
    let mut csv = String::from(
        "hz,mode,first_contact_ms,all_channels_reflected_ms,max_physical_turn,max_visual_turn,max_pair_turn,final_pitch,final_visual_pitch\n",
    );
    for hz in [20, 21, 60, 120, 240] {
        for rotation in [
            WheelRotation::Compression,
            WheelRotation::CompressionWithStretch,
        ] {
            let mut sim = Simulation::from_definition(&definition(hz, rotation));
            sim.restore(&saved);
            assert_eq!(sim.snapshot().digest(), saved.digest());
            let mut reflected = [false; 4];
            let (mut first, mut last) = (None, None);
            let (mut physical, mut visual, mut pair) = (0.0_f32, 0.0_f32, 0.0_f64);
            let mut before = saved.clone();
            for tick in 1..=hz.div_ceil(2) {
                let mut phases = Vec::new();
                let angles = contact_trace::capture_alignment(|| {
                    phases = contact_trace::capture(|| sim.step([throttle]));
                });
                let incoming = phases.iter().find(|s| s.stage == "collision").unwrap();
                let projected = phases.iter().find(|s| s.stage == "projected").unwrap();
                for (k, seen) in reflected.iter_mut().enumerate() {
                    if incoming.velocity[k] > 0.0 && projected.velocity[k] < 0.0 {
                        *seen = true;
                        first.get_or_insert(tick);
                    }
                }
                if reflected.iter().all(|s| *s) {
                    last.get_or_insert(tick);
                }
                let after = sim.snapshot();
                let turn = |a: f32, b: f32| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs();
                physical =
                    physical.max(turn(after.cars[0].physics.pzy, before.cars[0].physics.pzy));
                visual = visual.max(turn(after.cars[0].body.zy, before.cars[0].body.zy));
                for a in angles {
                    pair = pair.max(a.applied.abs());
                }
                before = after;
            }
            let ms = |tick: Option<u32>| {
                tick.map_or_else(String::new, |t| {
                    (f64::from(t) * 1000.0 / f64::from(hz)).to_string()
                })
            };
            writeln!(
                csv,
                "{hz},{rotation:?},{},{},{physical},{visual},{pair},{},{}",
                ms(first),
                ms(last),
                before.cars[0].physics.pzy,
                before.cars[0].body.zy
            )
            .unwrap();
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-stage26-shared-touchdown.csv"),
        csv,
    )
    .unwrap();
}
