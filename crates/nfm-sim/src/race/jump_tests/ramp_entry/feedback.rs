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
                                    scale: 1.0 / f32::from(subdivisions),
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
