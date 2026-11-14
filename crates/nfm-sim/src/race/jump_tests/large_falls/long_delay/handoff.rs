//! Resume identical dynamic states; rate changes cannot alter the preceding impacts.
use super::*;
use contact_trace::Sample;
mod contact_boundary;

const FALL: Case = Case {
    mesh: false,
    roll: 20.0,
    pitch: 65.0,
    descent: 125.0,
    spread: 30.0,
    buttons: 0,
    gap: 75.0,
};

fn handoffs() -> Vec<(&'static str, Snapshot)> {
    let mut source = rotation::simulation(21, false, false, FALL);
    for _ in 0..2 {
        source
            .world
            .get_mut::<VehiclePhysics>(source.entities[0])
            .unwrap()
            .power = 98.0;
        source.step_legacy_reference([Input::NEUTRAL]);
    }
    let mut result = vec![("native-after-two-updates", source.snapshot())];
    let mut fine = rotation::simulation(120, true, true, FALL);
    for tick in 1..=36 {
        fine.step([Input::NEUTRAL]);
        let name = match tick {
            4 => "120-after-rear-pair",
            25 => "120-after-third-wheel",
            36 => "120-nearly-flat",
            _ => continue,
        };
        result.push((name, fine.snapshot()));
    }
    result
}

struct Frame {
    tick: u32,
    start: Sample,
    free: Sample,
    incoming: Sample,
    projected: Sample,
    rebuilt: Sample,
}
struct Replay {
    frames: Vec<Frame>,
    wheel_zero: Option<u32>,
    all_pending: Option<u32>,
    final_state: Snapshot,
}
fn resume(sim: &mut Simulation, start: &Snapshot, source: bool) -> Replay {
    sim.restore(start);
    assert_eq!(
        sim.snapshot(),
        *start,
        "retiming must not change the saved dynamic state"
    );
    let inverse = sim
        .world
        .resource::<crate::legacy_physics::PhysicsOptions>()
        .java_bug_fixes;
    let pending = start.cars[0].physics.scy.map(|v| v > 0.0);
    let mut seen = pending.map(|p| !p);
    let (mut wheel_zero, mut all_pending) = (None, None);
    let mut frames = Vec::new();
    for tick in 1..=sim.tick_hz() * 2 {
        let phases = contact_trace::capture(|| {
            if source {
                sim.world
                    .get_mut::<VehiclePhysics>(sim.entities[0])
                    .unwrap()
                    .power = 98.0;
                sim.step_legacy_reference([Input::NEUTRAL]);
            } else {
                sim.step([Input::NEUTRAL]);
            }
        });
        let phase = |name| phases.iter().find(|s| s.stage == name).unwrap().clone();
        let projected = phase("projected");
        let rebuilt = phase("reconstructed");
        assert_eq!(
            projected.velocity, rebuilt.velocity,
            "rebuilding cannot deliver a later impulse"
        );
        if !source && inverse && !projected.support[1] {
            assert_eq!(phase("collision").points, projected.points);
            let coordinate = projected.points[1]
                .into_iter()
                .map(f32::abs)
                .fold(1.0_f32, f32::max);
            let roundoff = 16.0 * f32::EPSILON * coordinate;
            assert!(
                (mean(projected.points[1]) - mean(rebuilt.points[1])).abs() <= roundoff,
                "free reconstruction must preserve the actual centroid, not add a delayed lift"
            );
        }
        if projected.velocity[0] < 0.0 && wheel_zero.is_none() {
            wheel_zero = Some(tick);
        }
        for (s, v) in seen.iter_mut().zip(projected.velocity) {
            if v < 0.0 {
                *s = true;
            }
        }
        if seen.iter().all(|s| *s) {
            all_pending = Some(tick);
        }
        frames.push(Frame {
            tick,
            start: phases
                .iter()
                .find(|s| s.stage == "probe_start")
                .cloned()
                .unwrap_or_else(|| phase("entry")),
            free: phase("free"),
            incoming: phase("collision"),
            projected,
            rebuilt,
        });
        if all_pending.is_some() {
            break;
        }
    }
    Replay {
        frames,
        wheel_zero,
        all_pending,
        final_state: sim.snapshot(),
    }
}

#[test]
#[ignore = "identical-state continuation; probe travel and reconstructed body points under /tmp"]
fn report_saved_landing_handoffs() {
    let mut summary = String::from(
        "handoff,mode,initial_roll,initial_pitch,initial_v0,initial_mean_v,first_v0_reflection_ms,all_initial_pending_reflected_ms,rigid_gap_before_reflection,free_gap,rebuilt_gap,incoming_v0,outgoing_v0,mean_before,mean_after\n",
    );
    for (name, start) in handoffs() {
        for (mode, hz, source, fixes, experimental) in [
            ("native-source", 21, true, false, false),
            ("modern21", 21, false, true, true),
            ("modern60", 60, false, true, true),
            ("modern120", 120, false, true, true),
            ("modern240", 240, false, true, true),
            ("unfixed21", 21, false, false, true),
            ("unfixed120", 120, false, false, true),
            ("base120-fixed", 120, false, true, false),
            ("base120-unfixed", 120, false, false, false),
        ] {
            // Fractional modern handoffs are not original Java states; do not
            // label a SOURCE replay of them as native evidence.
            if source && name != "native-after-two-updates" {
                continue;
            }
            let mut sim = rotation::simulation(hz, fixes, experimental, FALL);
            let replay = resume(&mut sim, &start, source);
            let rate = if source { 1100.0 / 53.0 } else { f64::from(hz) };
            write_summary(&mut summary, name, mode, &start, &replay, rate);
            let mut csv = String::from(
                "tick,time_ms,rigid_y_before,free_y,projected_y,rebuilt_y,incoming_v0,outgoing_v0,mean_before,mean_after,centroid_before,centroid_free,centroid_projected,centroid_rebuilt,roll,pitch,height_before,height\n",
            );
            for f in replay.frames {
                let values = [
                    f.start.points[1][0],
                    f.free.points[1][0],
                    f.projected.points[1][0],
                    f.rebuilt.points[1][0],
                    f.incoming.velocity[0],
                    f.projected.velocity[0],
                    mean(f.incoming.velocity),
                    mean(f.projected.velocity),
                    mean(f.start.points[1]),
                    mean(f.free.points[1]),
                    mean(f.projected.points[1]),
                    mean(f.rebuilt.points[1]),
                    f.rebuilt.pose[0],
                    f.rebuilt.pose[1],
                    250.0 - f.start.origin[1],
                    250.0 - f.rebuilt.origin[1],
                ];
                writeln!(
                    csv,
                    "{},{},{}",
                    f.tick,
                    f64::from(f.tick) * 1000.0 / rate,
                    values.map(|v| v.to_string()).join(",")
                )
                .unwrap();
            }
            fs::write(
                std::env::temp_dir().join(format!("nfm-handoff-{name}-{mode}.csv")),
                csv,
            )
            .unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-handoff-summary.csv"),
        summary,
    )
    .unwrap();
}
fn mean(v: [f32; 4]) -> f32 {
    v.into_iter().sum::<f32>() / 4.0
}
fn time(t: Option<u32>, rate: f64) -> String {
    t.map_or_else(String::new, |t| (f64::from(t) * 1000.0 / rate).to_string())
}
fn write_summary(
    csv: &mut String,
    name: &str,
    mode: &str,
    start: &Snapshot,
    replay: &Replay,
    rate: f64,
) {
    let c = &start.cars[0];
    write!(
        csv,
        "{name},{mode},{},{},{},{},{},{}",
        c.physics.pxy,
        c.physics.pzy,
        c.physics.scy[0],
        mean(c.physics.scy),
        time(replay.wheel_zero, rate),
        time(replay.all_pending, rate)
    )
    .unwrap();
    if let Some(tick) = replay.wheel_zero {
        let f = &replay.frames[usize::try_from(tick - 1).unwrap()];
        for value in [
            250.0 - f.start.points[1][0],
            250.0 - f.free.points[1][0],
            250.0 - f.rebuilt.points[1][0],
            f.incoming.velocity[0],
            f.projected.velocity[0],
            mean(f.incoming.velocity),
            mean(f.projected.velocity),
        ] {
            write!(csv, ",{value}").unwrap();
        }
    } else {
        csv.push_str(",,,,,,,");
    }
    csv.push('\n');
}

#[test]
fn saved_partial_landing_states_resume_deterministically_at_each_rate() {
    for (_, start) in handoffs() {
        assert!(start.cars[0].physics.scy[0] > 0.0);
        for hz in [21, 60, 120, 240] {
            let mut sim = rotation::simulation(hz, true, true, FALL);
            let first = resume(&mut sim, &start, false);
            assert!(
                first.all_pending.is_some(),
                "all pending channels must reflect within the observation window"
            );
            let again = resume(&mut sim, &start, false);
            assert_eq!(first.final_state, again.final_state);
            assert_eq!(first.wheel_zero, again.wheel_zero);
            assert_eq!(first.all_pending, again.all_pending);
        }
    }
}

#[test]
fn native_partial_landing_handoff_and_its_next_contact_match_java() {
    let (_, start) = handoffs().remove(0);
    let fixture = include_str!("../../../../../tests/fixtures/landing_long_rebound_visual.csv");
    rotation::assert_native_row(&start, fixture.lines().nth(2).unwrap());
    let mut sim = rotation::simulation(21, false, false, FALL);
    let replay = resume(&mut sim, &start, true);
    assert_eq!(
        replay.frames.len(),
        1,
        "native next authored update reflects the remaining channel"
    );
    rotation::assert_native_row(&replay.final_state, fixture.lines().nth(3).unwrap());
}

#[test]
fn native_corner_can_miss_contact_and_reflect_on_return_without_any_extension() {
    let (_, native) = handoffs().remove(0);
    for (lift, fixture, first_reflection) in [
        (
            0.0,
            include_str!("../../../../../tests/fixtures/landing_handoff_control_visual.csv"),
            1,
        ),
        (
            70.0,
            include_str!("../../../../../tests/fixtures/landing_handoff_raised_visual.csv"),
            8,
        ),
    ] {
        let mut start = native.clone();
        start.cars[0].body.y -= lift;
        let mut sim = rotation::simulation(21, false, false, FALL);
        sim.restore(&start);
        let mut rows = fixture.lines().skip(1);
        rotation::assert_native_row(&sim.snapshot(), rows.next().unwrap());
        let mut reflected = None;
        for (i, row) in rows.enumerate() {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            sim.step_legacy_reference([Input::NEUTRAL]);
            let state = sim.snapshot();
            rotation::assert_native_row(&state, row);
            if reflected.is_none() && state.cars[0].physics.scy[0] < 0.0 {
                reflected = Some(i + 1);
            }
        }
        // Qualify this controlled source sequence, not a desired cross-rate time.
        assert_eq!(reflected, Some(first_reflection));
    }
}

#[test]
fn partial_landing_free_probes_deform_in_a_way_no_rigid_pose_can_retain() {
    let (_, start) = handoffs().remove(0);
    let skew = |v: [f32; 4]| v[0] + v[3] - v[1] - v[2];
    // The stock anchors form a parallelogram, so opposite corners have the same
    // sum after ANY rigid rotation/translation. One-corner reflection breaks
    // that identity for their independently stored vertical velocities.
    let geometry = CarDefinition::tornado().geometry();
    for a in [geometry.keyx, geometry.keyz] {
        assert_eq!(a[0] + a[3], a[1] + a[2]);
    }
    let velocity_skew = skew(start.cars[0].physics.scy);
    assert!(velocity_skew > 160.0);
    for hz in [60, 120, 240] {
        let mut sim = rotation::simulation(hz, true, true, FALL);
        let replay = resume(&mut sim, &start, false);
        let first = &replay.frames[0];
        assert!(!first.projected.support[1]);
        assert_eq!(first.free.points, first.projected.points);
        let h = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
        let expected = h * velocity_skew;
        assert!(skew(first.start.points[1]).abs() < 0.001);
        assert!((skew(first.free.points[1]) - expected).abs() < 0.001);
        assert!(skew(first.rebuilt.points[1]).abs() < 0.001);
        assert!((mean(first.free.points[1]) - mean(first.rebuilt.points[1])).abs() < 0.001);
        // Nothing in reconstruction reconciles those retained channel rates
        // with the new rigid geometry, in either Java or the modern path.
        assert_eq!(first.projected.velocity, first.rebuilt.velocity);
    }
}

#[test]
fn the_first_contact_difference_is_present_before_pair_rotation_runs() {
    let (_, start) = handoffs().remove(0);
    let mut native = rotation::simulation(21, false, false, FALL);
    let native = resume(&mut native, &start, true);
    let native = &native.frames[0];
    let mut fine = rotation::simulation(120, true, true, FALL);
    let fine = resume(&mut fine, &start, false);
    let fine = &fine.frames[0];
    // Source probes reach the floor in one long prediction. Fine probes do not
    // reach even the five-cm skin, before either angular response is evaluated.
    assert!(native.free.points[1][0] > 250.0);
    assert!(fine.free.points[1][0] < 245.0);
    assert_eq!(native.projected.points[1][0], 250.0);
    assert!(native.projected.velocity[0] < 0.0);
    assert_eq!(fine.free.points, fine.projected.points);
    assert!(fine.projected.velocity[0] > 0.0);
    for first in [native, fine] {
        assert_eq!(first.free.pose, first.projected.pose);
    }
    // The subsequent turn can affect the next prediction, not retroactively
    // change whether this prediction reached the floor.
    assert_ne!(fine.projected.pose, fine.rebuilt.pose);
}

#[test]
fn independently_continuing_a_pending_probe_reaches_the_floor_but_leaves_the_rigid_anchor() {
    let (_, start) = handoffs().remove(0);
    let mut sim = rotation::simulation(120, true, true, FALL);
    let replay = resume(&mut sim, &start, false);
    let y0 = f64::from(replay.frames[0].start.points[1][0]);
    let v0 = f64::from(start.cars[0].physics.scy[0]);
    let h = f64::from(crate::race::LEGACY_UPDATES_PER_SECOND) / 120.0;
    let (mut shadow_y, mut shadow_v) = (y0, v0);
    let mut reached = None;
    for f in &replay.frames {
        // Passive counterfactual only: carry the initial corner's free travel
        // instead of rebuilding it. Do not feed this point into contact,
        // angular response, snapshots or an imagined persistent solver.
        shadow_y += shadow_v * h + 3.5 * h * h;
        shadow_v += 7.0 * h;
        let elapsed = f64::from(f.tick) * h;
        let exact = y0 + v0 * elapsed + 3.5 * elapsed * elapsed;
        assert!((shadow_y - exact).abs() < 1e-9);
        if shadow_y > 245.0 {
            reached = Some(f);
            break;
        }
    }
    let first = reached.expect("the uninterrupted free trajectory reaches the floor band");
    assert_eq!(first.tick, 4);
    assert!(first.tick < replay.wheel_zero.unwrap());
    assert!(first.projected.velocity[0] > 0.0);
    assert!(250.0 - first.rebuilt.points[1][0] > 60.0);
    // This demonstrates both the benefit (no lost travel) and the separation
    // problem. It does not qualify carrying unrelated points as a game solver.
    let exact_entry = ((v0 * v0 + 14.0 * (245.0 - y0)).sqrt() - v0) / 7.0;
    assert!(exact_entry > 3.0 * h && exact_entry < 4.0 * h);
}
