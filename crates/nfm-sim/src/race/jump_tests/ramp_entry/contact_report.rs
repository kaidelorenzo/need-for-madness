//! Bounded actual-simulation ramp traces, not cross-rate acceptance budgets.
use super::*;
use crate::legacy_physics::contact_trace;
use std::io::Write;

#[test]
fn authored_ramp_phases_match_the_java_fixture() {
    let definition = RaceDefinition::new(ramp_track(26), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(21)
        .unwrap()
        .with_experimental_scaling(false);
    let mut sim = approach_state(&definition, 282.0, 0.0, 0.0, 0.0);
    let trace = contact_trace::capture(|| {
        for _ in 0..36 {
            sim.step_legacy_reference([Input::from_bits(Input::UP).unwrap()]);
            let state = sim.snapshot();
            let car = &state.cars[0];
            contact_trace::record(
                "final",
                &car.physics,
                &car.body,
                car.body.geometry.grat,
                None,
            );
        }
    });
    contact_trace::assert_java_phases(
        include_str!("../../../../tests/fixtures/ramp_steps.csv"),
        &trace,
    );
}

#[test]
fn mixed_floor_and_ramp_contact_does_not_erase_the_chassis_turn() {
    for hz in [21, 120, 240] {
        for yaw in [0, 90] {
            let course = if yaw == 0 {
                ramp_track(26)
            } else {
                parse_track("set(26,-9000,0,90)\nchk(40,-20000,0,0)")
            };
            let definition = RaceDefinition::new(course, vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(true);
            let mut sim = approach_state(
                &definition,
                282.0,
                0.0,
                if yaw == 0 { 0.0 } else { -5000.0 },
                yaw as f32,
            );
            if yaw != 0 {
                sim.world.get_mut::<VehicleBody>(sim.entities[0]).unwrap().z = 0.0;
            }
            let mut found = false;
            for _ in 0..hz * 2 {
                let before = sim.snapshot();
                let mut slopes = Vec::new();
                let trace = contact_trace::capture(|| {
                    slopes = contact_trace::capture_slopes(|| {
                        sim.step([Input::from_bits(Input::UP).unwrap()]);
                    });
                });
                let projected = trace.iter().find(|p| p.stage == "projected").unwrap();
                let rear = f32::midpoint(projected.points[1][2], projected.points[1][3]);
                let front = f32::midpoint(projected.points[1][0], projected.points[1][1]);
                if rear - front > 1.0 && slopes.iter().any(|s| s.outgoing < s.incoming) {
                    let after = sim.snapshot();
                    let body = trace.iter().find(|p| p.stage == "reconstructed").unwrap();
                    assert!(
                        body.points[1][2] > body.points[1][0],
                        "{hz} Hz heading={yaw}: ramp raised the front {distance} cm relative to the rear, but reconstruction kept the car level and lifted the grounded axle; pitch {} -> {}",
                        before.cars[0].physics.pzy,
                        after.cars[0].physics.pzy,
                        distance = rear - front
                    );
                    // Replay the actual entry event, not a mocked contact result.
                    let mut entry = before;
                    entry.frame = 0;
                    let mut reference = Simulation::from_definition(&definition);
                    reference.restore(&entry);
                    let mut predicted = Simulation::from_definition(&definition);
                    predicted.restore(&entry);
                    let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
                    for _ in 0..8 {
                        reference.step([Input::from_bits(Input::UP).unwrap()]);
                        replay.step([Input::from_bits(Input::UP).unwrap()]).unwrap();
                        assert!(
                            reference.snapshot() == replay.snapshot(),
                            "ramp-entry rollback diverged"
                        );
                    }
                    assert!(replay.state.rollbacks > 0);
                    found = true;
                    break;
                }
            }
            assert!(found, "fixture did not encounter mixed ramp contact");
        }
    }
}

#[test]
#[ignore = "write ramp phases, local contact responses and angular contributions under the temporary directory"]
fn report_ramp_contact_phases() {
    let root = std::env::temp_dir();
    let mut phases =
        std::io::BufWriter::new(std::fs::File::create(root.join("nfm-ramp-phases.csv")).unwrap());
    let mut slopes =
        std::io::BufWriter::new(std::fs::File::create(root.join("nfm-ramp-slopes.csv")).unwrap());
    let mut angles =
        std::io::BufWriter::new(std::fs::File::create(root.join("nfm-ramp-angles.csv")).unwrap());
    writeln!(phases, "ramp,mode,hz,seconds,{}", contact_trace::HEADER).unwrap();
    writeln!(
        slopes,
        "ramp,mode,hz,tick,seconds,tracker,wheel,axis,slope,depth,divisor,incoming,outgoing"
    )
    .unwrap();
    writeln!(
        angles,
        "ramp,mode,hz,tick,seconds,axis,pair_i,pair_j,free,contact,applied"
    )
    .unwrap();
    for id in [26, 28, 33, 35] {
        for (mode, hz) in [
            ("source", 21),
            ("ordinary", 21),
            ("experimental", 21),
            ("experimental", 120),
            ("experimental", 240),
        ] {
            let definition = RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(mode == "experimental");
            let mut sim = approach_state(&definition, 282.0, 0.0, 0.0, 0.0);
            let rate = if mode == "source" {
                1100.0 / 53.0
            } else {
                f64::from(hz)
            };
            for tick in 1..=hz * 3 {
                let mut contact = Vec::new();
                let mut alignment = Vec::new();
                let trace = contact_trace::capture(|| {
                    contact = contact_trace::capture_slopes(|| {
                        alignment = contact_trace::capture_alignment(|| {
                            let input = [Input::from_bits(Input::UP).unwrap()];
                            if mode == "source" {
                                sim.step_legacy_reference(input);
                            } else {
                                sim.step(input);
                            }
                        });
                    });
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    let offset = if car.physics.capsized {
                        definition.cars()[0].spec().flipy + car.physics.squash
                    } else {
                        car.body.geometry.grat
                    };
                    contact_trace::record("final", &car.physics, &car.body, offset, None);
                });
                let seconds = f64::from(tick) / rate;
                for phase in trace {
                    writeln!(
                        phases,
                        "{id},{mode},{rate:.9},{seconds:.9},{}",
                        phase.row(tick as usize)
                    )
                    .unwrap();
                }
                for c in contact {
                    writeln!(slopes,"{id},{mode},{rate:.9},{tick},{seconds:.9},{},{},{},{},{:.9},{:.9},{:.9},{:.9}",c.tracker,c.wheel,c.axis,c.slope,c.depth,c.divisor,c.incoming,c.outgoing).unwrap();
                }
                for c in alignment {
                    writeln!(
                        angles,
                        "{id},{mode},{rate:.9},{tick},{seconds:.9},{},{},{},{:.9},{:.9},{:.9}",
                        c.axis, c.pair[0], c.pair[1], c.free, c.contact, c.applied
                    )
                    .unwrap();
                }
                if sim.snapshot().cars[0].body.z > 14000.0 {
                    break;
                }
            }
        }
    }
    println!("Ramp contact reports written under {}", root.display());
}
