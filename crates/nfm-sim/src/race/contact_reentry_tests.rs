//! Trace first contact and re-entry separately from long bounce endpoints.
use super::*;
use crate::{
    definition::RaceDefinition,
    legacy_physics::{Step, contact_trace, cos, sin},
};

fn landing(roll: f32, pitch: f32, velocity: f32, overlap: f32) -> Simulation {
    let mut track = Track::default();
    track.trackers.clear();
    let definition =
        RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado()], 0).unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        let lowest = (0..4)
            .map(|k| {
                (body.geometry.keyx[k] as f32 * sin(roll) + body.geometry.grat as f32 * cos(roll))
                    * cos(pitch)
                    - body.geometry.keyz[k] as f32 * sin(pitch)
            })
            .fold(f32::NEG_INFINITY, f32::max);
        body.x = 0.0;
        body.z = 0.0;
        body.y = 250.0 - lowest + overlap;
        body.xy = roll;
        body.zy = pitch;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.pxy = roll;
        physics.pzy = pitch;
        physics.scy = [velocity; 4];
        physics.mtouch = false;
        physics.wtouch = false;
    }
    sim
}

#[test]
#[ignore = "phase observations for source versus low/high-rate contact re-entry; no endpoint target"]
fn report_contact_reentry() {
    use std::fmt::Write;
    let mut output = String::from(
        "case,mode,tick,wheel,start_depth,free_depth,projected_depth,rebuilt_depth,incoming,outgoing,roll_before,roll_after,pitch_before,pitch_after,tire_cues,damage\n",
    );
    for (case, roll, pitch, velocity, overlap) in [
        ("side20", 20.0, 0.0, 80.0, -1.0),
        ("combined", 40.0, 20.0, 220.0, -1.0),
        ("side90", 90.0, 0.0, 80.0, -1.0),
        ("side_resting", 90.0, 0.0, 0.0, 0.0),
        ("separating", 20.0, 0.0, -80.0, 30.0),
        ("large_fall", 20.0, 0.0, 600.0, -1.0),
    ] {
        for (mode, step) in [
            ("source", Step::SOURCE),
            (
                "experimental_native",
                Step::SOURCE.with_experimental_scaling(true),
            ),
            ("ordinary21", Step::at(21)),
            (
                "experimental21",
                Step::at(21).with_experimental_scaling(true),
            ),
            (
                "experimental120",
                Step::at(120).with_experimental_scaling(true),
            ),
        ] {
            let mut sim = landing(roll, pitch, velocity, overlap);
            for tick in 0..12 {
                let before = sim.snapshot();
                let phases =
                    contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], step));
                let after = sim.snapshot();
                let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
                let start = phase("entry");
                let free = phase("free");
                let collision = phase("collision");
                let projected = phase("projected");
                let rebuilt = phase("reconstructed");
                let a = &before.cars[0].physics;
                let b = &after.cars[0].physics;
                for k in 0..4 {
                    writeln!(
                        output,
                        "{case},{mode},{tick},{k},{},{},{},{},{},{},{},{},{},{},{},{}",
                        start.points[1][k] - 250.0,
                        free.points[1][k] - 250.0,
                        projected.points[1][k] - 250.0,
                        rebuilt.points[1][k] - 250.0,
                        collision.velocity[k],
                        projected.velocity[k],
                        a.pxy,
                        b.pxy,
                        a.pzy,
                        b.pzy,
                        b.tire_impact_events.wrapping_sub(a.tire_impact_events),
                        b.hitmag - a.hitmag
                    )
                    .unwrap();
                }
            }
        }
    }
    let path = std::env::temp_dir().join("nfm-contact-reentry.csv");
    std::fs::write(&path, output).unwrap();
    println!("{}", path.display());
}

#[test]
fn post_impact_reentry_turns_from_the_saved_body_pose() {
    let mut sim = landing(90.0, 0.0, 80.0, -1.0);
    sim.step_with_timing(
        &[Input::NEUTRAL],
        Step::SOURCE.with_experimental_scaling(true),
    );
    let saved = sim.snapshot();
    for (mode, timing) in [
        ("source", Step::SOURCE),
        ("native", Step::SOURCE.with_experimental_scaling(true)),
        ("20 Hz", Step::at(20).with_experimental_scaling(true)),
        ("21 Hz", Step::at(21).with_experimental_scaling(true)),
        ("120 Hz", Step::at(120).with_experimental_scaling(true)),
    ] {
        sim.restore(&saved);
        let phases = contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], timing));
        let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
        let target_bank = (projected.points[1][1] - projected.points[1][0])
            .atan2(projected.points[0][1] - projected.points[0][0])
            .to_degrees();
        let before = saved.cars[0].physics.pxy;
        let after = sim.snapshot().cars[0].physics.pxy;
        println!("REENTRY mode={mode} before={before:.6} after={after:.6} target={target_bank:.6}");
        assert!(
            target_bank < before,
            "fixture target must be below the saved bank"
        );
        assert!(
            after < before,
            "{mode}: re-entry turned away from contact target: {before} -> {after}, target {target_bank}"
        );
    }
}

#[test]
fn departing_floor_projection_does_not_repeat_normal_restitution() {
    let mut observed = 0;
    for timing in [
        Step::SOURCE,
        Step::SOURCE.with_experimental_scaling(true),
        Step::at(20).with_experimental_scaling(true),
        Step::at(21).with_experimental_scaling(true),
        Step::at(120).with_experimental_scaling(true),
        Step::at(240).with_experimental_scaling(true),
    ] {
        let mut sim = landing(20.0, 0.0, 80.0, -1.0);
        for _ in 0..12 {
            let phases = contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], timing));
            let incoming = phases.iter().find(|p| p.stage == "collision").unwrap();
            let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
            for wheel in 0..4 {
                if incoming.points[1][wheel] >= 250.0
                    && incoming.velocity[wheel] < 0.0
                    && projected.points[1][wheel].to_bits() == 250.0_f32.to_bits()
                {
                    observed += 1;
                    assert_eq!(
                        incoming.velocity[wheel].to_bits(),
                        projected.velocity[wheel].to_bits(),
                        "repairing a departing probe applied another normal impulse"
                    );
                }
            }
        }
    }
    assert!(
        observed > 0,
        "fixture must actually repair departing floor overlap"
    );
}
