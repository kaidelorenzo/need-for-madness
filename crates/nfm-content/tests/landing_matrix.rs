//! Descriptive real-simulation comparison. Endpoint differences are not failures.
#[path = "../../nfm-sim/tests/support/landing.rs"]
mod landing;
#[path = "../../nfm-sim/tests/support/motion.rs"]
mod motion;
#[path = "support/landing_summary.rs"]
mod summary;
use ggrs::{GameStateCell, GgrsRequest, InputStatus};
use landing::{Case, METRIC_HEADER, Metrics, POSE_NAMES, Plane, SURFACE_NAMES, Sample};
use nfm_content::Catalog;
use nfm_sim::{
    car::CarDefinition,
    definition::RaceDefinition,
    input::Input,
    legacy_physics::WheelRotation,
    race::{Simulation, Snapshot, Track},
    rollback::RollbackState,
};
use std::{
    collections::BTreeMap,
    io::{BufWriter, Write},
    sync::Arc,
};

fn load(simulation: Simulation, start: &Snapshot) -> RollbackState {
    let cell = GameStateCell::default();
    cell.save(
        i32::try_from(start.frame).unwrap(),
        Some(start.clone()),
        Some(u128::from(start.digest())),
    );
    let mut state = RollbackState::new(simulation);
    state
        .apply(vec![GgrsRequest::LoadGameState {
            cell,
            frame: i32::try_from(start.frame).unwrap(),
        }])
        .unwrap();
    state
}
fn advance(state: &mut RollbackState, input: Input) {
    state
        .apply(vec![GgrsRequest::AdvanceFrame {
            inputs: vec![(input, InputStatus::Confirmed)],
        }])
        .unwrap();
}
fn observe_motion(
    motion_history: &mut motion::MotionTrace,
    alarm: &mut String,
    state: &Snapshot,
    input: Input,
) {
    if alarm.is_empty()
        && let Err(message) = motion_history.observe(state, &state.cars[0], input)
    {
        *alarm = message.lines().next().unwrap().replace('\t', " ");
    }
}
struct Scenario<'a> {
    family: &'static str,
    model: &'a str,
    pose: &'a str,
    surface: &'a str,
    descent: f32,
    gap: u32,
    forward: f32,
}
fn metadata(case: &Scenario<'_>, mode: &str, hz: f64) -> Vec<String> {
    vec![
        case.family.into(),
        case.model.into(),
        case.pose.into(),
        case.descent.to_string(),
        case.gap.to_string(),
        case.surface.into(),
        case.forward.to_string(),
        mode.into(),
        hz.to_string(),
    ]
}
const RESPONSES: [(&str, bool, WheelRotation); 3] = [
    ("ordinary", false, WheelRotation::Compression),
    ("experimental", true, WheelRotation::Compression),
    (
        "compression_with_stretch",
        true,
        WheelRotation::CompressionWithStretch,
    ),
];
fn outcome(metrics: &Metrics) -> &'static str {
    if metrics.first.is_none() {
        "no_contact"
    } else if metrics.returned {
        "cycle"
    } else if metrics.departed {
        "departed"
    } else {
        "supported"
    }
}
fn output(
    writer: &mut impl Write,
    mut meta: Vec<String>,
    metrics: &Metrics,
    alarm: &str,
    status: &str,
) {
    meta.extend(metrics.fields());
    meta.push(alarm.to_owned());
    meta.push(status.to_owned());
    writeln!(writer, "{}", meta.join("\t")).unwrap();
}
fn controlled(
    case: &Case,
    car: &Arc<CarDefinition>,
    hz: u32,
    experimental: bool,
    rotation: WheelRotation,
    trace_alarm: bool,
) -> (Metrics, String) {
    let definition = RaceDefinition::new(case.track(), vec![car.clone()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(experimental)
        .with_wheel_rotation(rotation);
    let simulation = Simulation::from_definition(&definition);
    let mut start = simulation.snapshot();
    case.install(&mut start.cars[0], true);
    let mut state = load(simulation, &start);
    let mut motion_history = motion::MotionTrace::new(hz);
    let mut alarm = String::new();
    let mut metrics = Metrics::default();
    observe_motion(&mut motion_history, &mut alarm, &start, Input::NEUTRAL);
    let plane = case.plane();
    for tick in 1..=hz * 3 {
        let before = Sample::new(&state.snapshot().cars[0], car.spec().flipy);
        advance(&mut state, Input::NEUTRAL);
        let snapshot = state.snapshot();
        let after = Sample::new(&snapshot.cars[0], car.spec().flipy);
        if trace_alarm {
            if alarm.is_empty()
                && let Err(message) =
                    motion_history.observe(&snapshot, &snapshot.cars[0], Input::NEUTRAL)
            {
                eprintln!("{message}");
                message.lines().next().unwrap().clone_into(&mut alarm);
            }
        } else {
            observe_motion(&mut motion_history, &mut alarm, &snapshot, Input::NEUTRAL);
        }
        metrics.observe(&before, &after, tick, f64::from(hz), plane, &[plane]);
        if !metrics.finite {
            break;
        }
    }
    (metrics, alarm)
}
fn ramp_track(id: usize) -> Track {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let mut track = Track::parse_stage(&format!("set({id},0,9000,0)\nchk(40,0,1000000,0)"), |id| {
        let name = nfm_sim::catalog::OBJECT_NAMES[id - 10];
        let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
        Ok(Arc::new(
            nfm_sim::model::Model::parse_object(&source).unwrap(),
        ))
    })
    .unwrap();
    track.repairs.clear();
    track
}
fn planes(track: &Track) -> Vec<Plane> {
    track
        .trackers
        .iter()
        .filter(|t| t.xy.abs() != 90 && t.zy.abs() != 90)
        .map(|t| Plane {
            x: f64::from(t.x),
            y: f64::from(t.y),
            z: f64::from(t.z),
            xy: f64::from(t.xy),
            zy: f64::from(t.zy),
            radx: f64::from(t.radx),
            radz: f64::from(t.radz),
            rady: f64::from(t.rady),
        })
        .collect()
}
fn ramp(
    car: &Arc<CarDefinition>,
    track: &Track,
    hz: u32,
    experimental: bool,
    rotation: WheelRotation,
    entry: [f32; 3],
) -> (Metrics, String, &'static str) {
    let [speed, phase, x] = entry;
    let definition = RaceDefinition::new(track.clone(), vec![car.clone()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(experimental)
        .with_wheel_rotation(rotation);
    let simulation = Simulation::from_definition(&definition);
    let mut start = simulation.snapshot();
    let vehicle = &mut start.cars[0];
    vehicle.body.x = x;
    vehicle.body.z = 5000.0 + phase;
    vehicle.physics.speed = speed;
    vehicle.physics.scz = [speed; 4];
    vehicle.physics.power = 98.0;
    vehicle.physics.xtpower = 200;
    vehicle.physics.mtouch = true;
    vehicle.physics.wtouch = true;
    let mut state = load(simulation, &start);
    let input = Input::from_bits(Input::UP).unwrap();
    let mut motion_history = motion::MotionTrace::new(hz);
    let mut alarm = String::new();
    let mut metrics = Metrics::default();
    let supports = planes(track);
    let mut plane = Plane {
        x: 0.0,
        y: 250.0,
        z: 0.0,
        xy: 0.0,
        zy: 0.0,
        radx: f64::INFINITY,
        radz: f64::INFINITY,
        rady: f64::INFINITY,
    };
    let mut launched = false;
    let mut landed_at = None;
    observe_motion(&mut motion_history, &mut alarm, &start, input);
    for tick in 1..=hz * 9 {
        let before = Sample::new(&state.snapshot().cars[0], car.spec().flipy);
        advance(&mut state, input);
        let snapshot = state.snapshot();
        let vehicle = &snapshot.cars[0];
        let after = Sample::new(vehicle, car.spec().flipy);
        if !after.finite() {
            metrics.finite = false;
            observe_motion(&mut motion_history, &mut alarm, &snapshot, input);
            break;
        }
        observe_motion(&mut motion_history, &mut alarm, &snapshot, input);
        launched |= vehicle.body.z > 8400.0 && vehicle.body.y < 180.0 && !vehicle.physics.wtouch;
        if launched && landed_at.is_none() && after.contact {
            landed_at = Some(tick);
            let mut height = 250.0;
            for support in &supports {
                for point in after.points {
                    if support.contains(point) {
                        let y = point[1]
                            + support.normal_clearance(point)
                                * (1.0
                                    + support.xy.to_radians().tan().powi(2)
                                    + support.zy.to_radians().tan().powi(2))
                                .sqrt();
                        if y < height {
                            height = y;
                            plane = *support;
                        }
                    }
                }
            }
        }
        if let Some(start_tick) = landed_at {
            metrics.observe(
                &before,
                &after,
                tick - start_tick + 1,
                f64::from(hz),
                plane,
                &supports,
            );
            if tick - start_tick >= hz * 3 || !metrics.finite {
                break;
            }
        }
    }
    (
        metrics,
        alarm,
        if !launched {
            "no_launch"
        } else if landed_at.is_none() {
            "no_landing"
        } else {
            "landing"
        },
    )
}

fn write_controlled(writer: &mut impl Write, cars: &BTreeMap<usize, Arc<CarDefinition>>) -> usize {
    let mut rows = 0;
    for case in Case::all() {
        let scenario = Scenario {
            family: "controlled",
            model: nfm_sim::catalog::CAR_NAMES[case.car],
            pose: POSE_NAMES[case.pose],
            surface: SURFACE_NAMES[case.surface],
            descent: case.descent,
            gap: case.gap,
            forward: case.forward,
        };
        let mut row = metadata(&scenario, "Java", 1100.0 / 53.0);
        row.extend(case.reference.clone());
        row.push(String::new());
        row.push(
            if case.reference[0].is_empty() {
                "no_contact"
            } else if case.reference[14] == "1" {
                "cycle"
            } else if case.reference[13] == "1" {
                "departed"
            } else {
                "supported"
            }
            .into(),
        );
        writeln!(writer, "{}", row.join("\t")).unwrap();
        rows += 1;
        for hz in [21, 60, 120, 240] {
            for (name, experimental, rotation) in RESPONSES {
                let (metrics, alarm) =
                    controlled(&case, &cars[&case.car], hz, experimental, rotation, false);
                output(
                    writer,
                    metadata(&scenario, name, f64::from(hz)),
                    &metrics,
                    &alarm,
                    outcome(&metrics),
                );
                rows += 1;
            }
        }
    }
    rows
}
fn write_ramps(writer: &mut impl Write, cars: &BTreeMap<usize, Arc<CarDefinition>>) -> usize {
    let mut rows = 0;
    for id in [26, 29] {
        let track = ramp_track(id);
        for (&car_id, car) in cars {
            for hz in [21, 60, 120, 240] {
                for (name, experimental, rotation) in RESPONSES {
                    let full_speed = f32::from(u16::try_from(car.spec().swits[2]).unwrap());
                    for speed in [120.0, full_speed] {
                        for (line, x) in [("center", 0.0), ("edge", 450.0)] {
                            for phase in [0_u16, 30, 60] {
                                let (metrics, alarm, status) = ramp(
                                    car,
                                    &track,
                                    hz,
                                    experimental,
                                    rotation,
                                    [speed, f32::from(phase), x],
                                );
                                let scenario = Scenario {
                                    family: "authored-ramp",
                                    model: nfm_sim::catalog::CAR_NAMES[car_id],
                                    pose: line,
                                    surface: if id == 26 { "ramp30" } else { "table15" },
                                    descent: 0.0,
                                    gap: u32::from(phase),
                                    forward: speed,
                                };
                                output(
                                    writer,
                                    metadata(&scenario, name, f64::from(hz)),
                                    &metrics,
                                    &alarm,
                                    status,
                                );
                                rows += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    rows
}
#[test]
#[ignore = "write a descriptive cross-car/rate/surface matrix; not endpoint acceptance budgets"]
fn report_landing_comparison_matrix() {
    let path = std::env::var_os("NFM_LANDING_REPORT").map_or_else(
        || std::env::temp_dir().join("nfm-landing-matrix.tsv"),
        std::path::PathBuf::from,
    );
    let mut writer = BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(writer,"family\tcar\tpose\tdescent\tgap\tsurface\tforward\tmode\thz\t{}\tmotion_alarm\tscenario_status",METRIC_HEADER.replace(',',"\t")).unwrap();
    let catalog = Catalog::embedded();
    let cars = [0, 3, 4, 13]
        .into_iter()
        .map(|id| (id, catalog.car(nfm_sim::catalog::CAR_NAMES[id]).unwrap()))
        .collect();
    let rows = write_controlled(&mut writer, &cars) + write_ramps(&mut writer, &cars);
    writer.flush().unwrap();
    summary::write(&path);
    println!(
        "Landing comparison: {rows} rows written to {}",
        path.display()
    );
}

fn slanted_case() -> Case {
    Case::all()
        .into_iter()
        .find(|c| {
            c.car == 0
                && c.pose == 7
                && (c.descent - 80.0).abs() < f32::EPSILON
                && c.gap == 75
                && c.surface == 0
                && c.forward == 0.0
        })
        .unwrap()
}
#[test]
fn a_combined_pitch_and_roll_landing_does_not_invert_abruptly() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    let case = slanted_case();
    for hz in [21, 60, 120, 240] {
        let (_, alarm) = controlled(&case, &car, hz, true, WheelRotation::Compression, false);
        assert!(
            alarm.is_empty(),
            "Tornado pitch=25 roll=40 descent=80 gap=75, {hz} Hz: {alarm}"
        );
    }
}
// This resting-input landing starts with no imposed angular momentum. Multiple
// complete turns before its first recontact (or the three-second observation
// limit) are a motion failure, independently of rebound height or whether all
// four wheels leave support during a staggered rebound.
#[test]
fn a_neutral_slanted_landing_does_not_generate_multiple_turns() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    let case = slanted_case();
    for hz in [21, 60, 120, 240] {
        let (metrics, _) = controlled(&case, &car, hz, true, WheelRotation::Compression, false);
        assert!(metrics.first.is_some(), "{hz} Hz: fixture did not land");
        assert!(metrics.finite, "{hz} Hz: nonfinite landing state");
        assert!(
            metrics.travel.into_iter().all(|angle| angle < 360.0),
            "{hz} Hz: uncommanded first-rebound roll/pitch travel {:?}",
            metrics.travel
        );
    }
}
#[test]
#[ignore = "bounded trace of the saved coupled-axis landing alarm"]
fn trace_combined_landing_alarm() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    let case = slanted_case();
    for hz in [120, 240] {
        let _ = controlled(&case, &car, hz, true, WheelRotation::Compression, true);
    }
}

#[test]
fn a_sloped_landing_does_not_generate_a_quarter_turn_in_one_update() {
    let case = Case::all()
        .into_iter()
        .find(|c| {
            c.car == 0
                && c.pose == 1
                && c.surface == 3
                && c.gap == 75
                && (c.descent - 80.0).abs() < f32::EPSILON
                && (c.forward - 120.0).abs() < f32::EPSILON
        })
        .unwrap();
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for hz in [21, 60, 120, 240] {
        let (_, alarm) = controlled(&case, &car, hz, true, WheelRotation::Compression, false);
        assert!(alarm.is_empty(), "Tornado bank15 slope15, {hz} Hz: {alarm}");
    }
}

#[test]
fn a_coarse_nose_landing_on_a_slope_does_not_flip_instantly() {
    let case = Case::all()
        .into_iter()
        .find(|c| {
            c.car == 3
                && c.pose == 5
                && c.surface == 3
                && c.gap == 35
                && (c.descent - 220.0).abs() < f32::EPSILON
                && (c.forward - 120.0).abs() < f32::EPSILON
        })
        .unwrap();
    let car = Catalog::embedded().car("lescrab").unwrap();
    let (_, alarm) = controlled(&case, &car, 21, true, WheelRotation::Compression, true);
    assert!(alarm.is_empty(), "La Vita Crab nose45 slope15: {alarm}");
}

#[test]
#[ignore = "trace the newly observed 21 Hz combined-axis slope alarm; not an endpoint tuning target"]
fn trace_compression_with_stretch_low_rate_slope() {
    let case = Case::all()
        .into_iter()
        .find(|c| {
            c.car == 0
                && c.pose == 1
                && c.surface == 3
                && c.gap == 75
                && (c.descent - 220.0).abs() < f32::EPSILON
                && (c.forward - 120.0).abs() < f32::EPSILON
        })
        .unwrap();
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for rotation in [
        WheelRotation::Compression,
        WheelRotation::CompressionWithStretch,
    ] {
        let (metrics, alarm) = controlled(&case, &car, 21, true, rotation, true);
        eprintln!(
            "{rotation:?}: alarm={alarm:?} max_axis_step={:?} total_travel={:?}",
            metrics.max_step, metrics.travel
        );
    }
}
