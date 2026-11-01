//! Freeze the first rebound, then separate virtual contact, reconstruction and
//! later position-only rotation. Different endpoint heights are not assertions.
#![allow(
    clippy::float_cmp,
    reason = "Exact phase identity and source equal-rate branches distinguish correction events"
)]
use super::*;

#[path = "../../../../tests/support/vertical_motion.rs"]
mod vertical_motion;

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
    writeln!(
        angles,
        "hz,tick,elapsed_ms,axis,pair,new_impact_mask,repair_mask,free,geometric,motion,applied"
    )
    .unwrap();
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
                    writeln!(
                        angles,
                        "{hz},{},{ms:.9},{axis},{}:{},{impacts},{repairs},{:.9},{:.9},{:.9},{:.9}",
                        tick + 1,
                        s.pair[0],
                        s.pair[1],
                        s.free,
                        s.geometric,
                        s.motion,
                        s.applied
                    )
                    .unwrap();
                }
            }
        }
    }
}

#[test]
#[ignore = "separate rigidly representable motion from twist and source angular response"]
fn report_corner_to_chassis_transfer() {
    let (case, start) = shared_start();
    let path = std::env::temp_dir().join("nfm-corner-transfer.csv");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    writeln!(out,"case,hz,tick,corner,requested,rigid_fit,twist,realized,rigid_gap,source_roll_rate,source_pitch_rate,fit_roll_rate,fit_pitch_rate,mean").unwrap();
    for (label, initial) in [
        ("one_corner", start.clone()),
        ("two_corner", {
            let mut s = start.clone();
            let car = &mut s.cars[0];
            let v = car.physics.scy;
            car.physics.scy = [v[0], v[3], v[0], v[3]];
            car.body.y -= 1000.0;
            car.physics.wtouch = false;
            car.physics.mtouch = false;
            s
        }),
    ] {
        for hz in [120, 240] {
            for (tick, sample) in window(&case, &initial, hz).iter().enumerate() {
                let stage = |name| sample.phases.iter().find(|s| s.stage == name).unwrap();
                let (entry, free, projected, reconstructed) = (
                    stage("entry"),
                    stage("free"),
                    stage("projected"),
                    stage("reconstructed"),
                );
                if free.points != projected.points || free.velocity != projected.velocity {
                    continue;
                }
                let g = sample.before.cars[0].body.geometry;
                let fit = vertical_motion::fit(
                    g.keyx,
                    g.keyz,
                    f64::from(entry.pose[0]).to_radians(),
                    f64::from(entry.pose[1]).to_radians(),
                    entry.velocity.map(f64::from),
                )
                .unwrap();
                let h = f64::from(Step::at(hz).authored_dt);
                let roll = f64::from(delta(entry.pose[0], reconstructed.pose[0])) / h;
                let pitch = f64::from(delta(entry.pose[1], reconstructed.pose[1])) / h;
                for k in 0..4 {
                    let realized =
                        (f64::from(reconstructed.points[1][k]) - f64::from(entry.points[1][k])) / h
                            - 3.5 * h;
                    writeln!(out,"{label},{hz},{},{k},{:.9},{:.9},{:.9},{realized:.9},{:.9},{roll:.9},{pitch:.9},{:.9},{:.9},{:.9}",
                        tick+1,entry.velocity[k],fit.rigid[k],fit.residual[k],fit.rigid[k]-realized,fit.roll_rate.to_degrees(),fit.pitch_rate.to_degrees(),fit.mean).unwrap();
                }
            }
        }
    }
    out.flush().unwrap();
}

#[path = "contact_grouping/displacement.rs"]
mod displacement;

#[path = "contact_grouping/angular_response.rs"]
mod angular_response;
