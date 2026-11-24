//! Match ramp-entry and launch states to separate controls from physics timing.
use super::*;
use nfm_sim::race::{PlayerId, Snapshot};

const DRIVER: PlayerId = PlayerId(6);
const RATES: [u32; 2] = [21, 120];

struct Run {
    hz: u32,
    entry: Snapshot,
    launch: Snapshot,
    inputs: Vec<Input>,
}

fn definition(hz: u32, predictive: bool) -> RaceDefinition {
    garden_definition(
        hz,
        0,
        usize::from(DRIVER.0),
        racing_ramp_profile(predictive),
    )
}

fn record(definition: &RaceDefinition, predictive: bool) -> Run {
    let hz = definition.tick_hz();
    let driver = usize::from(DRIVER.0);
    let mut sim = garden_start(definition, driver, 40.0, 70);
    let mut entry = None;
    let mut launch = None;
    let mut brakes = None;
    let mut inputs = Vec::new();
    for tick in 1..=hz * 30 {
        crate::traffic::advance(&mut sim);
        let state = sim.snapshot();
        let car = &state.cars[driver];
        let input = sim.simulation().last_inputs()[driver];
        if launch.is_some() {
            inputs.push(input);
        } else if car.body.z >= 9500.0 {
            entry.get_or_insert_with(|| state.clone());
            if input.pressed(Input::DOWN) {
                let (_, last) = brakes.get_or_insert((tick, tick));
                *last = tick;
            }
            if !(car.physics.wtouch || car.physics.mtouch) {
                println!(
                    "RAMP_LAUNCH hz={hz} period={} predictive={predictive} brake_ticks={brakes:?} tick={tick} pos={:?} velocity={:?}",
                    definition.ai_planning_interval_ticks(),
                    car.world_pose().position,
                    nfm_sim::world::velocity(car.physics.motion_velocity()),
                );
                launch = Some(state.clone());
            }
        }
        if car.progress.next_checkpoint > 0 || car.progress.eliminated_at.is_some() {
            println!(
                "RAMP_OUTCOME hz={hz} period={} predictive={predictive} tick={tick} checkpoint={} wasted={}",
                definition.ai_planning_interval_ticks(),
                car.progress.next_checkpoint,
                car.progress.eliminated_at.is_some(),
            );
            break;
        }
    }
    Run {
        hz,
        entry: entry.expect("run-up entry"),
        launch: launch.expect("ramp launch"),
        inputs,
    }
}

fn restore_motion(
    definition: &RaceDefinition,
    source: &Snapshot,
) -> nfm_sim::rollback::RollbackState {
    // The test steps just one car's captured physics and RNG. Planning
    // deadlines from the source rate do not belong to the destination clock.
    let mut state = source.clone();
    state.planning = Simulation::from_definition(definition).snapshot().planning;
    crate::traffic::restored(definition, state)
}

fn throttle(definition: &RaceDefinition, source: &Run) {
    let hz = definition.tick_hz();
    let sim = restore_motion(definition, &source.entry);
    let mut motion = sim.simulation().forecast(DRIVER).unwrap();
    let up = Input::from_bits(Input::UP).unwrap();
    for tick in 1..=hz * 3 {
        motion.step(up);
        if !(motion.dynamics().wtouch || motion.dynamics().mtouch) {
            println!(
                "RAMP_THROTTLE entry_hz={} hz={hz} history={} elapsed_ticks={tick} pos={:?} velocity={:?}",
                source.hz,
                definition.contact_history(),
                motion.position(),
                nfm_sim::world::velocity(motion.dynamics().motion_velocity()),
            );
            return;
        }
    }
    panic!("throttle run did not leave the ramp");
}

fn flight(definition: &RaceDefinition, source: &Run, inputs: Option<&Run>) {
    let hz = definition.tick_hz();
    let sim = restore_motion(definition, &source.launch);
    let mut motion = sim.simulation().forecast(DRIVER).unwrap();
    let mut support = None;
    let mut wall = None;
    for tick in 0..hz * 3 {
        let input = inputs.map_or(Input::NEUTRAL, |run| {
            // Sample the source's held input at the destination tick midpoint.
            let index = ((2 * tick + 1) * run.hz / (2 * hz)) as usize;
            run.inputs.get(index).copied().unwrap_or(Input::NEUTRAL)
        });
        motion.step(input);
        let sample = || (tick + 1, motion.position(), motion.dynamics().hitmag);
        if motion.dynamics().wtouch || motion.dynamics().mtouch {
            support.get_or_insert_with(sample);
        }
        if motion.wall_contact() {
            wall = Some(sample());
            break;
        }
        // Include the short transition back to the road. Recorded controls
        // may have been issued in a different contact state during that phase.
        if support.is_some_and(|(first, _, _)| tick + 1 >= first + hz / 2) {
            break;
        }
    }
    println!(
        "RAMP_FLIGHT launch_hz={} input_hz={:?} hz={hz} support={support:?} wall={wall:?}",
        source.hz,
        inputs.map(|run| run.hz),
    );
}

#[test]
#[ignore = "compare Garden takeoff and near-landing behavior with matched state and controls"]
fn report_garden_racing_ramp_rates() {
    for predictive in [false, true] {
        println!("RAMP_MATRIX predictive={predictive}");
        let runs = RATES.map(|hz| record(&definition(hz, predictive), predictive));
        for hz in RATES {
            let definition = definition(hz, predictive);
            for source in &runs {
                if !predictive {
                    throttle(&definition, source);
                }
                for controls in [None, Some(&runs[0]), Some(&runs[1])] {
                    flight(&definition, source, controls);
                }
            }
        }
        if !predictive {
            for hz in [21, 60, 120, 240] {
                throttle(&definition(hz, false).with_contact_history(false), &runs[1]);
                if !RATES.contains(&hz) {
                    throttle(&definition(hz, false), &runs[1]);
                }
            }
        }
    }
}

#[test]
#[ignore = "observe how AI planning cadence changes the live Garden run-up"]
fn report_garden_ramp_planning_period() {
    for (hz, period) in [(21, 1), (21, 2), (120, 1), (120, 3), (120, 6), (120, 12)] {
        let definition = definition(hz, false)
            .with_ai_planning_interval(Some(period))
            .unwrap();
        record(&definition, false);
    }
}
