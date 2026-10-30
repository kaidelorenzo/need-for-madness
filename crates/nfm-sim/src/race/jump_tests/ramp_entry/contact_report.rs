//! Bounded actual-simulation ramp traces, not cross-rate acceptance budgets.
use super::*;
use crate::legacy_physics::contact_trace;
use std::io::Write;

#[test]
fn authored_ramp_phases_match_the_java_fixture() {
    for (id, fixture) in [
        (
            26,
            include_str!("../../../../tests/fixtures/ramp_steps.csv"),
        ),
        (
            28,
            include_str!("../../../../tests/fixtures/dirt_ramp_steps.csv"),
        ),
    ] {
        let definition = RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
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
        contact_trace::assert_java_phases(fixture, &trace);
    }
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
    let mut phases = report_file(
        &root,
        "phases",
        &format!(
            "ramp,mode,hz,seconds,{},speed,vz0,vz1,vz2,vz3",
            contact_trace::HEADER
        ),
    );
    let mut slopes = report_file(
        &root,
        "slopes",
        "ramp,mode,hz,tick,seconds,tracker,wheel,axis,slope,depth,divisor,incoming,outgoing",
    );
    let mut angles = report_file(
        &root,
        "angles",
        "ramp,mode,hz,tick,seconds,axis,pair_i,pair_j,free,contact,applied,support_fit",
    );
    let mut drive = report_file(
        &root,
        "drive",
        "ramp,mode,hz,tick,seconds,event,before,after,complete",
    );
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
                let mut decisions = Vec::new();
                let trace = contact_trace::capture(|| {
                    contact = contact_trace::capture_slopes(|| {
                        alignment = contact_trace::capture_alignment(|| {
                            decisions = contact_trace::capture_drive(|| {
                                let input = [Input::from_bits(Input::UP).unwrap()];
                                if mode == "source" {
                                    sim.step_legacy_reference(input);
                                } else {
                                    sim.step(input);
                                }
                            });
                        });
                    });
                    record_final_pose(&sim, &definition);
                });
                let seconds = f64::from(tick) / rate;
                for phase in trace {
                    writeln!(
                        phases,
                        "{id},{mode},{rate:.9},{seconds:.9},{},{:.9},{:.9},{:.9},{:.9},{:.9}",
                        phase.row(tick as usize),
                        phase.speed,
                        phase.forward_velocity[0],
                        phase.forward_velocity[1],
                        phase.forward_velocity[2],
                        phase.forward_velocity[3]
                    )
                    .unwrap();
                }
                report_drive_events(
                    &mut drive,
                    &format!("{id},{mode},{rate:.9},{tick},{seconds:.9}"),
                    decisions,
                );
                for c in contact {
                    writeln!(slopes,"{id},{mode},{rate:.9},{tick},{seconds:.9},{},{},{},{},{:.9},{:.9},{:.9},{:.9}",c.tracker,c.wheel,c.axis,c.slope,c.depth,c.divisor,c.incoming,c.outgoing).unwrap();
                }
                for c in alignment {
                    writeln!(
                        angles,
                        "{id},{mode},{rate:.9},{tick},{seconds:.9},{},{},{},{:.9},{:.9},{:.9},{}",
                        c.axis, c.pair[0], c.pair[1], c.free, c.contact, c.applied, c.support_fit
                    )
                    .unwrap();
                }
                if sim.snapshot().cars[0].body.z > 14000.0 {
                    break;
                }
            }
        }
    }
    report_takeoff_windows(&root);
    println!("Ramp contact reports written under {}", root.display());
}

fn report_file(
    root: &std::path::Path,
    name: &str,
    header: &str,
) -> std::io::BufWriter<std::fs::File> {
    let mut output = std::io::BufWriter::new(
        std::fs::File::create(root.join(format!("nfm-ramp-{name}.csv"))).unwrap(),
    );
    writeln!(output, "{header}").unwrap();
    output
}

/// Equal starting snapshots and elapsed time remove approach/sampling history.
/// Uniform subdivisions avoid introducing a tiny final measurement update.
/// Their effective rates are diagnostics, not launch configuration values.
fn report_takeoff_windows(root: &std::path::Path) {
    let mut output =
        std::io::BufWriter::new(std::fs::File::create(root.join("nfm-ramp-windows.csv")).unwrap());
    writeln!(
        output,
        "ramp,window,mode,effective_hz,updates,milliseconds,z,y,pitch,vy,vz,speed,full,contact,prediction_dv,grip_dv,projection_dv,rate_resolution_dv,rebound_dv"
    )
    .unwrap();
    for id in [26, 28] {
        let baseline = RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_experimental_scaling(false);
        let windows = takeoff_windows(&baseline);
        for (name, state) in windows {
            for (mode, subdivisions) in [
                ("source", 1_u16),
                ("experimental", 1),
                ("experimental", 6),
                ("experimental", 12),
            ] {
                let definition = baseline
                    .clone()
                    .with_experimental_scaling(mode == "experimental");
                for updates in [1, 2] {
                    let mut simulation = Simulation::from_definition(&definition);
                    simulation.restore(&state);
                    let mut budget = [0.0; 5];
                    for _ in 0..updates * u32::from(subdivisions) {
                        let input = [Input::from_bits(Input::UP).unwrap()];
                        let trace = contact_trace::capture(|| {
                            if mode == "source" {
                                simulation.step_legacy_reference(input);
                            } else {
                                simulation.step_with_timing(
                                    &input,
                                    crate::legacy_physics::Step {
                                        authored_dt: 1.0 / f32::from(subdivisions),
                                        ..crate::legacy_physics::Step::SOURCE
                                    }
                                    .with_experimental_scaling(true),
                                );
                            }
                        });
                        for (total, delta) in budget.iter_mut().zip(velocity_budget(&trace)) {
                            *total += delta;
                        }
                    }
                    let result = simulation.snapshot();
                    let car = &result.cars[0];
                    let vy = car.physics.scy.iter().sum::<f32>() / 4.0;
                    let vz = car.physics.scz.iter().sum::<f32>() / 4.0;
                    let milliseconds = f64::from(updates) * 1000.0 / (1100.0 / 53.0);
                    writeln!(output, "{id},{name},{mode},{},{updates},{milliseconds:.9},{:.9},{:.9},{:.9},{vy:.9},{vz:.9},{:.9},{},{},{:.9},{:.9},{:.9},{:.9},{:.9}",
                        f64::from(subdivisions) * (1100.0 / 53.0),
                        car.body.z, car.body.y, car.physics.pzy, car.physics.speed, car.physics.mtouch, car.physics.wtouch,
                        budget[0], budget[1], budget[2], budget[3], budget[4]).unwrap();
                }
            }
        }
    }
}

/// Velocity changes at existing observation boundaries, in downward-positive
/// authored units. Prediction includes gravity and any rigid point-rate fit;
/// projection includes all contact surfaces, not just ramp feedback.
fn velocity_budget(trace: &[contact_trace::Sample]) -> [f32; 5] {
    let mean_at = |name| {
        trace
            .iter()
            .find(|p| p.stage == name)
            .map(|p| p.velocity.iter().sum::<f32>() / 4.0)
    };
    let stages = [
        "entry",
        "free",
        "collision",
        "projected",
        "response",
        "aligned",
    ];
    let mut previous = mean_at(stages[0]).unwrap();
    std::array::from_fn(|i| {
        let current = mean_at(stages[i + 1]).unwrap_or(previous);
        let delta = current - previous;
        previous = current;
        delta
    })
}

fn report_drive_events(
    output: &mut impl Write,
    prefix: &str,
    events: Vec<contact_trace::DriveEvent>,
) {
    for event in events {
        let (name, before, after, complete) = match event {
            contact_trace::DriveEvent::Grip { enabled, .. } => ("grip", 0.0, 0.0, enabled),
            contact_trace::DriveEvent::Reconciliation {
                before,
                after,
                complete,
            } => ("reset", before, after, complete),
        };
        writeln!(output, "{prefix},{name},{before},{after},{complete}").unwrap();
    }
}

fn record_final_pose(sim: &Simulation, definition: &RaceDefinition) {
    let state = sim.snapshot();
    let car = &state.cars[0];
    let offset = if car.physics.capsized {
        definition.cars()[0].spec().flipy + car.physics.squash
    } else {
        car.body.geometry.grat
    };
    contact_trace::record("final", &car.physics, &car.body, offset, None);
}

pub(super) fn takeoff_windows(baseline: &RaceDefinition) -> Vec<(&'static str, Snapshot)> {
    let mut source = approach_state(baseline, 282.0, 0.0, 0.0, 0.0);
    let mut windows = Vec::new();
    for _ in 0..36 {
        let before = source.snapshot();
        let contacts = contact_trace::capture_slopes(|| {
            source.step_legacy_reference([Input::from_bits(Input::UP).unwrap()]);
        });
        if windows.is_empty() && contacts.iter().any(|c| c.outgoing < c.incoming) {
            windows.push(("entry", before));
        }
        if windows.len() == 1 && contacts.iter().filter(|c| c.outgoing < c.incoming).count() == 4 {
            windows.push(("climb", source.snapshot()));
            break;
        }
    }
    assert_eq!(windows.len(), 2, "ramp did not reach both windows");

    windows
}
