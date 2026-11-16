//! Identical-state comparisons around an actual ramp entry.
use super::*;
use crate::legacy_physics::{WheelRotation, contact_trace};
use std::fmt::Write;

#[test]
#[ignore = "paired actual ramp-entry steps; full phase/angle CSVs under the temporary directory"]
fn report_stretch_ramp_entry() {
    let mut phase_csv = format!("mode,{}\n", contact_trace::HEADER);
    let mut csv = String::from(
        "hz,tick,mode,pair,axis,free_q,combined_q,free,contact,stretch,applied,before_pitch,after_pitch,before_z,after_z,v0,v2,free_y0,free_y2,projected_y0,projected_y2\n",
    );
    for hz in [20, 21, 60, 120, 240] {
        let base = RaceDefinition::new(ramp_track(26), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut actual = approach_state(&base, 100.0, 0.0, 0.0, 0.0);
        let mut control = Simulation::from_definition(
            &base.clone().with_wheel_rotation(WheelRotation::Compression),
        );
        let mut first = true;
        for tick in 1..=hz * 6 {
            let saved = actual.snapshot();
            for (mode, sim) in [("stretch", &mut actual), ("compression", &mut control)] {
                sim.restore(&saved);
                let mut phases = Vec::new();
                let angles = contact_trace::capture_alignment(|| {
                    phases =
                        contact_trace::capture(|| sim.step([Input::from_bits(Input::UP).unwrap()]));
                });
                if hz == 20 {
                    for p in &phases {
                        writeln!(
                            phase_csv,
                            "{mode},{}",
                            p.row(usize::try_from(tick).unwrap())
                        )
                        .unwrap();
                    }
                }
                let after = sim.snapshot();
                let find = |name| phases.iter().find(|p| p.stage == name).unwrap();
                let free = find("free");
                let projected = find("projected");
                for a in &angles {
                    writeln!(csv,"{hz},{tick},{mode},{}-{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                        a.pair[0],a.pair[1],a.axis,a.free_shortening,a.combined_shortening,a.free,a.contact,a.stretch,a.applied,
                        saved.cars[0].physics.pzy,after.cars[0].physics.pzy,saved.cars[0].body.z,after.cars[0].body.z,
                        projected.velocity[0],projected.velocity[2],free.points[1][0],free.points[1][2],projected.points[1][0],projected.points[1][2]).unwrap();
                }
                if mode == "stretch" && hz == 20 {
                    let change = after.cars[0].physics.pzy - saved.cars[0].physics.pzy;
                    let extension = angles.iter().any(|a| a.stretch.abs() > 0.01);
                    if (extension && first) || change.abs() > 8.0 {
                        println!(
                            "ENTRY tick={tick} z={} pitch={} -> {} contact={} v={:?} angles={angles:?}",
                            saved.cars[0].body.z,
                            saved.cars[0].physics.pzy,
                            after.cars[0].physics.pzy,
                            after.cars[0].physics.wtouch,
                            projected.velocity
                        );
                        first = false;
                    }
                }
            }
            if actual.snapshot().cars[0].body.z > 14_000.0 {
                break;
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-stretch-ramp-entry-phases.csv"),
        phase_csv,
    )
    .unwrap();
    std::fs::write(std::env::temp_dir().join("nfm-stretch-ramp-entry.csv"), csv).unwrap();
}

#[test]
#[ignore = "isolate Nimi's stage-26 20-Hz rotation alarm from the same saved tick"]
fn report_stretch_nimi_alarm() {
    let car = Arc::new(
        CarDefinition::from_rad(
            include_str!("../../../../../../assets/models/nimi.rad"),
            crate::car::BUILTIN_SPECS[4],
        )
        .unwrap(),
    );
    let definition = RaceDefinition::new(stage_26(), vec![car], 0)
        .unwrap()
        .with_tick_hz(20)
        .unwrap()
        .with_experimental_scaling(false);
    let mut actual = Simulation::from_definition(&definition);
    for tick in 1..=300 {
        let saved = actual.snapshot();
        actual.step([Input::from_bits(Input::UP).unwrap()]);
        if (actual.snapshot().cars[0].physics.pzy - saved.cars[0].physics.pzy).abs() < 80.0 {
            continue;
        }
        println!(
            "NIMI tick={tick} before z={} pitch={} v={:?}",
            saved.cars[0].body.z, saved.cars[0].physics.pzy, saved.cars[0].physics.scy
        );
        let mut csv = format!("mode,{}\n", contact_trace::HEADER);
        for rotation in [
            WheelRotation::Compression,
            WheelRotation::CompressionWithStretch,
        ] {
            let mut sim =
                Simulation::from_definition(&definition.clone().with_wheel_rotation(rotation));
            sim.restore(&saved);
            let phases =
                contact_trace::capture(|| sim.step([Input::from_bits(Input::UP).unwrap()]));
            for p in phases {
                writeln!(
                    csv,
                    "{rotation:?},{}",
                    p.row(usize::try_from(tick).unwrap())
                )
                .unwrap();
            }
            println!(
                "NIMI {rotation:?} pitch={}",
                sim.snapshot().cars[0].physics.pzy
            );
        }
        std::fs::write(std::env::temp_dir().join("nfm-stretch-nimi-alarm.csv"), csv).unwrap();
        return;
    }
    println!("NIMI no abrupt pitch step in the observation window");
}

#[test]
fn a_ramp_projection_cannot_leave_an_opposed_free_stretch_turn() {
    let definition = RaceDefinition::new(ramp_track(26), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(20)
        .unwrap();
    let mut sim = approach_state(&definition, 100.0, 0.0, 0.0, 0.0);
    for _ in 0..24 {
        sim.step([Input::from_bits(Input::UP).unwrap()]);
    }
    let saved = sim.snapshot();
    let samples = contact_trace::capture(|| sim.step([Input::from_bits(Input::UP).unwrap()]));
    let phase = |name| samples.iter().find(|s| s.stage == name).unwrap();
    let start = phase("probe_start");
    let pitch_motion = |target: &contact_trace::Sample| {
        let edge = |sample: &contact_trace::Sample| sample.points.map(|a| a[2] - a[0]);
        let r = edge(start);
        let p = edge(target);
        // Heading and roll are zero: pitch axis is world X.
        (p[1] - r[1]) * -r[2] + (p[2] - r[2]) * r[1]
    };
    assert!(pitch_motion(phase("free")) > 0.0);
    assert!(pitch_motion(phase("projected")) < 0.0);
    let turn = sim.snapshot().cars[0].physics.pzy - saved.cars[0].physics.pzy;
    assert!(
        turn <= 0.0,
        "contact removed the nose-up travel, but the body still turned up by {turn} degrees"
    );
}

#[test]
fn constrained_stretch_ramp_contact_replays_from_the_saved_approach() {
    for hz in [20, 21, 120, 240] {
        let definition = RaceDefinition::new(ramp_track(26), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut reference = approach_state(&definition, 100.0, 0.0, 0.0, 0.0);
        let throttle = Input::from_bits(Input::UP).unwrap();
        while reference.snapshot().cars[0].body.z < 8100.0 {
            reference.step([throttle]);
            assert!(reference.frame() < hz * 3);
        }
        let mut start = reference.snapshot();
        start.frame = 0;
        reference.restore(&start);
        let mut predicted = Simulation::from_definition(&definition);
        predicted.restore(&start);
        let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
        for _ in 0..hz * 2 {
            reference.step([throttle]);
            replay.step([throttle]).unwrap();
            assert_eq!(reference.snapshot().digest(), replay.snapshot().digest());
        }
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
#[ignore = "paired straight throttle ramp controls at ordinary and full entry speeds"]
fn report_stretch_ramp_rotation() {
    for id in [26, 28, 29] {
        for hz in [21, 120] {
            for speed in [100.0, 282.0] {
                for rotation in [
                    WheelRotation::Compression,
                    WheelRotation::CompressionWithStretch,
                ] {
                    let def =
                        RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
                            .unwrap()
                            .with_tick_hz(hz)
                            .unwrap()
                            .with_wheel_rotation(rotation);
                    let result = drive(&def, speed, 0.0, 0.0, false);
                    println!(
                        "STRETCH_RAMP id={id} hz={hz} speed={speed} mode={rotation:?} result={result:?}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "trace the onset of straight-ramp roll with both angular responses"]
fn report_stretch_ramp_roll_onset() {
    let mut csv = format!("mode,{}\n", contact_trace::HEADER);
    let mut turns = String::from("mode,tick,axis,i,j,q,source,added,applied\n");
    for rotation in [
        WheelRotation::Compression,
        WheelRotation::CompressionWithStretch,
    ] {
        let definition = RaceDefinition::new(ramp_track(29), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(120)
            .unwrap()
            .with_wheel_rotation(rotation);
        let mut sim = approach_state(&definition, 100.0, 0.0, 0.0, 0.0);
        for tick in 0..360 {
            let mut phases = Vec::new();
            let angles = contact_trace::capture_alignment(|| {
                phases =
                    contact_trace::capture(|| sim.step([Input::from_bits(Input::UP).unwrap()]));
            });
            for phase in phases {
                writeln!(csv, "{rotation:?},{}", phase.row(tick)).unwrap();
            }
            for a in angles {
                writeln!(
                    turns,
                    "{rotation:?},{tick},{},{},{},{},{},{},{}",
                    a.axis,
                    a.pair[0],
                    a.pair[1],
                    a.combined_shortening,
                    a.applied - a.stretch,
                    a.stretch,
                    a.applied
                )
                .unwrap();
            }
        }
    }
    std::fs::write(std::env::temp_dir().join("nfm-stretch-ramp-roll.csv"), csv).unwrap();
    std::fs::write(
        std::env::temp_dir().join("nfm-stretch-ramp-roll-turns.csv"),
        turns,
    )
    .unwrap();
}

#[test]
#[ignore = "known failure: stretch overturns the centerline dirt-ramp control"]
fn straight_dirt_ramp_entry_does_not_roll_the_car_over() {
    for hz in [21, 120] {
        for speed in [100.0, 282.0] {
            let definition = RaceDefinition::new(ramp_track(29), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let source = drive(
                &definition
                    .clone()
                    .with_wheel_rotation(WheelRotation::Compression),
                speed,
                0.0,
                0.0,
                false,
            );
            assert!(
                !source.overturned,
                "compression control: {hz} Hz, {speed}: {source:?}"
            );
            let stretch = drive(&definition, speed, 0.0, 0.0, false);
            assert!(
                !stretch.overturned,
                "stretch: {hz} Hz, {speed}: {stretch:?}"
            );
        }
    }
}

#[test]
#[ignore = "compare common-translation gating against independent compression/stretch ramp approaches"]
fn report_partial_upward_translation_ramps() {
    let mut csv = String::from(
        "ramp,hz,speed,policy,max_pitch,max_roll,overturned,backwards,exit_z,max_rotation_step,self_rights\n",
    );
    for ramp in [26, 29] {
        for hz in [21, 120] {
            for speed in [100.0, 282.0] {
                for (label, rotation, gated) in [
                    ("compression", WheelRotation::Compression, false),
                    ("translation-gate", WheelRotation::Compression, true),
                    ("stretch", WheelRotation::CompressionWithStretch, false),
                ] {
                    let definition =
                        RaceDefinition::new(ramp_track(ramp), vec![CarDefinition::tornado()], 0)
                            .unwrap()
                            .with_tick_hz(hz)
                            .unwrap()
                            .with_wheel_rotation(rotation);
                    let run = || drive(&definition, speed, 0.0, 0.0, false);
                    let result = if gated {
                        contact_trace::translation_gate::with_enabled(run)
                    } else {
                        run()
                    };
                    writeln!(
                        csv,
                        "{ramp},{hz},{speed},{label},{},{},{},{},{},{},{}",
                        result.pitch,
                        result.roll,
                        result.overturned,
                        result.backwards,
                        result.exit_z,
                        result.max_rotation_step,
                        result.self_rights
                    )
                    .unwrap();
                }
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-translation-gate-ramps.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "straight ramp entries with only the mirrored negative-compression curve"]
fn report_simple_stretch_ramps() {
    let mut csv = String::from(
        "ramp,hz,speed,policy,max_pitch,max_roll,overturned,backwards,exit_z,max_rotation_step,self_rights\n",
    );
    for ramp in [26, 28, 29] {
        for hz in [21, 120] {
            for speed in [100.0, 282.0] {
                for (label, rotation, simple) in [
                    ("compression", WheelRotation::Compression, None),
                    (
                        "current-stretch",
                        WheelRotation::CompressionWithStretch,
                        None,
                    ),
                    (
                        "simple-stretch",
                        WheelRotation::CompressionWithStretch,
                        Some(contact_trace::simple_stretch::Curve::Mirrored),
                    ),
                    (
                        "simple-reciprocal",
                        WheelRotation::CompressionWithStretch,
                        Some(contact_trace::simple_stretch::Curve::Reciprocal),
                    ),
                ] {
                    let definition =
                        RaceDefinition::new(ramp_track(ramp), vec![CarDefinition::tornado()], 0)
                            .unwrap()
                            .with_tick_hz(hz)
                            .unwrap()
                            .with_wheel_rotation(rotation);
                    let run = || drive(&definition, speed, 0.0, 0.0, false);
                    let result = if let Some(curve) = simple {
                        contact_trace::simple_stretch::with_curve(curve, run)
                    } else {
                        run()
                    };
                    writeln!(
                        csv,
                        "{ramp},{hz},{speed},{label},{},{},{},{},{},{},{}",
                        result.pitch,
                        result.roll,
                        result.overturned,
                        result.backwards,
                        result.exit_z,
                        result.max_rotation_step,
                        result.self_rights
                    )
                    .unwrap();
                }
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-simple-stretch-ramps.csv"),
        csv,
    )
    .unwrap();
}
