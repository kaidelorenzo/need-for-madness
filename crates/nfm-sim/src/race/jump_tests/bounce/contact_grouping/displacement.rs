//! A deliberately bounded intervention: retain projected probe displacement
//! only from first impact until every initially descending channel reflects.
//! No production state, contact timer, or fitted impulse is introduced.
use super::*;

#[derive(Debug, Default, PartialEq)]
struct Result {
    first_ms: Option<f64>,
    last_ms: Option<f64>,
    upward: f64,
    clearance: f64,
    travel: [f64; 2],
    max_offset: f64,
    release_offset: f64,
    inverse_error: f64,
    continuity_error: f64,
    steps: usize,
}

fn norm_max(points: [[f32; 4]; 3]) -> f64 {
    (0..4)
        .map(|k| {
            points
                .iter()
                .map(|axis| f64::from(axis[k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(0.0, f64::max)
}

fn run(case: &matrix_metrics::Case, hz: u32, retain: bool) -> Result {
    let mut sim = simulation(case, hz, true);
    let mut result = Result::default();
    let mut reflected = [false; 4];
    let mut offset = [[0.0; 4]; 3];
    let mut previous_projected: Option<[[f32; 4]; 3]> = None;
    // This intervention requires the exact, centroid-preserving inverse.
    let timing = Step::at(hz)
        .with_experimental_scaling(true)
        .with_java_bug_fixes(true);
    for tick in 0..hz * 3 {
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .power = 98.0;
        let before = sim.snapshot();
        let active = retain && result.first_ms.is_some() && result.last_ms.is_none();
        let phases = contact_trace::capture(|| {
            contact_trace::with_probe_offset(if active { offset } else { [[0.0; 4]; 3] }, || {
                sim.step_with_timing(&[Input::NEUTRAL], timing);
            });
        });
        let stage = |name| phases.iter().find(|s| s.stage == name).unwrap();
        let start = stage("probe_start");
        let projected = stage("projected");
        let rigid = stage("reconstructed");
        let inverse = contact_trace::assert_floor_repair(&phases);
        let collision = stage("collision");
        if active {
            let previous = previous_projected.unwrap();
            let error = std::array::from_fn(|a| {
                std::array::from_fn(|k| start.points[a][k] - previous[a][k])
            });
            result.continuity_error = result.continuity_error.max(norm_max(error));
        }
        for (k, seen) in reflected.iter_mut().enumerate() {
            if collision.velocity[k] > 0.0 && projected.velocity[k] < 0.0 {
                *seen = true;
                result
                    .first_ms
                    .get_or_insert(f64::from(tick + 1) * 1000.0 / f64::from(hz));
            }
        }
        if result.first_ms.is_some() {
            for axis in 0..2 {
                result.travel[axis] += f64::from(delta(
                    [before.cars[0].physics.pxy, before.cars[0].physics.pzy][axis],
                    rigid.pose[axis],
                ))
                .abs();
            }
            result.clearance = result.clearance.max(
                250.0
                    - f64::from(
                        rigid.points[1]
                            .into_iter()
                            .fold(f32::NEG_INFINITY, f32::max),
                    ),
            );
        }
        // The inverse preserves the centroid before physical floor repair.
        // Retain the complete displacement, including that subsequent repair,
        // to preserve all four virtual positions in this diagnostic intervention.
        offset = std::array::from_fn(|a| {
            std::array::from_fn(|k| projected.points[a][k] - rigid.points[a][k])
        });
        if active || (retain && result.first_ms.is_some() && result.last_ms.is_none()) {
            result.max_offset = result.max_offset.max(norm_max(offset));
            let mean = std::array::from_fn::<_, 3, _>(|a| {
                (0..4)
                    .map(|k| f64::from(projected.points[a][k]) - f64::from(inverse.points[a][k]))
                    .sum::<f64>()
                    / 4.0
            });
            result.inverse_error = result
                .inverse_error
                .max(mean.into_iter().map(|v| v * v).sum::<f64>().sqrt());
        }
        if result.last_ms.is_none() && reflected.into_iter().all(|v| v) {
            result.last_ms = Some(f64::from(tick + 1) * 1000.0 / f64::from(hz));
            result.upward = -projected.velocity.into_iter().map(f64::from).sum::<f64>() / 4.0;
            if retain {
                result.release_offset = norm_max(offset);
            }
        }
        assert!(rigid.points.into_iter().flatten().all(f32::is_finite));
        previous_projected = Some(projected.points);
        result.steps += 1;
    }
    result
}

#[test]
fn zero_probe_intervention_preserves_each_uncarried_step() {
    let (case, initial) = shared_start();
    for hz in [21, 120, 240] {
        let timing = Step::at(hz)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true);
        let mut direct = simulation(&case, hz, true);
        let mut intervention = simulation(&case, hz, true);
        direct.restore(&initial);
        intervention.restore(&initial);
        for _ in 0..5 {
            direct.step_with_timing(&[Input::NEUTRAL], timing);
            contact_trace::with_probe_offset([[0.0; 4]; 3], || {
                intervention.step_with_timing(&[Input::NEUTRAL], timing);
            });
            assert_eq!(direct.snapshot(), intervention.snapshot());
        }
    }
}

#[test]
fn retained_probe_experiment_is_continuous_and_repeatable() {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 7, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    for hz in [120, 240] {
        let observation = run(&case, hz, true);
        assert_eq!(observation, run(&case, hz, true));
        assert!(observation.last_ms.is_some());
        // Numerical position addition/subtraction at the tested world origin,
        // not a bound on overlap or a gameplay target.
        assert!(observation.continuity_error < 0.001, "{observation:?}");
        assert!(observation.inverse_error < 0.001, "{observation:?}");
    }
}

#[test]
#[ignore = "bounded probe-memory intervention; endpoints are observations, not acceptance targets"]
fn report_retained_probe_displacement() {
    let cases = matrix_metrics::Case::all();
    let path = std::env::temp_dir().join("nfm-retained-probes.csv");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    writeln!(out,"case,descent,hz,retain,first_ms,last_ms,upward,clearance,roll_travel,pitch_travel,max_offset,release_offset,inverse_error,continuity_error,steps").unwrap();
    for (name, pose, surface) in PROJECTION_CASES
        .into_iter()
        .filter(|(_, _, surface)| *surface == 0)
    {
        for descent in [40.0, 80.0, 220.0] {
            let mut case = selected_case(&cases, pose, surface).clone();
            case.descent = descent;
            case.forward = 282.0;
            for hz in [20, 21, 60, 120, 240] {
                for retain in [false, true] {
                    let r = run(&case, hz, retain);
                    writeln!(out,"{name},{descent},{hz},{retain},{},{},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{:.9},{:.9},{}",
                        r.first_ms.map_or_else(String::new, |v| format!("{v:.6}")),
                        r.last_ms.map_or_else(String::new, |v| format!("{v:.6}")),
                        r.upward,r.clearance,r.travel[0],r.travel[1],r.max_offset,r.release_offset,r.inverse_error,r.continuity_error,r.steps).unwrap();
                }
            }
        }
    }
}
