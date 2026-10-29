//! The extended angular clock must predict one rigid contact shape in support
//! as well as flight, without converting the supported response channels.
//! These qualify the chosen extension, not a claim that Java's virtual probes
//! were rigid. Its native compliant source path remains a separate control.
use super::*;
use crate::legacy_physics::{Geometry, Step, contact_trace};

fn check_supported_prediction(
    trace: &[contact_trace::Sample],
    geometry: Geometry,
    h: f32,
    context: &str,
) -> bool {
    let Some(prediction) = trace.iter().find(|p| p.stage == "supported_prediction") else {
        return false;
    };
    let entry = trace.iter().find(|p| p.stage == "entry").unwrap();
    let kicked = entry.velocity.map(|v| (v + 7.0 * h).to_bits());
    assert_eq!(
        prediction.velocity.map(f32::to_bits),
        kicked,
        "{context}: supported geometry prediction overwrote the authored rate channels"
    );
    for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
        let dx = f64::from(geometry.keyx[j]) - f64::from(geometry.keyx[i]);
        let dz = f64::from(geometry.keyz[j]) - f64::from(geometry.keyz[i]);
        let rest = dx.hypot(dz);
        let observed = prediction
            .points
            .iter()
            .map(|p| (f64::from(p[j]) - f64::from(p[i])).powi(2))
            .sum::<f64>()
            .sqrt();
        // Three interpolated degree-table rotations can contract a span by at
        // most 1-cos(0.5°)^3. Add conservative f32 arithmetic/coordinate roundoff;
        // this is a representation-error bound, not a motion acceptance budget.
        let coordinate = prediction
            .points
            .iter()
            .flatten()
            .map(|v| f64::from(v.abs()))
            .fold(rest, f64::max);
        let interpolation = rest * (1.0 - 0.5_f64.to_radians().cos().powi(3));
        let roundoff = 16.0 * f64::from(f32::EPSILON) * (coordinate + rest);
        assert!(
            (observed - rest).abs() <= interpolation + roundoff,
            "{context}: supported prediction distorted pair {i}/{j}: {observed} cm vs rigid {rest} cm (roundoff bound {})",
            interpolation + roundoff
        );
    }
    prediction
        .velocity
        .iter()
        .any(|v| (*v - prediction.velocity[0]).abs() > 0.0)
}

fn observe(simulation: &mut Simulation, input: Input, context: &str) {
    let h = Step::at(simulation.tick_hz()).scale;
    let geometry = simulation.snapshot().cars[0].body.geometry;
    let mut nonuniform = 0;
    for _ in 0..simulation.tick_hz() * 3 {
        let trace = contact_trace::capture(|| {
            simulation.step([input]);
        });
        nonuniform += usize::from(check_supported_prediction(&trace, geometry, h, context));
    }
    assert!(
        nonuniform > 0,
        "{context}: no continuing support with distinct wheel channels was exercised"
    );
}

#[test]
fn ramp_prediction_keeps_one_rigid_shape_without_remapping_supported_rates() {
    for id in [26, 28] {
        for hz in [20, 21, 60, 120, 240] {
            let definition = RaceDefinition::new(ramp_track(id), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(true);
            let mut simulation = approach_state(&definition, 282.0, 0.0, 0.0, 0.0);
            observe(
                &mut simulation,
                Input::from_bits(Input::UP).unwrap(),
                &format!("ramp {id} {hz} Hz"),
            );
        }
    }
}

#[test]
fn two_wheel_landings_use_the_same_shape_clock_and_preserve_supported_rates() {
    let cases = matrix_metrics::Case::all();
    for (pose, surface, forward) in [(2, 0, 0.0_f32), (6, 0, 0.0), (1, 3, 120.0)] {
        let case = cases
            .iter()
            .find(|c| {
                c.car == 0
                    && c.pose == pose
                    && c.surface == surface
                    && c.descent.to_bits() == 80.0_f32.to_bits()
                    && c.gap == 75
                    && c.forward.to_bits() == forward.to_bits()
            })
            .unwrap();
        for hz in [20, 21, 60, 120, 240] {
            let definition = RaceDefinition::new(case.track(), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(true);
            let mut simulation = Simulation::from_definition(&definition);
            let mut initial = simulation.snapshot();
            case.install(&mut initial.cars[0], false);
            simulation.restore(&initial);
            observe(
                &mut simulation,
                Input::NEUTRAL,
                &format!("landing pose={pose} surface={surface} {hz} Hz"),
            );
        }
    }
}

fn masheen_edge() -> Simulation {
    let cases = matrix_metrics::Case::all();
    let case = cases
        .iter()
        .find(|c| {
            c.car == 13
                && c.pose == 8
                && c.surface == 4
                && c.gap == 35
                && c.descent.to_bits() == 10.0_f32.to_bits()
                && c.forward.to_bits() == 120.0_f32.to_bits()
        })
        .unwrap();
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/masheen.rad");
    let car = Arc::new(
        CarDefinition::from_rad(
            &std::fs::read_to_string(root).unwrap(),
            crate::car::BUILTIN_SPECS[13],
        )
        .unwrap(),
    );
    let definition = RaceDefinition::new(case.track(), vec![car], 0)
        .unwrap()
        .with_tick_hz(21)
        .unwrap()
        .with_experimental_scaling(true);
    let mut simulation = Simulation::from_definition(&definition);
    let mut initial = simulation.snapshot();
    case.install(&mut initial.cars[0], true);
    simulation.restore(&initial);
    simulation
}

fn visual_turn(before: &Snapshot, after: &Snapshot) -> f64 {
    let a = orientation(before.cars[0].continuous_world_angles());
    let b = orientation(after.cars[0].continuous_world_angles());
    let dot = a
        .into_iter()
        .zip(b)
        .map(|(a, b)| a * b)
        .sum::<f64>()
        .abs()
        .clamp(0.0, 1.0);
    (2.0 * libm::acos(dot)).to_degrees()
}

#[test]
#[ignore = "bounded phase trace for the newly exposed inverted raised-edge motion alarm"]
fn report_partial_support_edge_clock() {
    let mut simulation = masheen_edge();
    for tick in 1..=63 {
        let before = simulation.snapshot();
        let mut angles = Vec::new();
        let trace = contact_trace::capture(|| {
            angles = contact_trace::capture_alignment(|| {
                simulation.step([Input::NEUTRAL]);
            });
        });
        let after = simulation.snapshot();
        let turn = visual_turn(&before, &after);
        if turn > 90.0 {
            let a = &before.cars[0];
            let b = &after.cars[0];
            println!(
                "EDGE tick={tick} visual_turn={turn:.6} roll={} -> {} visual_roll={} -> {} capcnt={} -> {} capsized={} contact={} full={} rate={:?}",
                a.physics.pxy,
                b.physics.pxy,
                a.body.xy,
                b.body.xy,
                a.physics.capcnt,
                b.physics.capcnt,
                b.physics.capsized,
                b.physics.wtouch,
                b.physics.mtouch,
                a.physics.scy
            );
            for p in trace {
                let edge_roll = (f64::from(p.points[1][1]) - f64::from(p.points[1][0]))
                    .atan2(f64::from(p.points[0][1]) - f64::from(p.points[0][0]))
                    .to_degrees();
                println!(
                    "EDGE_PHASE {} pose={:?} edge_roll={edge_roll:.6} vy={:?}",
                    p.stage, p.pose, p.velocity
                );
            }
            for a in angles {
                println!("EDGE_ANGLE {a:?}");
            }
        }
    }
}

// This newly exposed coarse-step discontinuity is intentionally kept active.
// The shared detector keeps its existing bounds and source self-right handling.
#[test]
fn inverted_masheen_edge_recovery_has_no_uncommanded_rotation_snap() {
    let mut simulation = masheen_edge();
    let mut alarm = motion_alarms::MotionTrace::new(21);
    let initial = simulation.snapshot();
    alarm
        .observe(&initial, &initial.cars[0], Input::NEUTRAL)
        .unwrap();
    for _ in 0..63 {
        simulation.step([Input::NEUTRAL]);
        let state = simulation.snapshot();
        alarm
            .observe(&state, &state.cars[0], Input::NEUTRAL)
            .unwrap();
    }
}
