//! Observe one complete rebound, including the next ground contact, without
//! turning a cross-rate trajectory into a pass/fail target.
use super::{contacts::before_contact, *};
use crate::legacy_physics::contact_trace::assert_java_phases;

mod contact_projection;
mod flattening;
mod pitch_trace;

fn delta(before: f32, after: f32) -> f32 {
    (after - before + 180.0).rem_euclid(360.0) - 180.0
}

#[derive(Clone, Copy)]
struct Sample {
    physical: [f32; 2],
    visual: [f32; 2],
    velocity: [f32; 4],
    contact: bool,
    clearance: f64,
}

#[derive(Default)]
struct Bounce {
    started: bool,
    first_impact_angle: Option<[f32; 2]>,
    mean_upward_after_initial_impacts: f32,
    initial_impact_interval: f32,
    departed: bool,
    reflected: [bool; 4],
    elapsed: f32,
    physical_net: [f32; 2],
    physical_travel: [f32; 2],
    visual_net: [f32; 2],
    visual_travel: [f32; 2],
    clearance: f64,
    before_return_net: [f32; 2],
    before_return_travel: [f32; 2],
    last_initial_impact_angle: Option<[f32; 2]>,
}

impl Bounce {
    fn advance(&mut self, before: Sample, after: Sample, seconds: f32) -> bool {
        if !self.started && after.contact {
            self.first_impact_angle = Some(after.physical);
        }
        self.started |= after.contact;
        if !self.started {
            return false;
        }
        self.elapsed += seconds;
        if self.departed && after.contact {
            self.before_return_net = self.physical_net;
            self.before_return_travel = self.physical_travel;
        }
        for axis in 0..2 {
            let physical = delta(before.physical[axis], after.physical[axis]);
            let visual = delta(before.visual[axis], after.visual[axis]);
            self.physical_net[axis] += physical;
            self.physical_travel[axis] += physical.abs();
            self.visual_net[axis] += visual;
            self.visual_travel[axis] += visual.abs();
        }
        self.clearance = self.clearance.max(after.clearance);
        let was_complete = self.reflected.into_iter().all(|v| v);
        for (seen, velocity) in self.reflected.iter_mut().zip(after.velocity) {
            *seen |= velocity < 0.0;
        }
        if !was_complete && self.reflected.into_iter().all(|v| v) {
            self.last_initial_impact_angle = Some(before.physical);
            self.initial_impact_interval = self.elapsed - seconds;
            self.mean_upward_after_initial_impacts = -after.velocity.into_iter().sum::<f32>() / 4.0;
        }
        if self.departed && after.contact {
            return true;
        }
        self.departed |= self.reflected.into_iter().all(|v| v) && !after.contact;
        false
    }

    fn print(&self, name: &str, source: &str) {
        println!(
            "WHOLE_BOUNCE case={name} source={source} seconds={:.4} clearance_cm={:.2} physical_net={:?} physical_travel={:?} visual_net={:?} visual_travel={:?} before_return_net={:?} before_return_travel={:?} last_initial_impact_angle={:?} mean_upward_after_initial_impacts={:.5} initial_impact_interval={:.6}",
            self.elapsed,
            self.clearance,
            self.physical_net,
            self.physical_travel,
            self.visual_net,
            self.visual_travel,
            self.before_return_net,
            self.before_return_travel,
            self.last_initial_impact_angle,
            self.mean_upward_after_initial_impacts,
            self.initial_impact_interval
        );
    }
}

fn sample(car: &CarSnapshot, roof: i32) -> Sample {
    let mut observed = car.clone();
    if car.physics.capsized {
        observed.body.geometry.grat = roof + car.physics.squash;
    }
    let lowest = contacts::flat_ground_wheel_heights(&observed)
        .into_iter()
        .fold(f32::NEG_INFINITY, f32::max);
    Sample {
        physical: [car.physics.pxy, car.physics.pzy],
        visual: [car.body.xy, car.body.zy],
        velocity: car.physics.scy,
        contact: car.physics.wtouch,
        clearance: f64::from(250.0 - lowest),
    }
}

// These three fixtures stay upright during their first rebound; their source
// support offset is 44. Roof drops need their capsize/squash offset instead.
fn java_samples(csv: &str) -> Vec<Sample> {
    csv.lines()
        .map(|line| {
            let fields: Vec<_> = line.split(',').collect();
            let number = |i: usize| fields[i].parse::<f32>().unwrap();
            let (roll, pitch) = (number(8), number(9));
            let radians = |v: f32| f64::from(v) * std::f64::consts::PI / 180.0;
            let lowest = [-65.0_f64, 65.0, -65.0, 65.0]
                .into_iter()
                .zip([55.0, 55.0, -147.0, -147.0])
                .map(|(x, z)| {
                    f64::from(number(2))
                        + (x * radians(roll).sin() + 44.0 * radians(roll).cos())
                            * radians(pitch).cos()
                        - z * radians(pitch).sin()
                })
                .fold(f64::NEG_INFINITY, f64::max);
            Sample {
                physical: [roll, pitch],
                visual: [number(5), number(6)],
                velocity: std::array::from_fn(|i| {
                    f32::from_bits(u32::from_str_radix(fields[18 + i], 16).unwrap())
                }),
                contact: fields[11] == "1",
                clearance: 250.0 - lowest,
            }
        })
        .collect()
}

#[test]
#[ignore = "whole-bounce motion observations, not cross-rate acceptance limits"]
fn report_whole_bounce_rotation() {
    for (name, roll, pitch, csv) in [
        (
            "side",
            90.0,
            0.0,
            include_str!("../../../tests/fixtures/drop_side.csv"),
        ),
        (
            "combined",
            40.0,
            20.0,
            include_str!("../../../tests/fixtures/drop_combined.csv"),
        ),
        (
            "pitch60",
            0.0,
            60.0,
            include_str!("../../../tests/fixtures/drop_pitch60.csv"),
        ),
    ] {
        let mut bounce = Bounce::default();
        let mut complete = false;
        for pair in java_samples(csv).windows(2) {
            if bounce.advance(pair[0], pair[1], 1.0 / LEGACY_UPDATES_PER_SECOND) {
                complete = true;
                break;
            }
        }
        assert!(complete, "Java {name} did not complete a bounce");
        bounce.print(name, "Java");
        let base = contacts::definition();
        let initial = before_contact(&base, roll, pitch);
        for hz in [20, 21, 60, 120, 240] {
            let definition = base
                .clone()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(true);
            let bounce = simulate_bounce(&definition, &initial, false);
            bounce.print(name, &hz.to_string());
        }
    }
}

fn simulate_bounce(definition: &RaceDefinition, initial: &Snapshot, trace: bool) -> Bounce {
    let hz = definition.tick_hz();
    let roof = definition.cars()[0].spec().flipy;
    let mut sim = Simulation::from_definition(definition);
    sim.restore(initial);
    let mut bounce = Bounce::default();
    for tick in 0..hz * 3 {
        let before = sample(&sim.snapshot().cars[0], roof);
        sim.step([Input::NEUTRAL]);
        let after = sample(&sim.snapshot().cars[0], roof);
        if trace {
            println!(
                "BOUNCE_STEP hz={hz} tick={tick} contact={} roll={:.4} roll_change={:.4} vy={:?}",
                after.contact,
                after.physical[0],
                delta(before.physical[0], after.physical[0]),
                after.velocity
            );
        }
        if bounce.advance(before, after, 1.0 / hz as f32) {
            return bounce;
        }
    }
    panic!("{hz} Hz did not complete a bounce within three seconds");
}

#[test]
#[ignore = "bounded complete side-bounce per-step trace"]
fn trace_whole_side_bounce() {
    let base = contacts::definition();
    let initial = before_contact(&base, 90.0, 0.0);
    let definition = base
        .with_tick_hz(120)
        .unwrap()
        .with_experimental_scaling(true);
    simulate_bounce(&definition, &initial, true).print("side", "120");
}

#[test]
fn source_whole_bounce_rotation_matches_the_java_trace() {
    let csv = include_str!("../../../tests/fixtures/drop_side.csv");
    let mut expected = Bounce::default();
    let mut complete = false;
    for pair in java_samples(csv).windows(2) {
        if expected.advance(pair[0], pair[1], 1.0 / LEGACY_UPDATES_PER_SECOND) {
            complete = true;
            break;
        }
    }
    assert!(complete);
    // Independently check the observation window and distinguish net rotation
    // from travel/reversal. The source returns at roll -6 after reaching -13.
    assert_eq!(expected.physical_net, [-96.0, 0.0]);
    assert_eq!(expected.physical_travel, [110.0, 0.0]);
    assert_eq!(expected.before_return_net, [-103.0, 0.0]);
    assert_eq!(expected.before_return_travel, [103.0, 0.0]);
    let base = contacts::definition();
    let initial = before_contact(&base, 90.0, 0.0);
    let mut sim = Simulation::from_definition(&base);
    sim.restore(&initial);
    let mut actual = Bounce::default();
    for _ in 0..100 {
        let before = sample(&sim.snapshot().cars[0], base.cars()[0].spec().flipy);
        sim.step_legacy_reference([Input::NEUTRAL]);
        let after = sample(&sim.snapshot().cars[0], base.cars()[0].spec().flipy);
        if actual.advance(before, after, 1.0 / LEGACY_UPDATES_PER_SECOND) {
            assert_eq!(actual.physical_net, expected.physical_net);
            assert_eq!(actual.physical_travel, expected.physical_travel);
            assert_eq!(actual.visual_net, expected.visual_net);
            assert_eq!(actual.visual_travel, expected.visual_travel);
            assert_eq!(actual.before_return_net, expected.before_return_net);
            assert_eq!(actual.before_return_travel, expected.before_return_travel);
            assert_eq!(actual.elapsed, expected.elapsed);
            assert!((actual.clearance - expected.clearance).abs() < 0.01);
            return;
        }
    }
    panic!("source simulation did not complete the reference bounce");
}

#[test]
#[ignore = "test-only refinement to inspect the continuous bounce limit"]
fn report_bounce_refinement_limit() {
    let base = contacts::definition();
    let initial = before_contact(&base, 90.0, 0.0);
    for hz in [120, 240, 480, 960, 1920] {
        let definition = base
            .clone()
            .with_tick_hz(240)
            .unwrap()
            .with_experimental_scaling(true);
        let mut sim = Simulation::from_definition(&definition);
        sim.restore(&initial);
        // Diagnostic refinement only. Public race configuration remains 20–240 Hz.
        sim.world.resource_mut::<TickRate>().0 = hz;
        let mut bounce = Bounce::default();
        let mut complete = false;
        for _ in 0..hz * 3 {
            let before = sample(&sim.snapshot().cars[0], definition.cars()[0].spec().flipy);
            sim.step([Input::NEUTRAL]);
            let after = sample(&sim.snapshot().cars[0], definition.cars()[0].spec().flipy);
            if bounce.advance(before, after, 1.0 / hz as f32) {
                complete = true;
                break;
            }
        }
        assert!(complete, "{hz} Hz refinement did not complete");
        bounce.print("refinement", &hz.to_string());
    }
}

#[test]
fn source_bounce_phase_sensitivity_matches_java() {
    for line in include_str!("../../../tests/fixtures/landing_contact_phase.csv")
        .lines()
        .skip(1)
    {
        let fields: Vec<_> = line.split(',').collect();
        let number = |i: usize| fields[i].parse::<f64>().unwrap();
        let base = contacts::definition();
        let mut sim = Simulation::from_definition(&base);
        let entity = sim.entities[0];
        {
            let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
            body.y = 180.0 - fields[0].parse::<f32>().unwrap();
            body.xy = 90.0;
        }
        {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.pxy = 90.0;
            physics.scy = [136.0; 4];
            physics.mtouch = false;
            physics.wtouch = false;
        }
        let mut bounce = Bounce::default();
        let mut complete = false;
        for _ in 0..100 {
            let before = sample(&sim.snapshot().cars[0], base.cars()[0].spec().flipy);
            sim.step_legacy_reference([Input::NEUTRAL]);
            let after = sample(&sim.snapshot().cars[0], base.cars()[0].spec().flipy);
            if bounce.advance(before, after, 1.0 / LEGACY_UPDATES_PER_SECOND) {
                complete = true;
                break;
            }
        }
        assert!(complete, "{line}");
        assert_eq!(
            f64::from(bounce.first_impact_angle.unwrap()[0]),
            number(1),
            "{line}"
        );
        assert_eq!(
            f64::from(bounce.last_initial_impact_angle.unwrap()[0]),
            number(2),
            "{line}"
        );
        assert!(
            (f64::from(bounce.mean_upward_after_initial_impacts) - number(3)).abs() < 0.0001,
            "{line}"
        );
        assert!(
            (bounce.initial_impact_interval - 1.0 / LEGACY_UPDATES_PER_SECOND).abs() < 0.000_001,
            "{line}"
        );
        // With the first pair reflected at 143 and gravity adding 7 before
        // the second pair reaches the floor at 150, the unchanged source
        // angle bonus predicts the measured outgoing mean directly.
        let bounce_base = f64::from(crate::legacy_physics::TORNADO.bounce) - 1.0;
        let first_up = 143.0 * (bounce_base + 1.0 / 3.0) - 7.0;
        let second_up =
            150.0 * (bounce_base + libm::sin(number(2) * std::f64::consts::PI / 180.0) / 3.0);
        assert!(
            (first_up.midpoint(second_up) - number(3)).abs() < 0.0001,
            "{line}"
        );
        assert!((bounce.clearance - number(4)).abs() < 0.01, "{line}");
        assert_eq!(f64::from(bounce.physical_travel[0]), number(5), "{line}");
    }
}

#[test]
#[ignore = "phase sensitivity with the same sampled incoming impact velocity"]
fn report_impact_phase_refinement() {
    let base = contacts::definition();
    for hz in [21, 120, 240, 960] {
        let definition = base
            .clone()
            .with_tick_hz(hz.min(240))
            .unwrap()
            .with_experimental_scaling(true);
        for gap in [14.0, 30.0, 60.0, 88.0, 110.0, 137.0, 142.0] {
            let mut sim = Simulation::from_definition(&definition);
            sim.world.resource_mut::<TickRate>().0 = hz;
            let entity = sim.entities[0];
            let h = LEGACY_UPDATES_PER_SECOND / hz as f32;
            {
                let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                body.y = 180.0 - gap * h;
                body.xy = 90.0;
            }
            {
                let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                physics.pxy = 90.0;
                physics.scy = [143.0 - 7.0 * h; 4];
                physics.mtouch = false;
                physics.wtouch = false;
            }
            let mut bounce = Bounce::default();
            let mut complete = false;
            for _ in 0..hz * 3 {
                let before = sample(&sim.snapshot().cars[0], definition.cars()[0].spec().flipy);
                sim.step([Input::NEUTRAL]);
                let after = sample(&sim.snapshot().cars[0], definition.cars()[0].spec().flipy);
                if bounce.advance(before, after, 1.0 / hz as f32) {
                    complete = true;
                    break;
                }
            }
            assert!(complete, "{hz} Hz phase={gap}");
            println!(
                "PHASE_REFINEMENT hz={hz} source_gap={gap} clearance_cm={:.3} first_roll={:.3} last_roll={:.3} mean_upward={:.5}",
                bounce.clearance,
                bounce.first_impact_angle.unwrap()[0],
                bounce.last_initial_impact_angle.unwrap()[0],
                bounce.mean_upward_after_initial_impacts
            );
        }
    }
}

#[test]
fn source_controlled_landing_matrix_matches_java() {
    use matrix_metrics::{Case, Metrics, Sample};
    let cases = Case::all();
    assert_eq!(cases.len(), 2160);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let cars: std::collections::BTreeMap<_, _> = [0, 3, 4, 13]
        .into_iter()
        .map(|id| {
            let text = std::fs::read_to_string(
                root.join(format!("{}.rad", crate::catalog::CAR_NAMES[id])),
            )
            .unwrap();
            (
                id,
                Arc::new(CarDefinition::from_rad(&text, crate::car::BUILTIN_SPECS[id]).unwrap()),
            )
        })
        .collect();
    let mut mismatches = std::collections::BTreeMap::<usize, (usize, String)>::new();
    for case in cases {
        let car = &cars[&case.car];
        let definition = RaceDefinition::new(case.track(), vec![car.clone()], 0).unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut initial = sim.snapshot();
        case.install(&mut initial.cars[0], false);
        sim.restore(&initial);
        let plane = case.plane();
        let mut metrics = Metrics::default();
        for tick in 1..=63 {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            let before = Sample::new(&sim.snapshot().cars[0], car.spec().flipy);
            sim.step_legacy_reference([Input::NEUTRAL]);
            let after = Sample::new(&sim.snapshot().cars[0], car.spec().flipy);
            metrics.observe(&before, &after, tick, 1100.0 / 53.0, plane, &[plane]);
            if !metrics.finite {
                break;
            }
        }
        let actual = metrics.fields();
        for (field, (a, b)) in actual.iter().zip(&case.reference).enumerate() {
            let matches = if a.is_empty() || b.is_empty() {
                a == b
            } else {
                let a = a.parse::<f64>().unwrap();
                let b = b.parse::<f64>().unwrap();
                (a - b).abs() < if field == 15 { 0.02 } else { 0.001 }
            };
            if !matches {
                let entry=mismatches.entry(field).or_insert((0,format!("car={} pose={} descent={} gap={} surface={} forward={} expected={b} actual={a}",case.car,matrix_metrics::POSE_NAMES[case.pose],case.descent,case.gap,matrix_metrics::SURFACE_NAMES[case.surface],case.forward)));
                entry.0 += 1;
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "source control mismatches by metric: {mismatches:#?}"
    );
}

fn slanted_simulation(hz: u32) -> Simulation {
    let case = matrix_metrics::Case::all()
        .into_iter()
        .find(|c| {
            c.car == 0
                && c.pose == 7
                && (c.descent - 80.0).abs() < f32::EPSILON
                && c.gap == 75
                && c.surface == 0
                && c.forward.abs() < f32::EPSILON
        })
        .unwrap();
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/models/2000tornados.rad"),
    )
    .unwrap();
    let car = Arc::new(CarDefinition::from_rad(&text, crate::car::BUILTIN_SPECS[0]).unwrap());
    let definition = RaceDefinition::new(case.track(), vec![car], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(true);
    let mut simulation = Simulation::from_definition(&definition);
    let mut initial = simulation.snapshot();
    case.install(&mut initial.cars[0], true);
    simulation.restore(&initial);
    simulation
}

fn slanted_step_trace(mode: &str) -> Vec<crate::legacy_physics::contact_trace::Sample> {
    use crate::legacy_physics::{Step, contact_trace};
    let hz = if mode == "source" || mode == "experimental_source_step" {
        21
    } else {
        120
    };
    let mut simulation = slanted_simulation(hz);
    let mut initial = simulation.snapshot();
    initial.cars[0].body.polygons = Arc::from([]);
    simulation.restore(&initial);
    let steps = if hz == 21 { 12 } else { 70 };
    contact_trace::capture(|| {
        for _ in 0..steps {
            simulation
                .world
                .get_mut::<VehiclePhysics>(simulation.entities[0])
                .unwrap()
                .power = 98.0;
            if mode == "source" {
                simulation.step_legacy_reference([Input::NEUTRAL]);
            } else if mode == "experimental_source_step" {
                simulation.step_with_timing(
                    &[Input::NEUTRAL],
                    Step::SOURCE.with_experimental_scaling(true),
                );
            } else {
                simulation.step([Input::NEUTRAL]);
            }
            let state = simulation.snapshot();
            let car = &state.cars[0];
            let grat = if car.physics.capsized {
                crate::car::BUILTIN_SPECS[0].flipy + car.physics.squash
            } else {
                car.body.geometry.grat
            };
            contact_trace::record("final", &car.physics, &car.body, grat, None);
        }
    })
}

#[test]
fn slanted_solver_phases_match_java_before_comparing_tick_rates() {
    let source = include_str!("../../../tests/fixtures/landing_steps.csv");
    assert_java_phases(source, &slanted_step_trace("source"));
}

fn contact_ticks(
    trace: &[crate::legacy_physics::contact_trace::Sample],
) -> impl Iterator<Item = &[crate::legacy_physics::contact_trace::Sample]> {
    trace
        .split_inclusive(|phase| phase.stage == "final")
        .inspect(|tick| {
            assert_eq!(tick.first().unwrap().stage, "entry", "missing tick entry");
            assert_eq!(
                tick.last().unwrap().stage,
                "final",
                "incomplete solver phase trace"
            );
        })
}

#[test]
fn contact_ledger_is_unchanged_by_extra_diagnostic_phases() {
    for mode in ["source", "experimental_source_step", "experimental_120"] {
        use crate::legacy_physics::{Step, contact_trace};
        // A complete level impact isolates the ledger/parser property from the
        // slanted observer's separate all-four-corners contact-wave criterion.
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
            .with_tick_hz(120)
            .unwrap()
            .with_experimental_scaling(true);
        let mut simulation = Simulation::from_definition(&definition);
        let mut initial = simulation.snapshot();
        initial.cars[0].body.y = 0.0;
        initial.cars[0].physics.scy = [100.0; 4];
        initial.cars[0].physics.wtouch = false;
        initial.cars[0].physics.mtouch = false;
        simulation.restore(&initial);
        let trace = contact_trace::capture(|| {
            for _ in 0..20 {
                match mode {
                    "source" => simulation.step_legacy_reference([Input::NEUTRAL]),
                    "experimental_source_step" => simulation.step_with_timing(
                        &[Input::NEUTRAL],
                        Step::SOURCE.with_experimental_scaling(true),
                    ),
                    _ => simulation.step([Input::NEUTRAL]),
                }
                let state = simulation.snapshot();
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
        let hz = if mode == "experimental_120" {
            120.0
        } else {
            1100.0 / 53.0
        };
        let (mut expected_impacts, mut expected_budget) = (Vec::new(), Vec::new());
        impact_ledger(
            mode,
            hz,
            &trace,
            &mut expected_impacts,
            &mut expected_budget,
        );
        let mut expanded = Vec::new();
        for phase in trace {
            expanded.push(phase.clone());
            if phase.stage == "free" {
                let mut observation = phase;
                observation.stage = "additional_observation";
                expanded.push(observation);
            }
        }
        let (mut actual_impacts, mut actual_budget) = (Vec::new(), Vec::new());
        impact_ledger(mode, hz, &expanded, &mut actual_impacts, &mut actual_budget);
        assert_eq!(actual_impacts, expected_impacts);
        assert_eq!(actual_budget, expected_budget);
    }
}

fn impact_ledger(
    mode: &str,
    hz: f64,
    trace: &[crate::legacy_physics::contact_trace::Sample],
    writer: &mut impl std::io::Write,
    budget: &mut impl std::io::Write,
) {
    let mut seen = 0_u8;
    let mean_v = |s: &crate::legacy_physics::contact_trace::Sample| {
        s.velocity.iter().map(|v| f64::from(*v)).sum::<f64>() / 4.0
    };
    let mut changes = [0.0; 4];
    let mut initial = 0.0;
    for (index, frame) in contact_ticks(trace).enumerate() {
        let phase = |name| {
            frame
                .iter()
                .find(|sample| sample.stage == name)
                .expect("missing named solver phase")
        };
        let (entry, free, collision, projected, reconstructed, final_state) = (
            phase("entry"),
            phase("free"),
            phase("collision"),
            phase("projected"),
            phase("reconstructed"),
            phase("final"),
        );
        if index == 0 {
            initial = mean_v(entry);
        }
        for (sum, change) in changes.iter_mut().zip([
            mean_v(free) - mean_v(entry),
            mean_v(collision) - mean_v(free),
            mean_v(projected) - mean_v(collision),
            mean_v(final_state) - mean_v(projected),
        ]) {
            *sum += change;
        }
        for wheel in 0..4 {
            let incoming = collision.velocity[wheel];
            let outgoing = projected.velocity[wheel];
            if incoming > 0.0 && outgoing < 0.0 {
                seen |= 1 << wheel;
                let mean = |s: &crate::legacy_physics::contact_trace::Sample| {
                    s.points[1].iter().sum::<f32>() / 4.0
                };
                let tick = index + 1;
                let time_ms = tick as f64 / hz * 1000.0;
                let [roll, pitch] = collision.pose;
                let free_y = free.points[1][wheel];
                let restitution = -outgoing / incoming;
                let impulse = outgoing - incoming;
                let projected_y = mean(projected);
                let reconstructed_y = mean(reconstructed);
                writeln!(writer,"{mode},{tick},{time_ms:.6},{wheel},{roll:.6},{pitch:.6},{free_y:.6},{incoming:.6},{outgoing:.6},{restitution:.6},{impulse:.6},{projected_y:.6},{reconstructed_y:.6}").unwrap();
            }
        }
        if seen == 15 {
            let end = mean_v(final_state);
            let reconstructed = initial + changes.iter().sum::<f64>();
            assert!(
                (end - reconstructed).abs() < 0.002,
                "{mode}: velocity ledger does not close"
            );
            writeln!(
                budget,
                "{mode},{},{initial:.6},{:.6},{:.6},{:.6},{:.6},{end:.6}",
                index + 1,
                changes[0],
                changes[1],
                changes[2],
                changes[3]
            )
            .unwrap();
            break;
        }
    }
    assert_eq!(seen, 15, "{mode}: incomplete initial contact wave");
}

#[test]
#[ignore = "phase-by-phase source and high-rate comparison, writes a bounded CSV in /tmp"]
fn report_slanted_contact_stages() {
    use std::io::Write;
    let path = std::env::temp_dir().join("nfm-slanted-steps.csv");
    let mut output = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(
        output,
        "mode,{}",
        crate::legacy_physics::contact_trace::HEADER
    )
    .unwrap();
    let mut ledger =
        std::io::BufWriter::new(std::fs::File::create(path.with_extension("impacts.csv")).unwrap());
    writeln!(ledger,"mode,tick,time_ms,wheel,roll,pitch,free_y,incoming,outgoing,restitution,impulse_y,mean_projected_y,mean_reconstructed_y").unwrap();
    let mut budget =
        std::io::BufWriter::new(std::fs::File::create(path.with_extension("budget.csv")).unwrap());
    writeln!(budget,"mode,last_tick,initial_mean_vy,free_change,traction_change,contact_change,post_change,final_mean_vy").unwrap();
    for mode in ["source", "experimental_source_step", "experimental_120"] {
        let trace = slanted_step_trace(mode);
        let hz = if mode == "experimental_120" {
            120.0
        } else {
            1100.0 / 53.0
        };
        impact_ledger(mode, hz, &trace, &mut ledger, &mut budget);
        for (index, tick) in contact_ticks(&trace).enumerate() {
            for sample in tick {
                writeln!(output, "{mode},{}", sample.row(index + 1)).unwrap();
            }
        }
    }
    println!("{}", path.display());
}

#[test]
fn gravity_reentry_and_speculative_projection_preserve_impulse_and_centroid_contracts() {
    let mut simulation = slanted_simulation(240);
    let depth = |state: &Snapshot| {
        matrix_metrics::support_heights(&state.cars[0], crate::car::BUILTIN_SPECS[0].flipy)
            .into_iter()
            .fold(250.0, f64::max)
            - 250.0
    };
    // Freeze the observed partial-contact state instead of requiring a later
    // integrator to revisit it along exactly the same three-second trajectory.
    let mut before = simulation.snapshot();
    let car = &mut before.cars[0];
    car.body.x = -29.120_926;
    car.body.y = 201.081_7;
    car.body.z = 21.793_377;
    car.body.xz = 0.0;
    car.body.xy = -1.154_169_6;
    car.body.zy = -4.401_601_3;
    car.physics.pxy = -1.091_712;
    car.physics.pzy = -4.401_601_3;
    car.physics.scy = [-0.113_016_07, -0.126_485_4, -0.716_154_4, -2.972_56];
    car.physics.mtouch = false;
    car.physics.wtouch = true;
    car.integration.ground_contact_time = 0.345_911_95;
    assert!(
        depth(&before) > 0.1,
        "saved separating patch must penetrate"
    );
    simulation.restore(&before);
    let phases =
        crate::legacy_physics::contact_trace::capture(|| simulation.step([Input::NEUTRAL]));
    let after = simulation.snapshot();
    let phase = |stage| phases.iter().find(|p| p.stage == stage).unwrap();
    let incoming = phase("collision");
    let projected = phase("projected");
    let rebuilt = crate::legacy_physics::contact_trace::assert_floor_repair(&phases);
    // Previously negative does not imply separating at the impact decision:
    // the gravity kick has already made both front channels positive.
    assert!(before.cars[0].physics.scy[0] < 0.0 && incoming.velocity[0] > 0.0);
    // The second front point is in Java's five-cm speculative reach. Its
    // projection moves it DOWN to the floor, invalidating any blanket rule
    // that the deepest rigid corner must move monotonically upward.
    assert!((245.0..250.0).contains(&incoming.points[1][1]));
    for wheel in [0, 1] {
        assert!(incoming.velocity[wheel] > 0.0);
        assert_eq!(projected.points[1][wheel].to_bits(), 250.0_f32.to_bits());
        let multiplier = (crate::car::BUILTIN_SPECS[0].bounce
            + ((crate::legacy_physics::sin(incoming.pose[0]).abs()
                + crate::legacy_physics::sin(incoming.pose[1]).abs())
                / 3.0)
                .min(0.4))
        .max(1.1);
        let expected = (1.0 - f64::from(multiplier)) * f64::from(incoming.velocity[wheel]);
        let roundoff =
            4.0 * f64::from(f32::EPSILON) * f64::from(incoming.velocity[wheel].abs().max(1.0));
        assert!((f64::from(projected.velocity[wheel]) - expected).abs() <= roundoff);
    }
    for axis in 0..3 {
        let mean = |v: [f32; 4]| v.into_iter().map(f64::from).sum::<f64>() / 4.0;
        assert!((mean(projected.points[axis]) - mean(rebuilt.points[axis])).abs() < 0.002);
    }
    println!(
        "SPECULATIVE_REENTRY depth_before={} depth_after={}",
        depth(&before),
        depth(&after)
    );
    simulation.restore(&before);
    simulation.step([Input::NEUTRAL]);
    assert_eq!(after, simulation.snapshot());
}

fn post_impact_free_state() -> Snapshot {
    let mut original = slanted_simulation(21);
    let mut start = original.snapshot();
    start.cars[0].body.polygons = Arc::from([]);
    original.restore(&start);
    original.step_legacy_reference([Input::NEUTRAL]);
    let mut post = original.snapshot();
    post.cars[0].body.y -= 1000.0;
    post
}

// Independent scalar-strain calculation for contact-free simulation steps.
// Yaw and translation cannot change relative vertical motion or the pair span.
fn expected_free_pose(car: &CarSnapshot, elapsed: f32) -> [f64; 2] {
    let geometry = car.body.geometry;
    let physics = &car.physics;
    let pair = |i: usize, j: usize, span: i32| {
        let dx = f64::from(geometry.keyx[j] - geometry.keyx[i]);
        let dz = f64::from(geometry.keyz[j] - geometry.keyz[i]);
        let roll = f64::from(physics.pxy).to_radians();
        let pitch = f64::from(physics.pzy).to_radians();
        let dy = dx * roll.sin() * pitch.cos() - dz * pitch.sin();
        let relative = f64::from(physics.scy[j]) - f64::from(physics.scy[i]);
        let span = f64::from(span);
        let shortening =
            -(2.0 * dy * relative + relative * relative * f64::from(elapsed)) / (span * span);
        let strong = shortening.clamp(0.0, 1.0).sqrt().asin().to_degrees();
        let weak = relative.abs().atan2(span).to_degrees().min(1.0);
        relative.signum() * strong.max(weak) * f64::from(elapsed)
    };
    let strongest = |a: f64, b: f64| if b.abs() > a.abs() { b } else { a };
    let roll = strongest(
        pair(0, 1, geometry.keyx[0].abs() + geometry.keyx[1].abs()),
        pair(2, 3, geometry.keyx[2].abs() + geometry.keyx[3].abs()),
    );
    let pitch = strongest(
        pair(0, 2, geometry.keyz[0].abs() + geometry.keyz[2].abs()),
        pair(1, 3, geometry.keyz[1].abs() + geometry.keyz[3].abs()),
    );
    [
        f64::from(physics.pxy) + roll,
        f64::from(physics.pzy) + pitch,
    ]
}

#[test]
fn partial_impact_free_rotation_follows_observed_compression_and_replays() {
    use crate::legacy_physics::Step;
    let post = post_impact_free_state();
    for divisions in [1_u16, 2, 6, 12, 24] {
        let mut simulation = slanted_simulation(120);
        simulation.restore(&post);
        let step = Step {
            authored_dt: 1.0 / f32::from(divisions),
            experimental_scaling: true,
            wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
            scheduled_roughness: false,
            java_bug_fixes: false,
        };
        for _ in 0..divisions {
            let previous = simulation.snapshot();
            simulation.step_with_timing(&[Input::NEUTRAL], step);
            let next = simulation.snapshot();
            assert!(!next.cars[0].physics.wtouch);
            let expected = expected_free_pose(&previous.cars[0], step.authored_dt);
            assert!((f64::from(next.cars[0].physics.pxy) - expected[0]).abs() < 0.001);
            assert!((f64::from(next.cars[0].physics.pzy) - expected[1]).abs() < 0.001);
        }
        let state = simulation.snapshot();
        simulation.restore(&post);
        for _ in 0..divisions {
            simulation.step_with_timing(&[Input::NEUTRAL], step);
        }
        assert_eq!(state, simulation.snapshot());
    }
}

#[test]
fn free_rotation_is_independent_of_world_position_and_heading() {
    use crate::legacy_physics::Step;
    let post = post_impact_free_state();
    let h = crate::race::LEGACY_UPDATES_PER_SECOND / 120.0;
    for (x, z) in [(0.0, 0.0), (20000.0, -30000.0), (-20000.0, 30000.0)] {
        for heading in [0.0, 37.5, 180.0, 271.25] {
            let mut initial = post.clone();
            let car = &mut initial.cars[0];
            car.body.x = x;
            car.body.z = z;
            car.body.xz = heading;
            let mut simulation = slanted_simulation(120);
            simulation.restore(&initial);
            simulation.step_with_timing(
                &[Input::NEUTRAL],
                Step::at(120).with_experimental_scaling(true),
            );
            let after = simulation.snapshot();
            let physics = &after.cars[0].physics;
            assert!(!physics.wtouch);
            let expected = expected_free_pose(&initial.cars[0], h);
            assert!((f64::from(physics.pxy) - expected[0]).abs() < 0.001);
            assert!((f64::from(physics.pzy) - expected[1]).abs() < 0.001);
        }
    }
}

#[test]
#[ignore = "isolate the free-motion response immediately after Java's first partial impact"]
fn report_post_impact_free_rotation_subdivision() {
    use crate::legacy_physics::{Step, contact_trace};
    let post = post_impact_free_state();
    for divisions in [1_u16, 2, 6, 12, 24] {
        let mut simulation = slanted_simulation(120);
        simulation.restore(&post);
        let step = Step {
            authored_dt: 1.0 / f32::from(divisions),
            experimental_scaling: true,
            wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
            scheduled_roughness: false,
            java_bug_fixes: false,
        };
        let trace = contact_trace::capture(|| {
            for _ in 0..divisions {
                simulation.step_with_timing(&[Input::NEUTRAL], step);
            }
        });
        assert!(
            trace
                .iter()
                .filter(|s| s.stage == "projected")
                .all(|s| !s.support[1])
        );
        let projected = trace.iter().find(|s| s.stage == "projected").unwrap();
        let aligned = trace.iter().find(|s| s.stage == "aligned").unwrap();
        let first_rate = std::array::from_fn::<_, 2, _>(|axis| {
            (aligned.pose[axis] - projected.pose[axis]) * f32::from(divisions)
        });
        let state = simulation.snapshot();
        let car = &state.cars[0];
        println!(
            "FREE_REFINEMENT subdivisions={divisions} first_roll_pitch_rate={first_rate:?} roll={:.6} pitch={:.6} mean_vy={:.6}",
            car.physics.pxy,
            car.physics.pzy,
            car.physics.scy.iter().sum::<f32>() / 4.0
        );
    }
}

#[test]
#[ignore = "paired neutral-landing rotation attribution, without fitted angle targets"]
fn report_stretch_landing_rotation() {
    use crate::legacy_physics::{WheelRotation, contact_trace};
    use std::fmt::Write;
    let mut csv = String::from(
        "case,incoming,hz,mode,tick,axis,i,j,free_q,combined_q,source,stretch,applied,roll_step,pitch_step,v0,v1,v2,v3,contact\n",
    );
    for (name, roll, pitch) in [
        ("rear20", 0.0, 20.0),
        ("side20", 20.0, 0.0),
        ("combined", 40.0, 20.0),
    ] {
        let base = contacts::definition();
        let mut initial = before_contact(&base, roll, pitch);
        for incoming in [40.0, 120.0, 220.0] {
            initial.cars[0].physics.scy.fill(incoming);
            for hz in [21, 120] {
                for rotation in [
                    WheelRotation::Compression,
                    WheelRotation::CompressionWithStretch,
                ] {
                    let definition = base
                        .clone()
                        .with_tick_hz(hz)
                        .unwrap()
                        .with_wheel_rotation(rotation);
                    let bounce = simulate_bounce(&definition, &initial, false);
                    bounce.print(&format!("{name}-{incoming}"), &format!("{hz}-{rotation:?}"));
                    let mut sim = Simulation::from_definition(&definition);
                    sim.restore(&initial);
                    for tick in 0..hz {
                        let before = sim.snapshot();
                        let mut phases = Vec::new();
                        let angles = contact_trace::capture_alignment(|| {
                            phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                        });
                        let state = sim.snapshot();
                        let a = &before.cars[0];
                        let b = &state.cars[0];
                        let v = phases
                            .iter()
                            .find(|p| p.stage == "probe_start")
                            .unwrap()
                            .velocity;
                        for pair in angles {
                            writeln!(csv,"{name},{incoming},{hz},{rotation:?},{tick},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                                pair.axis,pair.pair[0],pair.pair[1],pair.free_shortening,pair.combined_shortening,
                                pair.applied-pair.stretch,pair.stretch,pair.applied,
                                delta(a.physics.pxy,b.physics.pxy),delta(a.physics.pzy,b.physics.pzy),
                                v[0],v[1],v[2],v[3],b.physics.wtouch).unwrap();
                        }
                    }
                }
            }
        }
    }
    let path = std::env::temp_dir().join("nfm-stretch-landing-rotation.csv");
    std::fs::write(&path, csv).unwrap();
    println!("LANDING_ROTATION {}", path.display());
}
