//! Short real-content traces for the Grapefruit Power playtesting report.
use super::*;
use crate::legacy_physics::contact_trace;
use std::io::Write;

#[test]
#[ignore = "write first-jump phase and slope ledgers for Grapefruit Power"]
fn report_grapefruit_power_first_jump() {
    let track = parse_track(include_str!("../../../../../../assets/stages/4.txt"));
    let root = std::env::temp_dir();
    let mut phases = std::io::BufWriter::new(
        std::fs::File::create(root.join("nfm-grapefruit-phases.csv")).unwrap(),
    );
    let mut slopes = std::io::BufWriter::new(
        std::fs::File::create(root.join("nfm-grapefruit-slopes.csv")).unwrap(),
    );
    writeln!(
        phases,
        "car,mode,hz,seconds,{},speed,vz0,vz1,vz2,vz3,visual_roll,visual_pitch",
        contact_trace::HEADER
    )
    .unwrap();
    writeln!(
        slopes,
        "car,mode,hz,tick,tracker,wheel,slope,start_depth,depth,divisor,incoming,outgoing"
    )
    .unwrap();
    for (name, car) in cars() {
        for (mode, hz) in [
            ("source", 21),
            ("ordinary", 21),
            ("experimental", 21),
            ("experimental", 120),
            ("experimental", 240),
        ] {
            let definition = RaceDefinition::new(track.clone(), vec![car.clone()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(mode == "experimental");
            let speed = car.spec().swits[2] as f32;
            let mut sim = approach_state(&definition, speed, 2000.0, 0.0, 0.0);
            let rate = if mode == "source" {
                1100.0 / 53.0
            } else {
                f64::from(hz)
            };
            let mut height = 0.0_f32;
            let mut exit_sample = None;
            for tick in 1..=hz * 6 {
                let mut contacts = Vec::new();
                let observations = contact_trace::capture(|| {
                    contacts = contact_trace::capture_slopes(|| {
                        let input = [Input::from_bits(Input::UP).unwrap()];
                        if mode == "source" {
                            sim.step_legacy_reference(input);
                        } else {
                            sim.step(input);
                        }
                    });
                });
                for p in observations {
                    writeln!(
                        phases,
                        "{name},{mode},{rate:.9},{:.9},{},{},{},{},{},{},{},{}",
                        f64::from(tick) / rate,
                        p.row(tick as usize),
                        p.speed,
                        p.forward_velocity[0],
                        p.forward_velocity[1],
                        p.forward_velocity[2],
                        p.forward_velocity[3],
                        p.visual[0],
                        p.visual[1]
                    )
                    .unwrap();
                }
                write_slopes(
                    &mut slopes,
                    &format!("{name},{mode},{rate:.9},{tick}"),
                    contacts,
                );
                let state = sim.snapshot();
                let current = &state.cars[0];
                height = height.max(250.0 - current.body.y - current.body.geometry.grat as f32);
                if current.body.z > 13_200.0 && !current.physics.wtouch && exit_sample.is_none() {
                    exit_sample = Some((
                        f64::from(tick) / rate,
                        current.body.z,
                        -current.physics.scy.iter().sum::<f32>() / 4.0,
                    ));
                }
                if exit_sample.is_some() && current.physics.wtouch {
                    break;
                }
            }
            println!(
                "GRAPEFRUIT car={name} mode={mode} hz={rate:.6} exit_sample={exit_sample:?} first_jump_height_cm={height:.3}"
            );
        }
    }
}

#[test]
#[ignore = "separate physical contact, followed pose and visible clipping after a fall"]
fn report_landing_visible_pose() {
    let mut output = std::io::BufWriter::new(
        std::fs::File::create(std::env::temp_dir().join("nfm-landing-visible-pose.csv")).unwrap(),
    );
    writeln!(output,"angle,mode,hz,tick,seconds,y,physical_roll,visual_roll,physical_pitch,visual_pitch,mean_vy,contact,physical_anchor_clearance,visual_anchor_clearance,panel_clearance").unwrap();
    for angle in [30.0, 60.0, 120.0] {
        for (mode, hz) in [
            ("source", 21),
            ("ordinary", 21),
            ("experimental", 21),
            ("experimental", 120),
            ("experimental", 240),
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
            let mut state = sim.snapshot();
            let car = &mut state.cars[0];
            car.body.y = -1800.0;
            car.body.xy = angle;
            car.physics.pxy = angle;
            car.physics.scy.fill(220.0);
            sim.restore(&state);
            let rate = if mode == "source" {
                1100.0 / 53.0
            } else {
                f64::from(hz)
            };
            let mut deepest = (0.0_f64, 0.0, 0.0, 0.0, 0.0);
            for tick in 1..=hz * 3 {
                if mode == "source" {
                    sim.step_legacy_reference([Input::NEUTRAL]);
                } else {
                    sim.step([Input::NEUTRAL]);
                }
                let state = sim.snapshot();
                let car = &state.cars[0];
                let physical = [car.physics.pxy, car.physics.pzy];
                let visual = [car.body.xy, car.body.zy];
                let geometry = car.body.geometry;
                let support = if car.physics.capsized {
                    definition.cars()[0].spec().flipy + car.physics.squash
                } else {
                    geometry.grat
                };
                let anchors = (0..4)
                    .map(|k| [geometry.keyx[k], support, geometry.keyz[k]])
                    .collect::<Vec<_>>();
                let clearance = |points: &[[i32; 3]], angles| {
                    250.0
                        - f64::from(car.body.y)
                        - points
                            .iter()
                            .map(|&p| rotated_y(p, angles))
                            .fold(f64::NEG_INFINITY, f64::max)
                };
                let a = clearance(&anchors, physical);
                let b = clearance(&anchors, visual);
                let panels = car
                    .body
                    .polygons
                    .iter()
                    .flat_map(|p| p.vertices.iter().copied())
                    .collect::<Vec<_>>();
                let c = clearance(&panels, visual);
                let seconds = f64::from(tick) / rate;
                if c < deepest.0 {
                    deepest = (c, a, b, seconds, f64::from(physical[0] - visual[0]));
                }
                writeln!(
                    output,
                    "{angle},{mode},{rate:.9},{tick},{seconds},{},{},{},{},{},{},{},{a},{b},{c}",
                    car.body.y,
                    physical[0],
                    visual[0],
                    physical[1],
                    visual[1],
                    car.physics.scy.iter().sum::<f32>() / 4.0,
                    car.physics.wtouch
                )
                .unwrap();
            }
            println!(
                "VISIBLE_LANDING angle={angle} mode={mode} hz={rate:.6} worst_panel_clearance={:.3} physical_anchors={:.3} visual_anchors={:.3} at={:.3} roll_lag={:.3}",
                deepest.0, deepest.1, deepest.2, deepest.3, deepest.4
            );
        }
    }
}

/// Independent source-order roll/pitch transform; yaw does not change height.
pub(super) fn rotated_y([x, y, z]: [i32; 3], [roll, pitch]: [f32; 2]) -> f64 {
    let (roll, pitch) = (f64::from(roll).to_radians(), f64::from(pitch).to_radians());
    (f64::from(x) * libm::sin(roll) + f64::from(y) * libm::cos(roll)) * libm::cos(pitch)
        - f64::from(z) * libm::sin(pitch)
}

pub(super) fn cars() -> [(&'static str, Arc<CarDefinition>); 2] {
    [
        ("tornado", CarDefinition::tornado()),
        (
            "leadoxide",
            Arc::new(
                CarDefinition::from_rad(
                    include_str!("../../../../../../assets/models/leadoxide.rad"),
                    crate::car::BUILTIN_SPECS[6],
                )
                .unwrap(),
            ),
        ),
    ]
}

fn write_slopes(output: &mut impl Write, prefix: &str, contacts: Vec<contact_trace::SlopeSample>) {
    for c in contacts {
        writeln!(
            output,
            "{prefix},{},{},{},{},{},{},{},{}",
            c.tracker, c.wheel, c.slope, c.start_depth, c.depth, c.divisor, c.incoming, c.outgoing
        )
        .unwrap();
    }
}
