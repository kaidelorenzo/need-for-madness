//! Per-wheel penetration before and after reconstruction, with actual live motion.
use super::*;
use crate::legacy_physics::{Step, contact_trace, cos, sin};
use std::io::Write;

#[test]
#[ignore = "trace compression carried between ramp contacts; no fitted trajectory bounds"]
fn report_ramp_reconstruction_feedback() {
    let path = std::env::temp_dir().join("nfm-ramp-reconstruction.csv");
    let mut output = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(output, "ramp,mode,subdivisions,step,wheel,start_depth,free_depth,projected_depth,reconstructed_depth,incoming_vy,outgoing_vy,pitch").unwrap();
    for id in [26, 28] {
        let baseline = RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_experimental_scaling(false);
        let (_, initial) = contact_report::takeoff_windows(&baseline).pop().unwrap();
        let (plane_index, plane) = baseline
            .track()
            .trackers
            .iter()
            .enumerate()
            .find(|(_, t)| t.zy < 0 && t.zy != -90)
            .unwrap();
        for (mode, subdivisions) in [
            ("source", 1_u16),
            ("experimental", 1),
            ("experimental", 6),
            ("experimental", 12),
        ] {
            let definition = baseline
                .clone()
                .with_experimental_scaling(mode == "experimental");
            let mut simulation = Simulation::from_definition(&definition);
            simulation.restore(&initial);
            for tick in 1..=2 * subdivisions {
                let mut contacts = Vec::new();
                let trace = contact_trace::capture(|| {
                    contacts = contact_trace::capture_slopes(|| {
                        let input = [Input::from_bits(Input::UP).unwrap()];
                        if mode == "source" {
                            simulation.step_legacy_reference(input);
                        } else {
                            simulation.step_with_timing(
                                &input,
                                Step {
                                    authored_dt: 1.0 / f32::from(subdivisions),
                                    ..Step::SOURCE
                                }
                                .with_experimental_scaling(true),
                            );
                        }
                    });
                });
                for wheel in 0..4 {
                    let depth_at = |stage| {
                        let sample = trace.iter().find(|p| p.stage == stage).unwrap();
                        (sample.points[1][wheel] - plane.y as f32) * cos(plane.zy as f32)
                            - (sample.points[2][wheel] - plane.z as f32) * sin(plane.zy as f32)
                    };
                    if let Some(contact) = contacts
                        .iter()
                        .find(|c| c.tracker == plane_index && c.wheel == wheel)
                    {
                        let pitch = trace
                            .iter()
                            .find(|p| p.stage == "reconstructed")
                            .unwrap()
                            .pose[1];
                        writeln!(output, "{id},{mode},{subdivisions},{tick},{wheel},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{pitch:.9}",
                            depth_at("entry"), depth_at("free"), depth_at("projected"), depth_at("reconstructed"), contact.incoming, contact.outgoing).unwrap();
                    }
                }
            }
        }
    }
    println!("Ramp reconstruction feedback written to {}", path.display());
}

#[test]
fn a_full_ramp_patch_fits_the_rigid_body_without_reintroducing_overlap() {
    for id in [26, 28] {
        let source = RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_experimental_scaling(false);
        let (_, initial) = contact_report::takeoff_windows(&source).pop().unwrap();
        for hz in [20, 21, 60, 120, 240] {
            for sideways in [false, true] {
                let course = if sideways {
                    parse_track(&format!("set({id},-9000,0,90)\nchk(40,-20000,0,0)"))
                } else {
                    ramp_track(id)
                };
                let definition = RaceDefinition::new(course, vec![CarDefinition::tornado()], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap()
                    .with_experimental_scaling(true);
                let mut start = initial.clone();
                start.frame = 0;
                if sideways {
                    let car = &mut start.cars[0];
                    (car.body.x, car.body.z) = (-car.body.z, car.body.x);
                    car.body.xz += 90.0;
                    car.physics.mxz += 90.0;
                    car.physics.cxz += 90.0;
                    car.physics.txz += 90.0;
                    (car.physics.scx, car.physics.scz) =
                        (car.physics.scz.map(|v| -v), car.physics.scx);
                }
                let t = definition
                    .track()
                    .trackers
                    .iter()
                    .find(|t| (t.zy != 0 || t.xy != 0) && t.zy.abs() != 90 && t.xy.abs() != 90)
                    .unwrap();
                let plane = matrix_metrics::Plane {
                    x: f64::from(t.x),
                    y: f64::from(t.y),
                    z: f64::from(t.z),
                    xy: f64::from(t.xy),
                    zy: f64::from(t.zy),
                    radx: f64::from(t.radx),
                    rady: f64::from(t.rady),
                    radz: f64::from(t.radz),
                };
                let mut simulation = Simulation::from_definition(&definition);
                simulation.restore(&start);
                let trace = contact_trace::capture(|| {
                    simulation.step([Input::from_bits(Input::UP).unwrap()]);
                });
                let projected = trace.iter().find(|p| p.stage == "projected").unwrap();
                for k in 0..4 {
                    let point = std::array::from_fn(|a| f64::from(projected.points[a][k]));
                    assert!(
                        plane.normal_clearance(point).abs() < 0.01,
                        "fixture did not fully project onto one plane"
                    );
                }
                let response = trace.iter().find(|p| p.stage == "response").unwrap();
                let aligned = trace.iter().find(|p| p.stage == "aligned").unwrap();
                assert_eq!(
                    response.velocity.map(f32::to_bits),
                    aligned.velocity.map(f32::to_bits),
                    "positional support fitting changed wheel momentum"
                );
                let after = simulation.snapshot();
                for point in matrix_metrics::support_points(
                    &after.cars[0],
                    definition.cars()[0].spec().flipy,
                ) {
                    assert!(
                        plane.normal_clearance(point).abs() < 0.02,
                        "ramp {id}, {hz} Hz sideways={sideways}: rigid reconstruction discarded the feasible projected patch; normal error {} cm",
                        plane.normal_clearance(point)
                    );
                }
                // Restore the actual pre-contact state through GGRS as well.
                let mut predicted = Simulation::from_definition(&definition);
                predicted.restore(&start);
                let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
                let mut reference = Simulation::from_definition(&definition);
                reference.restore(&start);
                for _ in 0..8 {
                    let input = [Input::from_bits(Input::UP).unwrap()];
                    reference.step(input);
                    replay.step(input).unwrap();
                    assert_eq!(reference.snapshot(), replay.snapshot());
                }
                assert!(replay.state.rollbacks > 0);
            }
        }
    }
}

#[test]
fn first_impacts_and_mixed_support_planes_keep_the_impact_response() {
    for mixed in [false, true] {
        let course = if mixed {
            Track {
                trackers: vec![crate::legacy_physics::Tracker {
                    x: 0,
                    y: 200,
                    z: 55,
                    xy: 0,
                    zy: 0,
                    radx: 1000,
                    rady: 200,
                    radz: 100,
                    skid: 0,
                    damage: 0,
                    notwall: false,
                }],
                ..Track::default()
            }
        } else {
            Track::default()
        };
        let definition = RaceDefinition::new(course, vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(120)
            .unwrap()
            .with_experimental_scaling(true);
        let mut simulation = Simulation::from_definition(&definition);
        let mut start = simulation.snapshot();
        let car = &mut start.cars[0];
        car.body.x = 0.0;
        car.body.z = 0.0;
        car.body.y = if mixed { 206.0 } else { 360.0 };
        car.physics.pxy = if mixed { 0.0 } else { 25.0 };
        car.physics.pzy = if mixed { 0.0 } else { 30.0 };
        car.physics.scy = [if mixed { 0.0 } else { 80.0 }; 4];
        car.physics.mtouch = mixed;
        car.physics.wtouch = mixed;
        simulation.restore(&start);
        let mut alignment = Vec::new();
        let trace = contact_trace::capture(|| {
            alignment = contact_trace::capture_alignment(|| simulation.step([Input::NEUTRAL]));
        });
        assert!(
            alignment.iter().all(|a| !a.support_fit),
            "impact/mixed planes were treated as a fully constrained support patch"
        );
        let projected = trace.iter().find(|p| p.stage == "projected").unwrap();
        if mixed {
            assert_eq!(projected.points[1], [200.0, 200.0, 250.0, 250.0]);
        } else {
            assert_eq!(projected.points[1], [250.0; 4]);
            let after = simulation.snapshot();
            assert_eq!(
                after.cars[0].physics.pxy, 25.0,
                "full first impact flattened the landing roll"
            );
            assert_eq!(
                after.cars[0].physics.pzy, 30.0,
                "full first impact flattened the landing pitch"
            );
        }
    }
}
