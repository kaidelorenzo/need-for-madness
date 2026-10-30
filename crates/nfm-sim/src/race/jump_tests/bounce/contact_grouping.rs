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
fn position_only_repair_follows_the_candidate_authored_weak_rate() {
    let (case, start) = shared_start();
    let mut observed = 0;
    for sample in window(&case, &start, 240) {
        let stage = |name| sample.phases.iter().find(|p| p.stage == name).unwrap();
        let entry = stage("probe_start");
        let free = stage("free");
        let projected = stage("projected");
        let collision = stage("collision");
        if projected.velocity != collision.velocity
            || free.points[1][3] <= 250.0
            || entry.velocity[3] >= 0.0
            || free.points[1] == projected.points[1]
            || !entry.velocity[..3]
                .iter()
                .all(|v| *v > 0.0 && *v == entry.velocity[0])
        {
            continue;
        }
        // Independent branch check: only the outgoing corner is projected;
        // both authored-unit reference chords remain stretched. The expected
        // source response is therefore the one-degree weak turn, not a fitted
        // angle budget. Other pairs have equal rates and contribute zero.
        assert!(free.points[1][..3].iter().all(|y| *y < 245.0));
        assert!(entry.points[1][..3].iter().all(|y| *y < 245.0));
        let h = f64::from(Step::at(240).scale);
        let geometry = sample.before.cars[0].body.geometry;
        for (i, j, keys) in [(1, 3, geometry.keyz), (2, 3, geometry.keyx)] {
            let span = f64::from(keys[i].abs() + keys[j].abs());
            let mut reference = entry.points.map(|a| f64::from(a[j]) - f64::from(a[i]));
            reference[1] += f64::from(entry.velocity[j]) - f64::from(entry.velocity[i]);
            assert!(reference.into_iter().map(|v| v * v).sum::<f64>() >= span * span);
            let existing = 250.0 - f64::from(entry.points[1][j]);
            let actual = f64::from(projected.points[1][j]) - f64::from(free.points[1][j]);
            reference[1] += existing + (actual - existing) / h;
            assert!(reference.into_iter().map(|v| v * v).sum::<f64>() >= span * span);
        }
        let physical = &sample.before.cars[0].physics;
        let after = &sample.after.cars[0].physics;
        let turn = delta(physical.pxy, after.pxy)
            .abs()
            .max(delta(physical.pzy, after.pzy).abs());
        assert!(
            f64::from(turn) <= h + 0.001,
            "position-only repair turned {turn} degrees in {h} authored updates despite stretched reference chords; no new impact occurred"
        );
        observed += 1;
    }
    assert!(
        observed > 0,
        "no outgoing-corner position-only repair observed"
    );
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
