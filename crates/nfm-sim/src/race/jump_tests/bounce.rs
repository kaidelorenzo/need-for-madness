//! Observe one complete rebound, including the next ground contact, without
//! turning a cross-rate trajectory into a pass/fail target.
use super::{contacts::before_contact, *};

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

mod matrix_metrics {
    // Shared test-only observations also used by nfm-content's runtime matrix.
    use crate as nfm_sim;
    include!("../../../tests/support/landing.rs");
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

#[test]
#[ignore = "per-stage slanted contact diagnostics; writes a bounded TSV in /tmp"]
fn report_slanted_contact_stages() {
    use std::io::Write;
    let path = std::env::temp_dir().join("nfm-slanted-contact.tsv");
    let mut output = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(
        output,
        "hz\ttick\tbefore\tcorrection\tafter\tvy\tfree\tprojected\treconstructed"
    )
    .unwrap();
    for hz in [21, 60, 120, 240] {
        let mut simulation = slanted_simulation(hz);
        let trace = crate::legacy_physics::contact_trace::capture(|| {
            for _ in 0..hz * 3 {
                simulation.step([Input::NEUTRAL]);
            }
        });
        for (tick, s) in trace.into_iter().enumerate() {
            writeln!(
                output,
                "{hz}\t{}\t{:?}\t{:?}\t{:?}\t{:?}\t{:?}\t{:?}\t{:?}",
                tick + 1,
                s.before,
                s.correction,
                s.after,
                s.vertical_velocity,
                s.free,
                s.projected,
                s.reconstructed
            )
            .unwrap();
        }
    }
    println!("{}", path.display());
}

#[test]
fn a_separating_supported_corner_does_not_amplify_its_penetration() {
    let mut simulation = slanted_simulation(240);
    let depth = |state: &Snapshot| {
        matrix_metrics::support_heights(&state.cars[0], crate::car::BUILTIN_SPECS[0].flipy)
            .into_iter()
            .fold(250.0, f64::max)
            - 250.0
    };
    let mut checked = false;
    for _ in 0..720 {
        let before = simulation.snapshot();
        let physics = &before.cars[0].physics;
        if physics.wtouch
            && physics.scy.iter().all(|v| *v < 0.0)
            && physics.pxy.abs() < 10.0
            && physics.pzy.abs() < 10.0
            && depth(&before) > 0.1
        {
            simulation.step([Input::NEUTRAL]);
            let after = simulation.snapshot();
            assert!(
                depth(&after) <= depth(&before) + 0.01,
                "separating corner penetration grew from {} to {} cm",
                depth(&before),
                depth(&after)
            );
            simulation.restore(&before);
            simulation.step([Input::NEUTRAL]);
            assert_eq!(after, simulation.snapshot());
            checked = true;
        } else {
            simulation.step([Input::NEUTRAL]);
        }
    }
    assert!(
        checked,
        "saved landing did not reach the separating partial-contact state"
    );
}
