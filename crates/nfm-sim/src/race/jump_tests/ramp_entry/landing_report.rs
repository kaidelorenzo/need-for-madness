//! Bounded landing diagnostics; no cross-rate endpoint acceptance budgets.
use super::playtest_report::rotated_y;
use super::*;
use crate::legacy_physics::contact_trace;

#[test]
#[ignore = "bounded landing matrix separating physical hull overlap from pose lag"]
fn report_oblique_landing_overlap() {
    for (mode, hz) in [
        ("source", 21),
        ("experimental", 21),
        ("experimental", 120),
        ("experimental", 240),
    ] {
        for height in [-1800.0, -6000.0] {
            for (roll, pitch) in [
                (0.0, 0.0),
                (30.0, 0.0),
                (60.0, 0.0),
                (30.0, 30.0),
                (60.0, 30.0),
                (90.0, 30.0),
                (120.0, 30.0),
                (0.0, 60.0),
                (45.0, 45.0),
                (80.0, 80.0),
                (150.0, 30.0),
            ] {
                let definition = RaceDefinition::new(
                    Track {
                        trackers: Vec::new(),
                        ..Track::default()
                    },
                    vec![CarDefinition::tornado()],
                    0,
                )
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(mode == "experimental");
                let mut sim = Simulation::from_definition(&definition);
                let mut initial = sim.snapshot();
                let car = &mut initial.cars[0];
                car.body.y = height;
                car.body.xy = roll;
                car.body.zy = pitch;
                car.physics.pxy = roll;
                car.physics.pzy = pitch;
                car.physics.scy.fill(220.0);
                sim.restore(&initial);
                let rate = if mode == "source" {
                    1100.0 / 53.0
                } else {
                    f64::from(hz)
                };
                let mut first = None;
                let mut below = 0;
                let mut worst = 0.0_f64;
                let mut max_late_kick = 0.0_f32;
                for tick in 0..hz * 4 {
                    let before = sim.snapshot();
                    if mode == "source" {
                        sim.step_legacy_reference([Input::NEUTRAL]);
                    } else {
                        sim.step([Input::NEUTRAL]);
                    }
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    if car.physics.wtouch {
                        first.get_or_insert(tick);
                    }
                    let clearance = 250.0
                        - f64::from(car.body.y)
                        - car
                            .body
                            .polygons
                            .iter()
                            .flat_map(|p| &p.vertices)
                            .map(|&p| rotated_y(p, [car.physics.pxy, car.physics.pzy]))
                            .fold(f64::NEG_INFINITY, f64::max);
                    if first.is_some() && clearance < -0.1 {
                        below += 1;
                    }
                    worst = worst.min(clearance);
                    if first.is_some_and(|first| f64::from(tick - first) / rate > 0.1) {
                        let mean = |car: &crate::race::CarSnapshot| {
                            car.physics.scy.iter().sum::<f32>() / 4.0
                        };
                        max_late_kick = max_late_kick.max(mean(&before.cars[0]) - mean(car));
                    }
                }
                println!(
                    "OBLIQUE mode={mode} hz={hz} height={height} roll={roll} pitch={pitch} clearance={worst:.3} below_seconds={:.3} late_kick={max_late_kick:.3}",
                    f64::from(below) / rate
                );
            }
        }
    }
}

#[test]
#[ignore = "phase ledger for staggered high-fall rebounds"]
fn report_oblique_landing_phases() {
    use std::io::Write;
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(std::env::temp_dir().join("nfm-oblique-landing-phases.csv")).unwrap(),
    );
    writeln!(
        file,
        "bank,initial_pitch,mode,hz,seconds,{},visual_roll,visual_pitch",
        contact_trace::HEADER
    )
    .unwrap();
    for (roll, pitch) in [(60.0, 0.0), (30.0, 30.0), (80.0, 80.0)] {
        for (mode, hz) in [("source", 21), ("experimental", 120), ("experimental", 240)] {
            let definition = RaceDefinition::new(
                Track {
                    trackers: Vec::new(),
                    ..Track::default()
                },
                vec![CarDefinition::tornado()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_experimental_scaling(mode == "experimental");
            let mut sim = Simulation::from_definition(&definition);
            let mut initial = sim.snapshot();
            initial.cars[0].body.y = -6000.0;
            initial.cars[0].body.xy = roll;
            initial.cars[0].body.zy = pitch;
            initial.cars[0].physics.pxy = roll;
            initial.cars[0].physics.pzy = pitch;
            initial.cars[0].physics.scy.fill(220.0);
            sim.restore(&initial);
            let rate = if mode == "source" {
                1100.0 / 53.0
            } else {
                f64::from(hz)
            };
            let mut first = None;
            for tick in 0..hz * 3 {
                let phases = contact_trace::capture(|| {
                    if mode == "source" {
                        sim.step_legacy_reference([Input::NEUTRAL]);
                    } else {
                        sim.step([Input::NEUTRAL]);
                    }
                });
                let state = sim.snapshot();
                if state.cars[0].physics.wtouch {
                    first.get_or_insert(tick);
                }
                for p in phases {
                    writeln!(
                        file,
                        "{roll},{pitch},{mode},{rate},{},{},{},{}",
                        f64::from(tick) / rate,
                        p.row(tick as usize),
                        p.visual[0],
                        p.visual[1]
                    )
                    .unwrap();
                }
                if first.is_some_and(|first| f64::from(tick - first) / rate > 0.75) {
                    break;
                }
            }
        }
    }
}
