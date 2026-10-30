//! Freeze the first rebound, then separate virtual contact, reconstruction and
//! later position-only rotation. Different endpoint heights are not assertions.
#![allow(
    clippy::float_cmp,
    reason = "Exact phase identity and source equal-rate branches distinguish correction events"
)]
use super::*;

fn shared_start() -> (matrix_metrics::Case, Snapshot) {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 7, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    let mut sim = simulation(&case, 120, true);
    for _ in 0..120 {
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .power = 98.0;
        sim.step([Input::NEUTRAL]);
        let start = sim.snapshot();
        if start.cars[0].physics.wtouch {
            let velocity = start.cars[0].physics.scy;
            assert!(velocity[3] < 0.0 && velocity[..3].iter().all(|v| *v > 0.0));
            return (case, start);
        }
    }
    panic!("fixture did not reach its first corner impact");
}

struct Observation {
    before: Snapshot,
    after: Snapshot,
    phases: Vec<contact_trace::Sample>,
    angles: Vec<contact_trace::AlignmentSample>,
}

fn window(case: &matrix_metrics::Case, start: &Snapshot, hz: u32) -> Vec<Observation> {
    let mut sim = simulation(case, 120, true);
    sim.restore(start);
    // Deliberately keep the entire saved state and ECS world configuration
    // identical; vary only the physics step for a common 50 ms interval.
    let timing = Step::at(hz).with_experimental_scaling(true);
    (0..hz / 20)
        .map(|_| {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            let before = sim.snapshot();
            let mut angles = Vec::new();
            let phases = contact_trace::capture(|| {
                angles = contact_trace::capture_alignment(|| {
                    sim.step_with_timing(&[Input::NEUTRAL], timing);
                });
            });
            Observation {
                before,
                after: sim.snapshot(),
                phases,
                angles,
            }
        })
        .collect()
}

#[test]
fn the_shared_post_impact_window_replays_exactly_at_each_rate() {
    let (case, start) = shared_start();
    for hz in [120, 240] {
        let mut replay = simulation(&case, 120, true);
        for sample in window(&case, &start, hz) {
            replay.restore(&sample.before);
            replay.step_with_timing(
                &[Input::NEUTRAL],
                Step::at(hz).with_experimental_scaling(true),
            );
            assert_eq!(replay.snapshot(), sample.after);
        }
    }
}

#[test]
fn a_real_side_rebound_keeps_its_within_update_compression_response() {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 2, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    for hz in [120, 240] {
        let mut sim = simulation(&case, hz, true);
        let mut impact = None;
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            if state.cars[0].physics.wtouch {
                impact = Some(state);
                break;
            }
        }
        let mut before = impact.expect("side drop must reach the floor");
        let car = &mut before.cars[0];
        assert!(car.physics.scy[0] > 0.0 && car.physics.scy[1] < 0.0);
        let span = f64::from(car.body.geometry.keyx[0].abs() + car.body.geometry.keyx[1].abs());
        let vertical = span
            * f64::from(car.physics.pxy).to_radians().sin()
            * f64::from(car.physics.pzy).to_radians().cos();
        let speed = f64::from(car.physics.scy[0]) - f64::from(car.physics.scy[1]);
        assert!(vertical / speed > 0.0 && vertical / speed < 1.0);
        let endpoint_squared = 1.0 + (speed * speed - 2.0 * vertical * speed) / (span * span);
        assert!(
            endpoint_squared > 1.0,
            "fixture must expose the endpoint blind spot"
        );
        let expected = (vertical / span).abs().asin().to_degrees();
        let initial = car.physics.pxy;
        car.body.y -= 1000.0;
        car.physics.wtouch = false;
        car.physics.mtouch = false;
        sim.restore(&before);
        sim.step([Input::NEUTRAL]);
        let after = sim.snapshot();
        assert!(!after.cars[0].physics.wtouch);
        let rate = f64::from(initial - after.cars[0].physics.pxy) / f64::from(Step::at(hz).scale);
        assert!(
            (rate - expected).abs() < 0.02,
            "{hz} Hz: response {rate} versus closest-chord angle {expected}"
        );
    }
}

#[test]
#[ignore = "bounded shared-start contact/geometry decomposition, not endpoint targets"]
fn report_shared_post_impact_grouping() {
    let (case, start) = shared_start();
    let root = std::env::temp_dir();
    let mut phases = std::io::BufWriter::new(
        std::fs::File::create(root.join("nfm-grouping-phases.csv")).unwrap(),
    );
    let mut angles = std::io::BufWriter::new(
        std::fs::File::create(root.join("nfm-grouping-angles.csv")).unwrap(),
    );
    writeln!(phases, "hz,elapsed_ms,{}", contact_trace::HEADER).unwrap();
    writeln!(angles,"hz,tick,elapsed_ms,axis,pair,new_impact_mask,repair_mask,free,geometric,motion,applied,support_fit").unwrap();
    for hz in [120, 240] {
        for (tick, sample) in window(&case, &start, hz).iter().enumerate() {
            let stage = |name| sample.phases.iter().find(|p| p.stage == name).unwrap();
            let collision = stage("collision");
            let projected = stage("projected");
            let free = stage("free");
            let mut impacts = 0_u8;
            let mut repairs = 0_u8;
            for k in 0..4 {
                if projected.velocity[k] < collision.velocity[k] {
                    impacts |= 1 << k;
                }
                if projected.points[1][k] != free.points[1][k] {
                    repairs |= 1 << k;
                }
            }
            let ms = (tick + 1) as f64 * 1000.0 / f64::from(hz);
            for phase in &sample.phases {
                if ["entry", "free", "projected", "pose", "reconstructed"].contains(&phase.stage) {
                    writeln!(phases, "{hz},{ms:.9},{}", phase.row(tick + 1)).unwrap();
                }
            }
            for axis in 0..2 {
                if let Some(s) = strongest(&sample.angles, axis) {
                    assert!((s.geometric + s.motion - s.contact).abs() < 1.0e-9);
                    writeln!(angles,"{hz},{},{ms:.9},{axis},{}:{},{impacts},{repairs},{:.9},{:.9},{:.9},{:.9},{}",
                        tick+1,s.pair[0],s.pair[1],s.free,s.geometric,s.motion,s.applied,s.support_fit).unwrap();
                }
            }
        }
    }
}
