//! Short, equal-duration comparisons that isolate local error from a full jump.
use super::*;
use crate::legacy_physics::Step;

const LOCATIONS: [(&str, f32); 7] = [
    ("entry", 19_300.0),
    ("steady10", 21_000.0),
    ("change30", 22_500.0),
    ("steady30", 23_200.0),
    ("change47", 23_750.0),
    ("steady47", 24_200.0),
    ("exit", 24_500.0),
];
const RATES: [u32; 5] = [21, 30, 60, 120, 240];

struct Window {
    phase: u32,
    name: &'static str,
    state: Snapshot,
}

fn windows(definition: &RaceDefinition) -> Vec<Window> {
    let mut windows = Vec::new();
    for phase in [0, 70, 140] {
        let mut simulation = approach(definition);
        let entity = simulation.entities[0];
        simulation.world.get_mut::<VehicleBody>(entity).unwrap().z += phase as f32;
        simulation
            .world
            .get_mut::<VehiclePhysics>(entity)
            .unwrap()
            .xtpower = 200;
        for (name, z) in LOCATIONS {
            while simulation.snapshot().cars[0].body.z < z {
                simulation.step_legacy_reference([Input::from_bits(Input::UP).unwrap()]);
                assert!(simulation.frame() < 100, "reference did not reach {name}");
            }
            windows.push(Window {
                phase,
                name,
                state: simulation.snapshot(),
            });
        }
    }
    windows
}

pub(super) fn run_window(
    definition: &RaceDefinition,
    state: &Snapshot,
    updates: u32,
    hz: Option<u32>,
    input: Input,
) -> Snapshot {
    let mut simulation = Simulation::from_definition(definition);
    simulation.restore(state);
    let input = [input];
    if let Some(hz) = hz {
        let step = f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(hz);
        let end = f64::from(updates);
        let mut elapsed = 0.0;
        while elapsed < end {
            // Clip only the final measurement step: every comparison ends at
            // the same physical time, rather than rounding to a nearby tick.
            let scale = step.min(end - elapsed);
            #[allow(clippy::cast_possible_truncation)]
            simulation.step_with_timing(
                &input,
                Step {
                    authored_dt: scale as f32,
                    ..Step::SOURCE
                }
                .with_experimental_scaling(definition.experimental_scaling())
                .with_java_bug_fixes(definition.java_bug_fixes())
                .with_scheduled_roughness(definition.scheduled_roughness()),
            );
            elapsed += scale;
        }
    } else {
        for _ in 0..updates {
            simulation.step_legacy_reference(input);
        }
    }
    simulation.snapshot()
}

/// Observe a production trajectory at the nearest complete configured tick.
/// Unlike `run_window`, this never adds a short final physics update solely
/// for measurement. Reports print the resulting timestamp beside the target.
pub(super) fn run_tick_window(
    definition: &RaceDefinition,
    state: &Snapshot,
    updates: u32,
    hz: Option<u32>,
    input: Input,
) -> Snapshot {
    let Some(hz) = hz else {
        return run_window(definition, state, updates, None, input);
    };
    let definition = definition.clone().with_tick_hz(hz).unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    simulation.restore(state);
    for _ in 0..window_ticks(updates, hz) {
        simulation.step([input]);
    }
    simulation.snapshot()
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Bounded diagnostic windows round a positive sample count to whole ticks"
)]
pub(super) fn window_ticks(updates: u32, hz: u32) -> u32 {
    (f64::from(updates) * f64::from(hz) / f64::from(LEGACY_UPDATES_PER_SECOND))
        .round()
        .max(1.0) as u32
}

pub(super) fn errors(actual: &CarSnapshot, reference: &CarSnapshot) -> [f32; 4] {
    let position = [
        actual.body.x - reference.body.x,
        actual.body.y - reference.body.y,
        actual.body.z - reference.body.z,
    ]
    .into_iter()
    .map(|v| v * v)
    .sum::<f32>()
    .sqrt();
    let velocity = actual
        .physics
        .scx
        .into_iter()
        .chain(actual.physics.scy)
        .chain(actual.physics.scz)
        .zip(
            reference
                .physics
                .scx
                .into_iter()
                .chain(reference.physics.scy)
                .chain(reference.physics.scz),
        )
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        / 12.0;
    let pitch = (actual.physics.pzy - reference.physics.pzy + 180.0).rem_euclid(360.0) - 180.0;
    [
        position,
        velocity.sqrt(),
        pitch.abs(),
        (actual.physics.speed - reference.physics.speed).abs(),
    ]
}

#[test]
#[ignore = "nearest-whole-tick ramp report; does not assert cross-rate parity"]
fn report_short_ramp_rates() {
    let definition = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    report_approach_contacts(&definition);
    let windows = windows(&definition);
    let input = Input::from_bits(Input::UP).unwrap();
    println!(
        "LOCAL phase window updates hz target_ms actual_ms position_error wheel_velocity_rms_error pitch_error speed_error support_diff"
    );
    for updates in [1, 2, 4] {
        let mut sums = [[0.0; 4]; RATES.len()];
        let mut refinements = [[0.0; 4]; RATES.len() - 1];
        for window in &windows {
            let reference = run_tick_window(&definition, &window.state, updates, None, input);
            let mut coarser = None;
            for (index, hz) in RATES.into_iter().enumerate() {
                let actual = run_tick_window(&definition, &window.state, updates, Some(hz), input);
                let actual = &actual.cars[0];
                if let Some(coarser) = &coarser {
                    for (sum, error) in refinements[index - 1]
                        .iter_mut()
                        .zip(errors(actual, coarser))
                    {
                        *sum += error;
                    }
                }
                coarser = Some(actual.clone());
                let reference = &reference.cars[0];
                let error = errors(actual, reference);
                assert!(error.into_iter().all(f32::is_finite));
                for (sum, value) in sums[index].iter_mut().zip(error) {
                    *sum += value;
                }
                let [position, velocity, pitch, speed] = error;
                let support = actual.physics.mtouch != reference.physics.mtouch;
                println!(
                    "LOCAL {} {} {updates} {hz} {:.6} {:.6} {position:.6} {velocity:.6} {pitch:.6} {speed:.6} {support}",
                    window.phase,
                    window.name,
                    f64::from(updates) * 1000.0 / f64::from(LEGACY_UPDATES_PER_SECOND),
                    f64::from(window_ticks(updates, hz)) * 1000.0 / f64::from(hz)
                );
            }
        }
        for (hz, sums) in RATES.into_iter().zip(sums) {
            let [position, velocity, pitch, speed] = sums.map(|sum| sum / windows.len() as f32);
            println!("MEAN {updates} {hz} {position:.6} {velocity:.6} {pitch:.6} {speed:.6}");
        }
        // Compare equal-duration runs to progressively finer configured runs,
        // independently of their agreement with the authored coarse update.
        for (rates, sums) in RATES.windows(2).zip(refinements) {
            let [position, velocity, pitch, speed] = sums.map(|sum| sum / windows.len() as f32);
            println!(
                "REFINEMENT {updates} {} {} {position:.6} {velocity:.6} {pitch:.6} {speed:.6}",
                rates[0], rates[1]
            );
        }
    }
}

/// Trace independent approaches as well as the shared-snapshot windows above.
/// This exposes accumulated contact/alignment feedback which restarting from a
/// source snapshot can hide. Samples are the first tick beyond each position;
/// their times and positions are printed so sampling error stays visible.
fn report_approach_contacts(definition: &RaceDefinition) {
    println!(
        "APPROACH clock event location seconds z pitch speed forward upward vertical_spread full_support wheel_support"
    );
    for hz in [None, Some(21), Some(120), Some(240)] {
        let definition = hz.map_or_else(
            || definition.clone(),
            |hz| definition.clone().with_tick_hz(hz).unwrap(),
        );
        let mut simulation = approach(&definition);
        let mut locations = LOCATIONS
            .into_iter()
            .chain([("beyond", 25_000.0)])
            .peekable();
        let clock = hz.map_or_else(|| "source".to_owned(), |hz| hz.to_string());
        let rate = hz.map_or(LEGACY_UPDATES_PER_SECOND, |hz| hz as f32);
        for tick in 1..=definition.tick_hz() * 5 {
            let before = simulation.snapshot();
            let before = &before.cars[0].physics;
            let reconciling = before.mtouch && before.skid == 2;
            let input = [Input::from_bits(Input::UP).unwrap()];
            if hz.is_some() {
                simulation.step(input);
            } else {
                simulation.step_legacy_reference(input);
            }
            let state = simulation.snapshot();
            let car = &state.cars[0];
            let seconds = tick as f32 / rate;
            if reconciling {
                print_contact(&clock, "reset", "-", seconds, car);
            }
            while let Some(&(name, z)) = locations.peek()
                && car.body.z >= z
            {
                print_contact(&clock, "sample", name, seconds, car);
                locations.next();
            }
            if locations.peek().is_none() {
                break;
            }
        }
        assert!(locations.peek().is_none(), "{clock} approach did not exit");
    }
}

fn print_contact(clock: &str, event: &str, name: &str, seconds: f32, car: &CarSnapshot) {
    let physics = &car.physics;
    let forward = physics.scz.iter().sum::<f32>() / 4.0;
    let upward = -physics.scy.iter().sum::<f32>() / 4.0;
    let vertical_spread = physics.scy.into_iter().fold(f32::NEG_INFINITY, f32::max)
        - physics.scy.into_iter().fold(f32::INFINITY, f32::min);
    println!(
        "APPROACH {clock} {event} {name} {seconds:.6} {:.6} {:.6} {:.6} {forward:.6} {upward:.6} {vertical_spread:.6} {} {}",
        car.body.z, physics.pzy, physics.speed, physics.mtouch, physics.wtouch
    );
}
