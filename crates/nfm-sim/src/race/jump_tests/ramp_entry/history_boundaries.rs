//! Boundary qualification of diagnostic probe history; no production policy.
use super::*;
use crate::legacy_physics::{WheelRotation, contact_trace};
use contact_trace::probe_history::{self, Policy, Transport};
use std::fmt::Write;

#[derive(Clone, Copy)]
enum Scene {
    Wall,
    PlatformEdge,
    PlatformLanding,
    SteerRamp,
    TrickRamp,
}
impl Scene {
    fn name(self) -> &'static str {
        match self {
            Self::Wall => "wall",
            Self::PlatformEdge => "platform-edge",
            Self::PlatformLanding => "platform-landing",
            Self::SteerRamp => "steer-ramp",
            Self::TrickRamp => "trick-ramp",
        }
    }
    fn track(self) -> Track {
        match self {
            Self::SteerRamp | Self::TrickRamp => ramp_track(29),
            Self::Wall => Track {
                trackers: vec![Tracker {
                    source_object: None,
                    x: 600,
                    y: -1000,
                    z: 0,
                    radx: 100,
                    rady: 3000,
                    radz: 10000,
                    xy: 90,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                }],
                ..Track::default()
            },
            Self::PlatformEdge | Self::PlatformLanding => Track {
                trackers: vec![Tracker {
                    source_object: None,
                    x: 0,
                    y: -250,
                    z: 0,
                    radx: 350,
                    rady: 1000,
                    radz: 1800,
                    xy: 0,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                }],
                ..Track::default()
            },
        }
    }
    fn start(self, hz: u32) -> Simulation {
        let definition = RaceDefinition::new(self.track(), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_wheel_rotation(WheelRotation::Compression);
        if matches!(self, Self::SteerRamp | Self::TrickRamp) {
            return approach_state(&definition, 282.0, 0.0, 0.0, 8.0);
        }
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        let car = &mut state.cars[0];
        car.body.x = if matches!(self, Self::PlatformLanding) {
            300.0
        } else {
            0.0
        };
        car.body.y = if matches!(self, Self::PlatformEdge) {
            -300.0
        } else {
            -900.0
        };
        car.body.z = if matches!(self, Self::PlatformEdge) {
            1000.0
        } else {
            0.0
        };
        car.body.xy = if matches!(self, Self::PlatformEdge) {
            0.0
        } else {
            25.0
        };
        car.body.zy = if matches!(self, Self::PlatformEdge) {
            0.0
        } else {
            18.0
        };
        car.physics.pxy = car.body.xy;
        car.physics.pzy = car.body.zy;
        car.physics.scy = [if matches!(self, Self::PlatformEdge) {
            0.0
        } else {
            180.0
        }; 4];
        car.physics.scx = [if matches!(self, Self::Wall) {
            120.0
        } else {
            0.0
        }; 4];
        car.physics.scz = [200.0; 4];
        car.physics.speed = 200.0;
        car.physics.power = 98.0;
        car.physics.mtouch = matches!(self, Self::PlatformEdge);
        car.physics.wtouch = car.physics.mtouch;
        sim.restore(&state);
        sim
    }
    fn input(self, tick: u32, hz: u32, z: f32) -> Input {
        let mut bits = Input::UP;
        if matches!(self, Self::SteerRamp) && tick >= hz / 3 && tick < hz {
            bits |= Input::LEFT;
        }
        if matches!(self, Self::TrickRamp) && z > 9000.0 {
            bits |= Input::HANDBRAKE | Input::DOWN;
        }
        Input::from_bits(bits).unwrap()
    }
}

#[derive(Debug, Default)]
struct Metrics {
    contacts: u32,
    reflections: u32,
    max_roll: f64,
    max_pitch: f64,
    max_step: f64,
    wall_depth: f32,
    platform_depth: f32,
    probe_gap: f32,
    end_x: f32,
    end_y: f32,
    end_z: f32,
}
fn run(
    scene: Scene,
    hz: u32,
    policy: Policy,
    transport: Transport,
    probe_angles: bool,
) -> (Metrics, Vec<probe_history::Sample>) {
    let mut sim = scene.start(hz);
    let mut result = Metrics::default();
    let mut last = [0.0_f32; 2];
    let work = || {
        for tick in 0..hz * 3 {
            let before = sim.snapshot();
            let input = scene.input(tick, hz, before.cars[0].body.z);
            let trace = contact_trace::capture(|| sim.step([input]));
            let phase = |name| trace.iter().find(|s| s.stage == name).unwrap();
            let free = phase("free");
            let projected = phase("projected");
            let rebuilt = phase("reconstructed");
            let start = phase("probe_start");
            let entry = phase("entry");
            result.contacts += u32::from(rebuilt.support[1]);
            for k in 0..4 {
                result.reflections +=
                    u32::from(free.velocity[k] > 0.0 && projected.velocity[k] < 0.0);
                for a in 0..3 {
                    result.probe_gap = result
                        .probe_gap
                        .max((start.points[a][k] - entry.points[a][k]).abs());
                }
                let [x, y, z] = rebuilt.points.map(|a| a[k]);
                if matches!(scene, Scene::Wall) && z.abs() < 10000.0 && y.abs() < 2000.0 {
                    result.wall_depth = result.wall_depth.max(x - 500.0);
                }
                if matches!(scene, Scene::PlatformEdge | Scene::PlatformLanding)
                    && x.abs() < 350.0
                    && z.abs() < 1800.0
                    && y < 750.0
                {
                    result.platform_depth = result.platform_depth.max(y + 250.0);
                }
            }
            for (axis, value) in rebuilt.pose.into_iter().enumerate() {
                let angle = (f64::from(value) + 180.0).rem_euclid(360.0) - 180.0;
                if axis == 0 {
                    result.max_roll = result.max_roll.max(angle.abs());
                } else {
                    result.max_pitch = result.max_pitch.max(angle.abs());
                }
                if tick > 0 {
                    result.max_step = result.max_step.max(
                        ((f64::from(value - last[axis]) + 180.0).rem_euclid(360.0) - 180.0).abs(),
                    );
                }
                last[axis] = value;
            }
            [result.end_x, result.end_y, result.end_z] = rebuilt.origin;
            assert!(rebuilt.points.into_iter().flatten().all(f32::is_finite));
        }
        result
    };
    if probe_angles {
        probe_history::with_probe_angles(policy, transport, work)
    } else {
        probe_history::with_transport(policy, transport, work)
    }
}

#[test]
#[ignore = "probe history steering, trick launch, finite platform and wall boundary sweep"]
fn report_probe_history_boundaries() {
    report_boundaries(Transport::World, false, "nfm-probe-history-boundaries.csv");
}

#[test]
#[ignore = "same boundary sweep with deformation transported in the rigid body frame"]
fn report_probe_history_body_boundaries() {
    report_boundaries(
        Transport::Body,
        false,
        "nfm-probe-history-body-boundaries.csv",
    );
}

fn report_boundaries(transport: Transport, probe_angles: bool, output: &str) {
    let mut csv = String::from(
        "scene,hz,policy,contact_steps,reflections,max_roll,max_pitch,max_step,wall_depth,platform_depth,max_probe_start_axis_gap,max_residual,max_removed,end_x,end_y,end_z\n",
    );
    for hz in [21, 60, 120, 240] {
        let interval = (hz / 20).max(1);
        let mut policies = vec![
            (
                "fresh".into(),
                Policy::Periodic {
                    interval: 1,
                    phase: 0,
                },
            ),
            (
                "relaxed".into(),
                Policy::Relaxed {
                    elapsed: LEGACY_UPDATES_PER_SECOND / f32::from(u16::try_from(hz).unwrap()),
                },
            ),
            ("continuous".into(), Policy::Continuous),
        ];
        for phase in 0..interval {
            policies.push((
                format!("periodic-{phase}"),
                Policy::Periodic { interval, phase },
            ));
        }
        for scene in [
            Scene::Wall,
            Scene::PlatformEdge,
            Scene::PlatformLanding,
            Scene::SteerRamp,
            Scene::TrickRamp,
        ] {
            for (label, policy) in &policies {
                let (m, h) = run(scene, hz, *policy, transport, probe_angles);
                let residual = h.iter().map(|s| s.residual).fold(0.0, f64::max);
                let removed = h.iter().map(|s| s.reset).fold(0.0, f64::max);
                writeln!(
                    csv,
                    "{},{hz},{label},{},{},{},{},{},{},{},{},{residual},{removed},{},{},{}",
                    scene.name(),
                    m.contacts,
                    m.reflections,
                    m.max_roll,
                    m.max_pitch,
                    m.max_step,
                    m.wall_depth,
                    m.platform_depth,
                    m.probe_gap,
                    m.end_x,
                    m.end_y,
                    m.end_z
                )
                .unwrap();
            }
        }
    }
    std::fs::write(std::env::temp_dir().join(output), csv).unwrap();
}

#[test]
fn probe_history_replay_requires_restoring_the_predictor_state() {
    let hz = 120;
    let scene = Scene::SteerRamp;
    let mut sim = scene.start(hz);
    probe_history::with_policy(
        Policy::Relaxed {
            elapsed: LEGACY_UPDATES_PER_SECOND / 120.0,
        },
        || {
            let step = |sim: &mut Simulation, tick| {
                let input = scene.input(tick, hz, sim.snapshot().cars[0].body.z);
                sim.step([input]);
                sim.snapshot()
            };
            for tick in 0..80 {
                step(&mut sim, tick);
            }
            let state = sim.snapshot();
            let predictor = probe_history::checkpoint();
            let expected: Vec<_> = (80..140).map(|tick| step(&mut sim, tick)).collect();
            sim.restore(&state);
            let missing: Vec<_> = (80..140).map(|tick| step(&mut sim, tick)).collect();
            assert_ne!(
                missing, expected,
                "simulation-only snapshots intentionally omit research predictor state"
            );
            sim.restore(&state);
            probe_history::restore(&predictor);
            let actual: Vec<_> = (80..140).map(|tick| step(&mut sim, tick)).collect();
            assert_eq!(actual, expected);
        },
    );
}

#[test]
#[ignore = "same boundary sweep with free compression measured from carried probes"]
fn report_probe_history_angle_boundaries() {
    report_boundaries(
        Transport::World,
        true,
        "nfm-probe-history-angle-boundaries.csv",
    );
}
