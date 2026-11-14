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
