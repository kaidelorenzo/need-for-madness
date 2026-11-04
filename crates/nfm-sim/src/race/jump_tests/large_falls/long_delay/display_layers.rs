//! Solver half of the game display report; join only matching snapshot digests.
use super::*;

#[test]
#[ignore = "solver probe phases paired with nfm-game display-layer report"]
fn report_landing_solver_layers() {
    let mean = |v: [f32; 4]| v.into_iter().sum::<f32>() / 4.0;
    for (name, roll, pitch, gap, spread) in [
        ("steep", 0.0, 55.0, 6.0, 0.0),
        ("combined", 20.0, 65.0, 75.0, 30.0),
        ("high-combined", 20.0, 65.0, 2000.0, 30.0),
    ] {
        for (hz, contacts) in [
            (21, false),
            (120, false),
            (240, false),
            (21, true),
            (120, true),
            (240, true),
        ] {
            let mut sim = rotation::simulation_with_contacts(
                hz,
                true,
                true,
                contacts,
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
            let mut csv = String::from(
                "tick,time_ms,digest,start_probe0_cm,contact_prediction0_cm,free_probe0_cm,projected_probe0_cm,rebuilt_probe0_cm,free_min_cm,projected_min_cm,rebuilt_min_cm,incoming_v0,outgoing_v0,channel_down_mps,free_probe_down_mps,rigid_anchor_down_mps,centroid_down_mps,mean_channel_down_mps,roll_step,pitch_step\n",
            );
            for tick in 1..=hz * 3 {
                let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
                let start = phase("probe_start");
                let free = phase("free");
                let projected = phase("projected");
                let rebuilt = phase("reconstructed");
                let low =
                    |points: [f32; 4]| 250.0 - points.into_iter().fold(f32::NEG_INFINITY, f32::max);
                let values = [
                    250.0 - start.points[1][0],
                    250.0 - phase("collision").points[1][0],
                    250.0 - free.points[1][0],
                    250.0 - projected.points[1][0],
                    250.0 - rebuilt.points[1][0],
                    low(free.points[1]),
                    low(projected.points[1]),
                    low(rebuilt.points[1]),
                    phase("collision").velocity[0],
                    projected.velocity[0],
                    phase("collision").velocity[0] * LEGACY_UPDATES_PER_SECOND / 100.0,
                    (free.points[1][0] - start.points[1][0]) * hz as f32 / 100.0,
                    (rebuilt.points[1][0] - start.points[1][0]) * hz as f32 / 100.0,
                    (mean(rebuilt.points[1]) - mean(start.points[1])) * hz as f32 / 100.0,
                    mean(phase("collision").velocity) * LEGACY_UPDATES_PER_SECOND / 100.0,
                    phase("compressed").pose[0] - start.pose[0],
                    phase("compressed").pose[1] - start.pose[1],
                ];
                writeln!(
                    csv,
                    "{tick},{},{},{}",
                    f64::from(tick) * 1000.0 / f64::from(hz),
                    sim.snapshot().digest(),
                    values.map(|v| v.to_string()).join(",")
                )
                .unwrap();
            }
            fs::write(
                std::env::temp_dir().join(format!(
                    "nfm-solver-layers-{name}-{hz}{}.csv",
                    if contacts { "-retained" } else { "" }
                )),
                csv,
            )
            .unwrap();
        }
    }
}
