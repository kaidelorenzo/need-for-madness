//! Third-channel reflection through the pending wheel's later response.
//! Counterfactual poses are diagnostic interventions, not runtime alternatives.
use super::*;

fn mean(a: [f32; 4]) -> f32 {
    a.into_iter().sum::<f32>() / 4.0
}
fn mask(phases: &[Sample]) -> u8 {
    phase(phases, "collision")
        .velocity
        .into_iter()
        .zip(phase(phases, "projected").velocity)
        .enumerate()
        .fold(0, |bits, (k, (a, b))| {
            bits | if a > 0.0 && b < 0.0 { 1 << k } else { 0 }
        })
}

fn write_frame(csv: &mut String, prefix: &str, phases: &[Sample], angles: &[AlignmentSample]) {
    let start = phases
        .iter()
        .find(|s| s.stage == "probe_start")
        .unwrap_or_else(|| phase(phases, "entry"));
    let free = phase(phases, "free");
    let projected = phase(phases, "projected");
    let rebuilt = phase(phases, "reconstructed");
    let start_mean = mean(start.points[1]);
    let free_mean = mean(free.points[1]);
    let projected_mean = mean(projected.points[1]);
    let rebuilt_mean = mean(rebuilt.points[1]);
    let relative = |s: &Sample| s.points[1][0] - mean(s.points[1]);
    let relative_turn = relative(rebuilt) - relative(start);
    let relative_free = relative(free) - relative(start);
    let relative_projection = relative(projected) - relative(free);
    let repair = rebuilt_mean - projected_mean;
    let observed = rebuilt.points[1][0] - start.points[1][0];
    let decomposed =
        (free_mean - start_mean) + (projected_mean - free_mean) + repair + relative_turn;
    assert!(
        (observed - decomposed).abs() < 0.001,
        "anchor travel must be fully accounted for"
    );
    let selected = |axis| {
        angles
            .iter()
            .filter(|a| a.axis == axis)
            .max_by(|a, b| a.applied.abs().total_cmp(&b.applied.abs()))
    };
    write!(csv, "{prefix},{}", mask(phases)).unwrap();
    for x in [
        rebuilt.pose[0],
        rebuilt.pose[1],
        phase(phases, "collision").velocity[0],
        projected.velocity[0],
        mean(phase(phases, "collision").velocity),
        mean(projected.velocity),
        250.0 - start.points[1][0],
        250.0 - free.points[1][0],
        250.0 - projected.points[1][0],
        250.0 - rebuilt.points[1][0],
        free_mean - start_mean,
        projected_mean - free_mean,
        repair,
        relative_free,
        relative_projection,
        relative_turn,
        relative(projected) - relative(rebuilt),
        observed,
    ] {
        write!(csv, ",{x}").unwrap();
    }
    for axis in [0, 1] {
        if let Some(a) = selected(axis) {
            write!(
                csv,
                ",{},{},{},{},{}",
                a.pair[0], a.pair[1], a.free_shortening, a.combined_shortening, a.applied
            )
            .unwrap();
        } else {
            write!(csv, ",,,,,").unwrap();
        }
    }
    for x in projected.velocity {
        write!(csv, ",{x}").unwrap();
    }
    writeln!(csv).unwrap();
}

#[test]
#[ignore = "all contact waves and the centroid/relative reconstruction budget; not bounce targets"]
fn report_third_contact_to_pending_wheel() {
    let mut csv = String::from(
        "mode,tick,time_ms,seen,reflected,roll,pitch,incoming0,outgoing0,mean_incoming,mean_outgoing,start_gap0,free_gap0,projected_gap0,rebuilt_gap0,free_centroid_travel,projection_centroid_travel,rebuild_centroid_travel,free_relative0,projection_relative0,rigid_relative_turn0,discarded_relative0,actual_corner0_travel,pitch_i,pitch_j,pitch_free_q,pitch_combined_q,pitch_turn,roll_i,roll_j,roll_free_q,roll_combined_q,roll_turn,v0,v1,v2,v3\n",
    );
    for (mode, hz, authored, fixes, scaling) in [
        ("source", 21, true, false, false),
        ("authored-fixed", 21, true, true, false),
        ("authored-adapted", 21, true, true, true),
        ("21", 21, false, true, true),
        ("120", 120, false, true, true),
        ("240", 240, false, true, true),
    ] {
        let mut sim = rotation::simulation(
            hz,
            fixes,
            scaling,
            Case {
                mesh: true,
                roll: 20.0,
                pitch: 65.0,
                gap: 2000.0,
                spread: 30.0,
                descent: 125.0,
                buttons: 0,
            },
        );
        let rate = if authored {
            f64::from(LEGACY_UPDATES_PER_SECOND)
        } else {
            f64::from(hz)
        };
        let mut seen = 0;
        for tick in 1..=hz * 2 {
            let (phases, angles) = observe(&mut sim, authored, fixes, scaling);
            seen |= mask(&phases);
            let prefix = format!("{mode},{tick},{},{seen}", f64::from(tick) * 1000.0 / rate);
            write_frame(&mut csv, &prefix, &phases, &angles);
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-third-contact-budget.csv"),
        csv,
    )
    .unwrap();
}

#[test]
fn third_reflection_reverses_the_mean_while_the_pending_channel_stays_downward() {
    let mut sim = high_fall();
    let mut seen = 0_u8;
    loop {
        let (phases, _) = observe(&mut sim, false, true, true);
        seen |= mask(&phases);
        if seen.count_ones() == 3 {
            assert_eq!(seen, 0b1110);
            assert_eq!(mask(&phases), 2);
            let incoming = phase(&phases, "collision");
            let projected = phase(&phases, "projected");
            assert!(mean(incoming.velocity) > 0.0 && mean(projected.velocity) < 0.0);
            assert!(projected.velocity[0] > 0.0);
            break;
        }
        assert!(sim.snapshot().frame < 120);
    }
    // The reflected channel changes travel on the following update. Record
    // actual centroid movement; an upward stored mean alone is insufficient.
    let (phases, _) = observe(&mut sim, false, true, true);
    let start = phase(&phases, "probe_start");
    let free = phase(&phases, "free");
    let projected = phase(&phases, "projected");
    let rebuilt = phase(&phases, "reconstructed");
    assert_eq!(free.points, projected.points);
    assert!(mean(rebuilt.points[1]) < mean(start.points[1]));
    assert!(free.points[1][0] > start.points[1][0]);
    assert_eq!(
        projected.velocity, rebuilt.velocity,
        "reconstruction cannot deliver an extra impulse"
    );
}

#[test]
fn late_second_rise_is_the_pending_corner_reflection_not_a_deferred_body_impulse() {
    // Reproduce the current Compression model's known manifestation, not a
    // desired cross-rate outcome. Revisit this control if that model changes.
    let mut sim = high_fall();
    let mut seen = 0_u8;
    let mut third = None;
    let mut falling_again = false;
    for tick in 1..=240 {
        let (phases, _) = observe(&mut sim, false, true, true);
        let incoming = phase(&phases, "collision");
        let projected = phase(&phases, "projected");
        let rebuilt = phase(&phases, "reconstructed");
        let reflected = mask(&phases);
        seen |= reflected;
        if seen == 0b1110 && third.is_none() {
            assert!(mean(incoming.velocity) > 0.0 && mean(projected.velocity) < 0.0);
            third = Some(tick);
        } else if let Some(third) = third {
            falling_again |= mean(incoming.velocity) > 0.0;
            if reflected == 1 {
                assert!(
                    falling_again,
                    "trace the return from the earlier, smaller rise"
                );
                assert!(
                    tick - third > 12,
                    "reproduce the visibly delayed second rise at 120 Hz"
                );
                assert!(
                    incoming.points[1][0] > 245.0,
                    "the pending corner actually reaches the floor band"
                );
                assert!(incoming.velocity[0] > 0.0 && projected.velocity[0] < 0.0);
                assert!(mean(incoming.velocity) > 0.0 && mean(projected.velocity) < 0.0);
                assert_eq!(&incoming.velocity[1..], &projected.velocity[1..]);
                let mean_impulse = mean(projected.velocity) - mean(incoming.velocity);
                let corner_impulse = (projected.velocity[0] - incoming.velocity[0]) / 4.0;
                assert!((mean_impulse - corner_impulse).abs() < 0.001);
                assert_eq!(
                    projected.velocity, rebuilt.velocity,
                    "reconstruction adds no kick"
                );
                return;
            }
            assert_eq!(
                incoming.velocity, projected.velocity,
                "no intermediate contact impulse"
            );
        }
    }
    panic!("saved high fall must reproduce the late single-corner reflection");
}

fn anchor_points(car: &CarSnapshot) -> [[f32; 4]; 3] {
    contact_trace::capture(|| {
        contact_trace::record(
            "probe",
            &car.physics,
            &car.body,
            car.body.geometry.grat,
            None,
        );
    })[0]
        .points
}
fn with_pose_at_same_centroid(saved: &Snapshot, roll: f32, pitch: f32) -> Snapshot {
    let mut changed = saved.clone();
    let before = anchor_points(&saved.cars[0]).map(mean);
    let car = &mut changed.cars[0];
    car.physics.pxy = roll;
    car.physics.pzy = pitch;
    car.body.xy = roll;
    car.body.zy = pitch;
    let after = anchor_points(car).map(mean);
    car.body.x += before[0] - after[0];
    car.body.y += before[1] - after[1];
    car.body.z += before[2] - after[2];
    let actual = anchor_points(car).map(mean);
    for axis in 0..3 {
        assert!((actual[axis] - before[axis]).abs() < 0.001);
    }
    assert_eq!(car.physics.scy, saved.cars[0].physics.scy);
    assert_eq!(car.physics.scx, saved.cars[0].physics.scx);
    assert_eq!(car.physics.scz, saved.cars[0].physics.scz);
    assert_eq!(car.integration, saved.cars[0].integration);
    changed
}
fn intervention_seeds() -> Vec<(&'static str, Snapshot)> {
    let coarse = isolated_post_impact_seed();
    let coarse_after = coarse.cars[0].physics.pzy + replay_isolated_turn(&coarse, 1).pitch;
    let mut sim = high_fall();
    let mut result = Vec::new();
    let mut seen = 0_u8;
    let mut rear_saved = false;
    for _ in 0..120 {
        let before = sim.snapshot();
        let (phases, _) = observe(&mut sim, false, true, true);
        seen |= mask(&phases);
        let saved = sim.snapshot();
        let p = &saved.cars[0].physics;
        if !rear_saved && seen & 0b1100 == 0b1100 {
            assert_eq!(seen, 0b1100, "save the rear-only contact state");
            result.push(("after-rear-baseline", saved.clone()));
            result.push((
                "after-rear-authored-pitch",
                with_pose_at_same_centroid(&saved, p.pxy, coarse.cars[0].physics.pzy),
            ));
            rear_saved = true;
        }
        if seen.count_ones() == 3 {
            let earlier = &before.cars[0].physics;
            result.push(("before-third-baseline", before.clone()));
            result.push((
                "before-third-authored-pitch",
                with_pose_at_same_centroid(&before, earlier.pxy, coarse_after),
            ));
            result.push((
                "before-third-level-roll",
                with_pose_at_same_centroid(&before, 0.0, earlier.pzy),
            ));
            result.push(("after-third-baseline", saved.clone()));
            result.push((
                "after-third-authored-pitch",
                with_pose_at_same_centroid(&saved, p.pxy, coarse_after),
            ));
            assert!(rear_saved);
            return result;
        }
    }
    panic!("bounded scenario must reach a staggered third contact");
}

#[test]
#[ignore = "pose-only causal interventions at fixed centroid/channels; not proposed handling changes"]
fn report_third_contact_pose_interventions() {
    let mut csv = String::from(
        "seed,tick,time_ms,reflected,mean_incoming,mean_outgoing,gap0,roll,pitch,v0,v1,v2,v3\n",
    );
    for (name, saved) in intervention_seeds() {
        let mut sim = high_fall();
        sim.restore(&saved);
        assert_eq!(sim.snapshot(), saved);
        for _ in 0..120 {
            let (phases, _) = observe(&mut sim, false, true, true);
            let end = phase(&phases, "reconstructed");
            writeln!(
                csv,
                "{name},{},{},{},{},{},{},{},{},{},{},{},{}",
                sim.snapshot().frame,
                f64::from(sim.snapshot().frame) * 1000.0 / 120.0,
                mask(&phases),
                mean(phase(&phases, "collision").velocity),
                mean(end.velocity),
                250.0 - end.points[1][0],
                end.pose[0],
                end.pose[1],
                end.velocity[0],
                end.velocity[1],
                end.velocity[2],
                end.velocity[3]
            )
            .unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-third-contact-interventions.csv"),
        csv,
    )
    .unwrap();
}

fn first_front_reflections(saved: &Snapshot) -> Vec<u8> {
    let mut sim = high_fall();
    sim.restore(saved);
    let mut seen = 0;
    let mut result = Vec::new();
    for _ in 0..120 {
        let (phases, _) = observe(&mut sim, false, true, true);
        let new = mask(&phases) & 3 & !seen;
        if new != 0 {
            seen |= new;
            result.push(new);
        }
        if seen == 3 {
            return result;
        }
    }
    panic!("bounded replay must reach both front reflections");
}

#[test]
fn front_contact_split_survives_an_earlier_pitch_change_but_not_the_level_roll_control() {
    let seeds = intervention_seeds();
    let saved = |name| &seeds.iter().find(|(n, _)| *n == name).unwrap().1;
    assert_eq!(
        first_front_reflections(saved("after-rear-baseline")),
        vec![2, 1]
    );
    assert_eq!(
        first_front_reflections(saved("after-rear-authored-pitch")),
        vec![2, 1]
    );
    assert_eq!(
        first_front_reflections(saved("before-third-baseline")),
        vec![2, 1]
    );
    assert_eq!(
        first_front_reflections(saved("before-third-level-roll")),
        vec![3]
    );
}

#[test]
fn pending_channel_descent_is_discarded_while_the_rebuilt_centroid_follows_the_mean() {
    let saved = intervention_seeds()
        .into_iter()
        .find(|(name, _)| *name == "after-third-baseline")
        .unwrap()
        .1;
    let mut sim = high_fall();
    sim.restore(&saved);
    let relative_rate = saved.cars[0].physics.scy[0] - mean(saved.cars[0].physics.scy);
    let h = LEGACY_UPDATES_PER_SECOND / 120.0;
    let relative_height = |s: &Sample| s.points[1][0] - mean(s.points[1]);
    let mut saw_up = false;
    let mut saw_down = false;
    let mut steps = 0;
    let mut reached_pending = false;
    for _ in 0..120 {
        let (phases, _) = observe(&mut sim, false, true, true);
        if mask(&phases) & 1 != 0 {
            reached_pending = true;
            break;
        }
        let start = phase(&phases, "probe_start");
        let free = phase(&phases, "free");
        let projected = phase(&phases, "projected");
        let end = phase(&phases, "reconstructed");
        assert_eq!(free.points, projected.points);
        assert!(!projected.support[1], "no intervening terrain contact");
        let expected_centroid_travel = (mean(free.velocity) - 3.5 * h) * h;
        assert!(
            (mean(free.points[1]) - mean(start.points[1]) - expected_centroid_travel).abs() < 0.001,
            "ordinary constant-gravity mean travel"
        );
        assert_eq!(projected.velocity, end.velocity);
        assert!(
            (mean(end.points[1]) - mean(projected.points[1])).abs() < 0.001,
            "no delayed lift from floor repair or reconstruction"
        );
        assert!(
            (relative_height(free) - relative_height(start) - relative_rate * h).abs() < 0.002,
            "the retained relative channel is still used every step"
        );
        let centroid = end.points[1].into_iter().sum::<f32>() / 4.0 - mean(start.points[1]);
        saw_up |= centroid < 0.0;
        saw_down |= centroid > 0.0;
        steps += 1;
    }
    assert!(
        reached_pending && steps > 1 && saw_up && saw_down,
        "trace both portions of the body's bounce before the pending reflection"
    );
}

#[test]
fn independent_java_fixture_already_has_an_upward_mean_before_the_last_reflection() {
    // native_phase separately checks every row against the source Rust path.
    // This classifies the mechanism in independently generated Java evidence;
    // it does not call it a defect or compare unlike trajectories quantitatively.
    let fixture =
        include_str!("../../../../../../tests/fixtures/landing_native_phase_gap101_visual.csv");
    let rows: Vec<_> = fixture
        .lines()
        .skip(1)
        .map(|line| {
            let columns: Vec<_> = line.split(',').collect();
            let tick = columns[0].parse::<u32>().unwrap();
            let velocity =
                std::array::from_fn::<_, 4, _>(|k| columns[k + 6].parse::<f32>().unwrap());
            (tick, velocity)
        })
        .collect();
    let third = rows
        .iter()
        .find(|(_, v)| v[0] > 0.0 && v[1..].iter().all(|x| *x < 0.0) && mean(*v) < 0.0)
        .unwrap()
        .0;
    let last = rows.iter().find(|(_, v)| v[0] < 0.0).unwrap().0;
    assert!(third < last);
    assert!(
        rows.iter()
            .any(|(tick, v)| *tick > third && *tick < last && v[0] > 0.0 && mean(*v) > 0.0),
        "mean motion turns downward before the pending channel finally reflects"
    );
    assert!(
        mean(rows.iter().find(|(tick, _)| *tick == last).unwrap().1) < 0.0,
        "last reflection reverses the mean upward again"
    );
}
