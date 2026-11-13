//! Decompose the hovering-axle case at support, grip and alignment boundaries.
use super::*;
use crate::{
    definition::RaceDefinition,
    legacy_physics::{Step, contact_trace, cos, sin},
};

fn tilted_rest() -> Simulation {
    // Explicit smooth-road material: empty tracker lists use Java's default
    // surface 1 and its 0.75 grip multiplier, obscuring the controller budget.
    let track = Track {
        trackers: vec![crate::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: 250,
            z: 0,
            radx: 1000,
            rady: 100,
            radz: 1000,
            xy: 0,
            zy: 0,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        ..Track::default()
    };
    let definition =
        RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado()], 0).unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.z = 0.0;
        body.zy = 15.0;
        let lowest = body
            .geometry
            .keyz
            .into_iter()
            .map(|z| body.geometry.grat as f32 * cos(15.0) - z as f32 * sin(15.0))
            .fold(f32::NEG_INFINITY, f32::max);
        body.y = 250.0 - lowest;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.pzy = 15.0;
        physics.scy = [0.0; 4];
        // Java eventually sets this latch even with only partial contact.
        // It is historical readiness for the driving controller, not a mask
        // proving that all four current anchors have road support.
        physics.mtouch = true;
        physics.wtouch = true;
        physics.gtouch = true;
        physics.cntouch = 11;
    }
    sim
}

#[test]
fn a_partial_patch_is_not_four_supported_wheels_even_with_the_drive_latch_set() {
    let mut sim = tilted_rest();
    let phases = contact_trace::capture(|| {
        sim.step_with_timing(
            &[Input::NEUTRAL],
            Step::at(240)
                .with_experimental_scaling(true)
                .with_java_bug_fixes(true),
        );
    });
    let start = phases.iter().find(|p| p.stage == "probe_start").unwrap();
    let free = phases.iter().find(|p| p.stage == "free").unwrap();
    assert!(start.support[0]);
    assert_eq!(
        contact_trace::supported_wheel_count(free.points, start.points, &[]),
        2
    );
    assert!(free.points[1][0] < 200.0 && free.points[1][1] < 200.0);
    assert!(free.points[1][2] >= 250.0 && free.points[1][3] >= 250.0);
}

#[test]
fn grip_does_not_cancel_gravity_on_the_unsupported_axle() {
    for timing in [
        Step::SOURCE
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true),
        Step::at(21)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true),
        Step::at(120)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true),
        Step::at(240)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true),
    ] {
        let mut sim = tilted_rest();
        let phases = contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], timing));
        let free = phases.iter().find(|p| p.stage == "free").unwrap();
        let grip = phases.iter().find(|p| p.stage == "collision").unwrap();
        for wheel in [0, 1] {
            assert!(
                free.points[1][wheel] < 245.0,
                "fixture's front axle must be well clear of the floor"
            );
            assert_eq!(
                grip.velocity[wheel].to_bits(),
                free.velocity[wheel].to_bits(),
                "drive readiness erased unsupported wheel {wheel}'s gravity channel at h={}",
                timing.authored_dt
            );
        }
        for wheel in [2, 3] {
            assert_eq!(grip.velocity[wheel].abs().to_bits(), 0.0_f32.to_bits());
        }
    }
}

#[test]
fn traction_changes_only_supported_wheels_and_keeps_its_authored_rate() {
    use crate::legacy_physics::TORNADO;
    for hz in [21, 60, 120, 240] {
        let mut sim = tilted_rest();
        let entity = sim.entities[0];
        {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scx = [40.0; 4];
            physics.scz = [80.0; 4];
        }
        let timing = Step::at(hz)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true);
        let phases = contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], timing));
        let grip = phases.iter().find(|p| p.stage == "collision").unwrap();
        let after = sim.snapshot();
        for wheel in [0, 1] {
            assert_eq!(
                after.cars[0].physics.scx[wheel].to_bits(),
                40.0_f32.to_bits()
            );
            assert_eq!(grip.forward_velocity[wheel].to_bits(), 80.0_f32.to_bits());
        }
        let budget = TORNADO.grip * timing.authored_dt;
        for wheel in [2, 3] {
            assert_eq!(
                after.cars[0].physics.scx[wheel].to_bits(),
                (40.0 - budget).max(0.0).to_bits()
            );
            assert_eq!(
                grip.forward_velocity[wheel].to_bits(),
                (80.0 - budget).max(0.0).to_bits()
            );
        }
    }
}

#[test]
fn ordinary_source_keeps_its_whole_car_grip_and_equal_channel_rotation_guard() {
    let mut sim = tilted_rest();
    let phases = contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], Step::SOURCE));
    let grip = phases.iter().find(|p| p.stage == "collision").unwrap();
    for channel in grip.velocity {
        assert_eq!(channel.abs().to_bits(), 0.0_f32.to_bits());
    }
    assert_eq!(
        sim.snapshot().cars[0].physics.pzy.to_bits(),
        15.0_f32.to_bits()
    );
}

#[test]
fn java_grip_fix_is_independent_of_experimental_timestep_adaptations() {
    for experimental in [false, true] {
        for fixed in [false, true] {
            let mut sim = tilted_rest();
            let timing = Step::SOURCE
                .with_experimental_scaling(experimental)
                .with_java_bug_fixes(fixed);
            let phases = contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], timing));
            let grip = phases.iter().find(|p| p.stage == "collision").unwrap();
            let expected = if fixed { 7.0_f32 } else { 0.0 };
            for wheel in [0, 1] {
                assert_eq!(
                    grip.velocity[wheel].abs().to_bits(),
                    expected.to_bits(),
                    "experimental={experimental}, java_bug_fixes={fixed}"
                );
            }
        }
    }
}

#[test]
fn unsupported_axle_gravity_cancellation_is_reproduced_in_java() {
    let mut sim = tilted_rest();
    let mut initial = sim.snapshot();
    // Java's ContO position is integral. Retain the same partial patch while
    // matching the independently executed frozen source state exactly.
    initial.cars[0].body.y = initial.cars[0].body.y.floor();
    sim.restore(&initial);
    let phases = contact_trace::capture(|| {
        sim.step_legacy_reference([Input::NEUTRAL]);
        let state = sim.snapshot();
        let car = &state.cars[0];
        contact_trace::record(
            "final",
            &car.physics,
            &car.body,
            car.body.geometry.grat,
            None,
        );
    });
    contact_trace::assert_java_phases(
        include_str!("../../tests/fixtures/partial_support.csv"),
        &phases,
    );
    let free = phases.iter().find(|p| p.stage == "free").unwrap();
    let grip = phases.iter().find(|p| p.stage == "collision").unwrap();
    assert!(free.points[1][0] < 245.0 && free.points[1][1] < 245.0);
    assert_eq!(free.velocity, [7.0; 4]);
    assert_eq!(grip.velocity, [0.0; 4]);
    assert_eq!(sim.snapshot().cars[0].physics.pzy, 15.0);
}
