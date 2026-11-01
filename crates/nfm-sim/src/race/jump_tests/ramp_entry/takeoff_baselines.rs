//! Separate source bug repairs from tick subdivision before comparing jump peaks.
use super::*;
use crate::legacy_physics::Step;

#[test]
#[ignore = "native-clock and source-repair controls for real dirt-ramp takeoff"]
fn report_takeoff_baselines() {
    let track = parse_track(include_str!("../../../../../../assets/stages/4.txt"));
    for (car_name, car) in playtest_report::cars() {
        for (mode, hz, timing) in [
            ("source", 21, Some(Step::SOURCE)),
            (
                "native_fixed",
                21,
                Some(Step::SOURCE.with_java_bug_fixes(true)),
            ),
            (
                "native_experimental",
                21,
                Some(
                    Step::SOURCE
                        .with_java_bug_fixes(true)
                        .with_experimental_scaling(true),
                ),
            ),
            ("configured21", 21, None),
            ("configured60", 60, None),
            ("configured120", 120, None),
            ("configured240", 240, None),
        ] {
            let definition = RaceDefinition::new(track.clone(), vec![car.clone()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let (height, airborne) = measure(&definition, timing, 2000.0);
            println!(
                "TAKEOFF_BASELINE car={car_name} mode={mode} peak_cm={height:.3} first_air={airborne:?}"
            );
        }
    }
}

fn measure(
    definition: &RaceDefinition,
    timing: Option<Step>,
    phase: f32,
) -> (f32, Option<(f64, f32, f32, f32)>) {
    let hz = definition.tick_hz();
    let mut sim = approach_state(
        definition,
        definition.cars()[0].spec().swits[2] as f32,
        phase,
        0.0,
        0.0,
    );
    let mut height = 0.0_f32;
    let mut airborne = None;
    for tick in 0..hz * 6 {
        let input = [Input::from_bits(Input::UP).unwrap()];
        if let Some(timing) = timing {
            sim.step_with_timing(&input, timing);
        } else {
            sim.step(input);
        }
        let state = sim.snapshot();
        let car = &state.cars[0];
        height = height.max(250.0 - car.body.y - car.body.geometry.grat as f32);
        if car.body.z > 11_200.0 && !car.physics.wtouch && airborne.is_none() {
            let rate = timing.map_or(f64::from(hz), |_| 1100.0 / 53.0);
            airborne = Some((
                f64::from(tick + 1) / rate,
                car.body.z,
                -car.physics.scy.iter().sum::<f32>() / 4.0,
                car.physics.pzy,
            ));
        }
        if airborne.is_some() && car.physics.wtouch {
            break;
        }
    }
    (height, airborne)
}

#[test]
#[ignore = "separate authored contact-phase sensitivity from systematic tick-rate differences"]
fn report_takeoff_phase_sensitivity() {
    let track = parse_track(include_str!("../../../../../../assets/stages/4.txt"));
    for (car_name, car) in playtest_report::cars() {
        for (mode, hz, timing) in [
            ("source", 21, Some(Step::SOURCE)),
            (
                "native_fixed",
                21,
                Some(Step::SOURCE.with_java_bug_fixes(true)),
            ),
            ("configured21", 21, None),
            ("configured120", 120, None),
            ("configured240", 240, None),
        ] {
            let definition = RaceDefinition::new(track.clone(), vec![car.clone()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let mut heights = Vec::new();
            for phase in 0_u16..12 {
                let phase = 2000.0 + f32::from(phase) * car.spec().swits[2] as f32 / 12.0;
                heights.push(measure(&definition, timing, phase).0);
            }
            println!(
                "TAKEOFF_PHASES car={car_name} mode={mode} min_cm={:.3} max_cm={:.3} mean_cm={:.3}",
                heights.iter().copied().fold(f32::INFINITY, f32::min),
                heights.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                heights.iter().map(|&v| f64::from(v)).sum::<f64>() / 12.0
            );
        }
    }
}
