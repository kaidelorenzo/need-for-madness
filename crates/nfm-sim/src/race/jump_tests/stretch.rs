//! Saved low-rate slope alarm: inspect the optional response before changing it.
use super::*;
use crate::legacy_physics::{WheelRotation, contact_trace};
use std::fmt::Write as _;

fn slope(hz: u32, rotation: WheelRotation) -> Simulation {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![crate::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: -300,
                z: 0,
                xy: 0,
                zy: -15,
                radx: 20000,
                rady: 10000,
                radz: 20000,
                skid: 0,
                damage: 0,
                notwall: false,
            }],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
    .with_wheel_rotation(rotation);
    let mut sim = Simulation::from_definition(&definition);
    let mut initial = sim.snapshot();
    let car = &mut initial.cars[0];
    car.body.x = 0.0;
    car.body.y = -452.0;
    car.body.z = 0.0;
    car.body.xz = 0.0;
    car.body.xy = 15.0;
    car.body.zy = 0.0;
    car.physics.pxy = 15.0;
    car.physics.pzy = 0.0;
    car.physics.scy.fill(220.0);
    car.physics.scx.fill(0.0);
    car.physics.scz.fill(120.0);
    car.physics.speed = 120.0;
    car.physics.power = 98.0;
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    sim.restore(&initial);
    sim
}

#[test]
#[ignore = "per-pair trace of the known optional stretch slope alarm; not an angle target"]
fn report_stretch_slope_pairs() {
    let mut csv = String::from(
        "rotation,hz,tick,axis,i,j,shortening,stretch,turn,start_x,start_y,start_z,free_x,free_y,free_z,corrected_x,corrected_y,corrected_z,vi,vj\n",
    );
    for rotation in [
        WheelRotation::Compression,
        WheelRotation::CompressionWithStretch,
    ] {
        for hz in [21, 120] {
            let mut sim = slope(hz, rotation);
            for tick in 1..=hz * 3 {
                let mut phases = Vec::new();
                let angles = contact_trace::capture_alignment(|| {
                    phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                });
                let phase = |stage| phases.iter().find(|p| p.stage == stage).unwrap();
                let start = phase("probe_start");
                let free = phase("free");
                let projected = phase("projected");
                for a in angles {
                    let edge =
                        |p: &contact_trace::Sample| p.points.map(|v| v[a.pair[1]] - v[a.pair[0]]);
                    write!(
                        csv,
                        "{rotation:?},{hz},{tick},{},{},{},{},{},{}",
                        a.axis, a.pair[0], a.pair[1], a.combined_shortening, a.stretch, a.applied
                    )
                    .unwrap();
                    for v in edge(start)
                        .into_iter()
                        .chain(edge(free))
                        .chain(edge(projected))
                    {
                        write!(csv, ",{v}").unwrap();
                    }
                    writeln!(
                        csv,
                        ",{},{}",
                        projected.velocity[a.pair[0]], projected.velocity[a.pair[1]]
                    )
                    .unwrap();
                    if a.stretch.abs() > 45.0 {
                        println!(
                            "STRETCH_ALARM hz={hz} tick={tick} axis={} pair={:?} shortening={:.4} extra={:.3} turn={:.3} start={:?} free={:?} corrected={:?}",
                            a.axis,
                            a.pair,
                            a.combined_shortening,
                            a.stretch,
                            a.applied,
                            edge(start),
                            edge(free),
                            edge(projected)
                        );
                    }
                }
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-stretch-slope-pairs.csv"),
        csv,
    )
    .unwrap();
}
