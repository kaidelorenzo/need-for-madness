//! The first contact decision, before compression or body reconstruction.
//! Subdivision observations are not target timings or replacement contact rules.
use super::*;
use crate::legacy_physics::Step;

fn saved() -> Snapshot {
    handoffs().remove(0).1
}

fn observe(sim: &mut Simulation, step: Step) -> Vec<Sample> {
    contact_trace::capture(|| sim.step_with_timing(&[Input::NEUTRAL], step))
}

fn phase<'a>(samples: &'a [Sample], name: &str) -> &'a Sample {
    samples.iter().find(|s| s.stage == name).unwrap()
}

fn retimed(divisions: u16) -> Step {
    Step {
        authored_dt: 1.0 / f32::from(divisions),
        ..Step::SOURCE
    }
    .with_java_bug_fixes(true)
    .with_experimental_scaling(true)
}

#[test]
fn saved_pending_corner_changes_contact_group_with_only_two_substeps() {
    let saved = saved();
    let mut sim = rotation::simulation(120, true, true, FALL);
    sim.restore(&saved);
    let native = observe(&mut sim, Step::SOURCE);
    let y = f64::from(phase(&native, "entry").points[1][0]);
    let v = f64::from(saved.cars[0].physics.scy[0]);
    // Solve the exterior edge of Java's five-unit skin, before projection.
    let entry = ((v * v + 14.0 * (245.0 - y)).sqrt() - v) / 7.0;
    assert!(entry > 0.5 && entry < 1.0);
    assert!(phase(&native, "collision").points[1][0] > 245.0);
    assert!(phase(&native, "projected").velocity[0] < 0.0);
    for divisions in [1, 2, 3, 6, 12, 24] {
        sim.restore(&saved);
        let step = retimed(divisions);
        let samples = observe(&mut sim, step);
        let start = phase(&samples, "probe_start");
        let free = phase(&samples, "free");
        let incoming = phase(&samples, "collision");
        let projected = phase(&samples, "projected");
        let h = f64::from(step.authored_dt);
        let exact = y + v * h + 3.5 * h * h;
        assert!((f64::from(free.points[1][0]) - exact).abs() < 0.0001);
        assert_eq!(free.points, incoming.points);
        assert_eq!(start.pose, projected.pose, "contact precedes pair rotation");
        assert!(incoming.velocity[0] > 0.0);
        assert_eq!(projected.velocity[0] < 0.0, h > entry);
        // Java's kick-then-drift ordering gives the same contact grouping.
        // The half-acceleration correction changes travel, but is not what
        // splits this particular saved contact at two or more subdivisions.
        let kick_then_drift = y + (v + 7.0 * h) * h;
        assert_eq!(exact > 245.0, kick_then_drift > 245.0);
        if divisions > 1 {
            assert_eq!(incoming.points, projected.points);
            let rebuilt = phase(&samples, "reconstructed");
            assert!(rebuilt.points[1][0] < free.points[1][0]);
            assert_eq!(projected.velocity, rebuilt.velocity);
        }
    }
}

#[test]
#[ignore = "exact authored-interval partition; first contact decision and late reflection budget"]
fn report_saved_contact_partition_boundary() {
    let saved = saved();
    let mut csv = String::from(
        "mode,divisions,first_step_ms,start_y0,free_y0,projected_y0,rebuilt_y0,first_pitch_turn,first_roll_turn,first_channel_reflected,first_projection_up_cm,first_rebuild_up_cm,one_interval_y0,one_interval_v0,one_interval_mean_v,last_channel_reflection_ms\n",
    );
    for divisions in [1_u16, 2, 3, 6, 12, 24] {
        for native in [true, false] {
            if native && divisions != 1 {
                continue;
            }
            let mut sim = rotation::simulation(120, !native, !native, FALL);
            sim.restore(&saved);
            let step = if native {
                Step::SOURCE
            } else {
                retimed(divisions)
            };
            let first = observe(&mut sim, step);
            let first_stage = if native { "entry" } else { "probe_start" };
            let start = phase(&first, first_stage);
            let free = phase(&first, "free");
            let projected = phase(&first, "projected");
            let rebuilt = phase(&first, "reconstructed");
            let mut reflected = (projected.velocity[0] < 0.0).then_some(1_u32);
            let mut at_interval = rebuilt.clone();
            for tick in 2..=u32::from(divisions) * 42 {
                if tick > u32::from(divisions) && reflected.is_some() {
                    break;
                }
                let samples = observe(&mut sim, step);
                let projected = phase(&samples, "projected");
                if projected.velocity[0] < 0.0 && reflected.is_none() {
                    reflected = Some(tick);
                }
                if tick == u32::from(divisions) {
                    at_interval = phase(&samples, "reconstructed").clone();
                }
                if tick >= u32::from(divisions) && reflected.is_some() {
                    break;
                }
            }
            let mode = if native { "native" } else { "adapted" };
            let tick_ms = 1000.0 / f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(divisions);
            let reflected_ms =
                reflected.map_or_else(String::new, |t| (f64::from(t) * tick_ms).to_string());
            writeln!(
                csv,
                "{mode},{divisions},{tick_ms},{},{},{},{},{},{},{},{},{},{},{},{},{reflected_ms}",
                start.points[1][0],
                free.points[1][0],
                projected.points[1][0],
                rebuilt.points[1][0],
                rebuilt.pose[1] - start.pose[1],
                rebuilt.pose[0] - start.pose[0],
                projected.velocity[0] < 0.0,
                free.points[1][0] - projected.points[1][0],
                projected.points[1][0] - rebuilt.points[1][0],
                at_interval.points[1][0],
                at_interval.velocity[0],
                mean(at_interval.velocity)
            )
            .unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-saved-contact-partition.csv"),
        csv,
    )
    .unwrap();
}
