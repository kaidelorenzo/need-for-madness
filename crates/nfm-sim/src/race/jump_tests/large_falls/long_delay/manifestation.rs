//! Matched Java/native and configured-rate observations. No parity targets for
//! different rates, and no classification of sampled reversals as gameplay bugs.
use super::*;
use crate::legacy_physics::WheelRotation;
mod candidate;
mod phases;
mod scope;

const JAVA: &str = include_str!("../../../../../tests/fixtures/landing_manifestation.csv");
const LIMIT: u32 = 42;
#[derive(Clone, Copy)]
struct Mode {
    name: &'static str,
    hz: u32,
    authored: bool,
    fixes: bool,
    scaling: bool,
    rotation: WheelRotation,
}
const MODES: [Mode; 7] = [
    Mode {
        name: "source",
        hz: 21,
        authored: true,
        fixes: false,
        scaling: false,
        rotation: WheelRotation::Compression,
    },
    Mode {
        name: "authored-fixed",
        hz: 21,
        authored: true,
        fixes: true,
        scaling: false,
        rotation: WheelRotation::Compression,
    },
    Mode {
        name: "authored-adapted",
        hz: 21,
        authored: true,
        fixes: true,
        scaling: true,
        rotation: WheelRotation::Compression,
    },
    Mode {
        name: "21",
        hz: 21,
        authored: false,
        fixes: true,
        scaling: true,
        rotation: WheelRotation::Compression,
    },
    Mode {
        name: "120",
        hz: 120,
        authored: false,
        fixes: true,
        scaling: true,
        rotation: WheelRotation::Compression,
    },
    Mode {
        name: "21-unfixed",
        hz: 21,
        authored: false,
        fixes: false,
        scaling: true,
        rotation: WheelRotation::Compression,
    },
    Mode {
        name: "120-unfixed",
        hz: 120,
        authored: false,
        fixes: false,
        scaling: true,
        rotation: WheelRotation::Compression,
    },
];
impl Mode {
    fn frames(self) -> u32 {
        if self.authored {
            LIMIT
        } else {
            (LIMIT * self.hz * 53).div_ceil(1100)
        }
    }
    fn rate(self) -> f64 {
        if self.authored {
            1100.0 / 53.0
        } else {
            f64::from(self.hz)
        }
    }
}
fn mean(a: [f32; 4]) -> f32 {
    (a[0] + a[1] + a[2] + a[3]) / 4.0
}
fn centroid(car: &CarSnapshot) -> f32 {
    let offset = if car.physics.capsized {
        TORNADO.flipy + car.physics.squash
    } else {
        car.body.geometry.grat
    };
    mean(contact_trace::rigid_points(&car.physics, &car.body, offset)[1])
}
#[derive(Default, Debug)]
struct Metrics {
    contact: u32,
    first_up: u32,
    last_up: u32,
    last_first_negative: u32,
    reversals: u32,
    first_mean: f32,
    last_mean: f32,
    peak_rise: f32,
    end_roll: f32,
    end_pitch: f32,
    view_roll: f32,
    view_pitch: f32,
}
impl Metrics {
    fn values(&self) -> [f64; 12] {
        [
            f64::from(self.contact),
            f64::from(self.first_up),
            f64::from(self.last_up),
            f64::from(self.last_first_negative),
            f64::from(self.reversals),
            f64::from(self.first_mean),
            f64::from(self.last_mean),
            f64::from(self.peak_rise),
            f64::from(self.end_roll),
            f64::from(self.end_pitch),
            f64::from(self.view_roll),
            f64::from(self.view_pitch),
        ]
    }
}
fn advance(sim: &mut Simulation, mode: Mode) {
    sim.world
        .get_mut::<VehiclePhysics>(sim.entities[0])
        .unwrap()
        .power = 98.0;
    if mode.authored {
        sim.step_with_timing(
            &[Input::NEUTRAL],
            crate::legacy_physics::Step::SOURCE
                .with_java_bug_fixes(mode.fixes)
                .with_experimental_scaling(mode.scaling)
                .with_wheel_rotation(mode.rotation),
        );
    } else {
        sim.step([Input::NEUTRAL]);
    }
}
fn run(case: Case, mode: Mode) -> Metrics {
    run_observed(case, mode, |_, _, _| {})
}
fn run_observed(
    case: Case,
    mode: Mode,
    mut observer: impl FnMut(u32, &CarSnapshot, f32),
) -> Metrics {
    run_snapshots(case, mode, |snapshot, center| {
        observer(snapshot.frame, &snapshot.cars[0], center);
    })
}
fn run_snapshots(case: Case, mode: Mode, observer: impl FnMut(&Snapshot, f32)) -> Metrics {
    let sim =
        rotation::simulation_with_rotation(mode.hz, mode.fixes, mode.scaling, mode.rotation, case);
    observe_simulation(sim, mode, observer)
}
fn observe_simulation(
    mut sim: Simulation,
    mode: Mode,
    mut observer: impl FnMut(&Snapshot, f32),
) -> Metrics {
    let mut previous = mean(sim.snapshot().cars[0].physics.scy);
    let initial = sim.snapshot();
    observer(&initial, centroid(&initial.cars[0]));
    let (mut seen, mut at_up) = (0_u8, 0.0);
    let mut result = Metrics::default();
    for tick in 1..=mode.frames() {
        advance(&mut sim, mode);
        let state = sim.snapshot();
        let car = &state.cars[0];
        let p = &car.physics;
        let current = mean(p.scy);
        let center = centroid(car);
        observer(&state, center);
        if result.contact == 0 && p.wtouch {
            result.contact = tick;
        }
        if result.last_first_negative == 0 {
            if previous >= 0.0 && current < 0.0 {
                result.reversals += 1;
                result.last_up = tick;
                result.last_mean = current;
                if result.first_up == 0 {
                    result.first_up = tick;
                    result.first_mean = current;
                    at_up = center;
                }
            }
            for (k, v) in p.scy.into_iter().enumerate() {
                if v < 0.0 {
                    seen |= 1 << k;
                }
            }
            if seen == 15 {
                result.last_first_negative = tick;
                result.end_roll = p.pxy;
                result.end_pitch = p.pzy;
                result.view_roll = car.body.xy;
                result.view_pitch = car.body.zy;
            }
        }
        if result.first_up != 0 {
            result.peak_rise = result.peak_rise.max(at_up - center);
        }
        previous = current;
    }
    result
}
fn row(line: &str) -> (Case, Vec<f64>) {
    let v: Vec<_> = line.split(',').collect();
    (
        Case {
            mesh: false,
            roll: v[0].parse().unwrap(),
            pitch: v[1].parse().unwrap(),
            descent: v[2].parse().unwrap(),
            spread: v[3].parse().unwrap(),
            gap: v[4].parse().unwrap(),
            buttons: 0,
        },
        v[5..].iter().map(|x| x.parse().unwrap()).collect(),
    )
}

#[test]
fn native_manifestations_match_all_independent_java_phase_cases() {
    for line in JAVA.lines().skip(1) {
        let (case, expected) = row(line);
        let actual = run(case, MODES[0]).values();
        assert_eq!(actual.len(), expected.len());
        for (index, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
            let tolerance = if index < 5 { 0.5 } else { 0.002 };
            assert!(
                (actual - expected).abs() < tolerance,
                "{line}: column {index}: expected {expected}, got {actual}"
            );
        }
    }
}

#[test]
#[ignore = "matched phase grid across Java-shaped, authored controls, 21 and 120 Hz; observations not targets"]
fn report_landing_manifestations_across_rates() {
    let mut csv = String::from(
        "roll,pitch,descent,spread,gap,mode,rate,contact,first_up,last_up,last_first_negative,reversals,first_mean,last_mean,peak_rise,end_roll,end_pitch,view_roll,view_pitch\n",
    );
    for line in JAVA.lines().skip(1) {
        let (case, _) = row(line);
        for mode in MODES {
            let r = run(case, mode);
            write!(
                csv,
                "{},{},{},{},{},{},{}",
                case.roll,
                case.pitch,
                case.descent,
                case.spread,
                case.gap,
                mode.name,
                mode.rate()
            )
            .unwrap();
            for v in r.values() {
                write!(csv, ",{v}").unwrap();
            }
            writeln!(csv).unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-landing-manifestations.csv"),
        csv,
    )
    .unwrap();
}

fn selected() -> [(&'static str, Case); 3] {
    [
        (
            "phase101",
            Case {
                mesh: false,
                roll: 40.0,
                pitch: 25.0,
                descent: 60.0,
                spread: 30.0,
                gap: 101.0,
                buttons: 0,
            },
        ),
        (
            "combined75",
            Case {
                mesh: false,
                roll: 20.0,
                pitch: 65.0,
                descent: 125.0,
                spread: 30.0,
                gap: 75.0,
                buttons: 0,
            },
        ),
        (
            "high2000",
            Case {
                mesh: false,
                roll: 20.0,
                pitch: 65.0,
                descent: 125.0,
                spread: 30.0,
                gap: 2000.0,
                buttons: 0,
            },
        ),
    ]
}
fn timeline_values(car: &CarSnapshot, center: f32) -> [f32; 12] {
    [
        car.physics.pxy,
        car.physics.pzy,
        car.body.xy,
        car.body.zy,
        car.body.y,
        center,
        car.physics.scy[0],
        car.physics.scy[1],
        car.physics.scy[2],
        car.physics.scy[3],
        f32::from(u8::from(car.physics.wtouch)),
        f32::from(u8::from(car.physics.mtouch)),
    ]
}
#[test]
fn selected_native_trajectories_match_independent_java_frame_by_frame() {
    let reference =
        include_str!("../../../../../tests/fixtures/landing_manifestation_timelines.csv");
    for (name, case) in selected() {
        let rows: Vec<_> = reference
            .lines()
            .skip(1)
            .filter(|row| row.starts_with(&format!("{name},")))
            .collect();
        assert_eq!(rows.len(), LIMIT as usize + 1);
        run_observed(case, MODES[0], |tick, car, center| {
            let cols: Vec<_> = rows[tick as usize].split(',').collect();
            assert_eq!(cols[1].parse::<u32>().unwrap(), tick);
            for (actual, expected) in timeline_values(car, center).into_iter().zip(&cols[2..]) {
                let expected = expected.parse::<f32>().unwrap();
                assert!(
                    (actual - expected).abs() < 0.002,
                    "{name} tick {tick}: {actual} vs {expected}"
                );
            }
        });
    }
}
#[test]
#[ignore = "same physical and followed-angle trajectories for the Java-validated source, 21 and 120 Hz"]
fn report_selected_landing_manifestation_timelines() {
    let mut csv = String::from(
        "case,mode,tick,time_ms,roll,pitch,view_roll,view_pitch,origin_y,centroid_y,v0,v1,v2,v3,contact,full\n",
    );
    for (name, case) in selected() {
        for mode in [MODES[0], MODES[3], MODES[4]] {
            run_observed(case, mode, |tick, car, center| {
                write!(
                    csv,
                    "{name},{},{tick},{}",
                    mode.name,
                    f64::from(tick) * 1000.0 / mode.rate()
                )
                .unwrap();
                for v in timeline_values(car, center) {
                    write!(csv, ",{v}").unwrap();
                }
                writeln!(csv).unwrap();
            });
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-selected-landing-trajectories.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "per-wheel actual floor responses explain wave strength; no impulse fitting"]
fn report_selected_landing_impulse_budget() {
    let mut csv = String::from(
        "case,mode,tick,time_ms,wheel,roll_at_contact,pitch_at_contact,incoming,outgoing,effective_restitution,source_restitution\n",
    );
    for (name, case) in selected() {
        for mode in MODES {
            let mut sim = rotation::simulation_with_rotation(
                mode.hz,
                mode.fixes,
                mode.scaling,
                mode.rotation,
                case,
            );
            let mut seen = 0_u8;
            for tick in 1..=mode.frames() {
                let phases = contact_trace::capture(|| advance(&mut sim, mode));
                let phase = |name| phases.iter().find(|s| s.stage == name).unwrap();
                let incoming = phase("collision");
                let outgoing = phase("projected");
                for k in 0..4 {
                    if seen & (1 << k) != 0
                        || incoming.velocity[k] <= 0.0
                        || outgoing.velocity[k] >= 0.0
                    {
                        continue;
                    }
                    seen |= 1 << k;
                    let rate = -outgoing.velocity[k] / incoming.velocity[k];
                    let source = (((crate::legacy_physics::sin(incoming.pose[0]).abs()
                        + crate::legacy_physics::sin(incoming.pose[1]).abs())
                        / 3.0)
                        .min(0.4)
                        + TORNADO.bounce)
                        .max(1.1)
                        - 1.0;
                    assert!(
                        (rate - source).abs() < 1e-5,
                        "same unscaled source impulse law at every rate"
                    );
                    writeln!(
                        csv,
                        "{name},{},{tick},{},{k},{},{},{},{},{rate},{source}",
                        mode.name,
                        f64::from(tick) * 1000.0 / mode.rate(),
                        incoming.pose[0],
                        incoming.pose[1],
                        incoming.velocity[k],
                        outgoing.velocity[k]
                    )
                    .unwrap();
                }
                if seen == 15 {
                    break;
                }
            }
            assert_eq!(
                seen, 15,
                "all four actual floor reflections must be observed"
            );
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-selected-landing-impulses.csv"),
        csv,
    )
    .unwrap();
}
