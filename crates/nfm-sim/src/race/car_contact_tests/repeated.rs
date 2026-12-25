use super::impact_analysis::{encounters, impact_step, totals};
use super::*;
use crate::legacy_physics::collision_trace;

fn policy(clear_dominance: bool, cap_radius: bool, guard_opening: bool) -> CarImpact {
    CarImpact::Repeated {
        clear_dominance,
        cap_radius,
        guard_opening,
    }
}

fn positions(sim: &Simulation) -> ([f32; 2], f32) {
    let [a, b] = [0, 1].map(|i| sim.world.get::<VehicleBody>(sim.entities[i]).unwrap());
    ([a.y, b.y], b.z - a.z)
}

#[derive(Default)]
struct Observation {
    damage: i32,
    rebound: Option<f32>,
    rise: f32,
    timed_speed: Option<f32>,
}

fn observe(sim: Simulation, hz: u32) -> Observation {
    observe_motion(sim, hz, |_, _| {})
}

fn observe_motion(
    mut sim: Simulation,
    hz: u32,
    mut sample: impl FnMut(&Simulation, [f32; 2]),
) -> Observation {
    let duration = if hz == 0 { 21 } else { hz };
    let window = if hz == 0 { 1 } else { (hz + 10) / 20 };
    let seconds = if hz == 0 {
        53.0 / 1100.0
    } else {
        window as f32 / hz as f32
    };
    let mut first = None;
    let mut start_gap = 0.0;
    let mut prior_gap = 0.0;
    let mut gap_150 = 0.0;
    let mut result = Observation::default();
    for tick in 0..duration + 10 * window {
        if tick >= duration && first.is_none_or(|(t, _)| tick >= t + 10 * window) {
            break;
        }
        let before = totals(&sim);
        if first.is_none() {
            let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
            if !samples.is_empty() {
                first = Some((tick, positions(&sim).0));
                prior_gap = positions(&sim).1;
            }
        } else {
            sim.world.run_system_once(collide).unwrap();
        }
        if tick < duration {
            let after = totals(&sim);
            result.damage += after[0] - before[0] + after[1] - before[1];
        }
        sim.world.run_system_once(drive).unwrap();
        if let Some((start, y)) = first {
            let elapsed = tick + 1 - start;
            let (height, gap) = positions(&sim);
            // Interpolate the same elapsed endpoints even at rates for
            // which 150 and 200 ms do not land on tick boundaries.
            if hz != 0 {
                let end = elapsed * 1000;
                let at = |ms: u32| {
                    let target = ms * hz;
                    (end - 1000 < target && target <= end)
                        .then(|| gap + (prior_gap - gap) * (end - target) as f32 / 1000.)
                };
                if let Some(g) = at(150) {
                    gap_150 = g;
                }
                if let Some(g) = at(200) {
                    result.timed_speed = Some((g - gap_150) / 5.);
                }
                prior_gap = gap;
            }
            if (hz == 0 && elapsed <= 10) || (hz != 0 && 2 * elapsed <= hz) {
                sample(&sim, y);
            }
            if elapsed <= 10 * window {
                result.rise = result.rise.max(y[0] - height[0]).max(y[1] - height[1]);
            }
            if elapsed == 3 * window {
                start_gap = gap;
            }
            if elapsed == 4 * window {
                result.rebound = Some((gap - start_gap) / (100.0 * seconds));
            }
        }
    }
    result
}

fn sweep(hz: u32, response: CarImpact) -> Vec<Observation> {
    let mut rows = Vec::new();
    encounters(impact_step(hz, response), |sim| rows.push(observe(sim, hz)));
    rows
}

fn report(name: &str, rows: &[Observation], source: &[Observation], worst: &[usize]) {
    assert_eq!(rows.len(), 1920);
    let mut damage = rows.iter().map(|r| r.damage).collect::<Vec<_>>();
    damage.sort_unstable();
    let mut speed = Vec::new();
    let mut damage_errors = Vec::new();
    let mut rebound_errors = Vec::new();
    let mut reversals = 0;
    let mut rise = Vec::new();
    for (r, s) in rows.iter().zip(source) {
        damage_errors.push(r.damage.abs_diff(s.damage));
        if let (Some(v), Some(reference)) = (r.rebound, s.rebound) {
            rebound_errors.push((v - reference).abs());
            reversals += usize::from((v > 0.0) != (reference > 0.0));
            speed.push(v);
            rise.push(r.rise);
        }
    }
    damage_errors.sort_unstable();
    rebound_errors.sort_by(f32::total_cmp);
    let p90 = |len: usize| (9 * len).div_ceil(10) - 1;
    println!(
        "PAIRED {name} damage_p90={} rebound_p90={:.2} direction_changes={reversals}/{}",
        damage_errors[p90(damage_errors.len())],
        rebound_errors[p90(rebound_errors.len())],
        speed.len()
    );
    speed.sort_by(f32::total_cmp);
    rise.sort_by(f32::total_cmp);
    let high = worst.iter().map(|&i| rows[i].damage).sum::<i32>();
    let p = |n: usize| damage[(n * damage.len()).div_ceil(100) - 1];
    println!(
        "RESULT {name} median={} p95={} p99={} max={} worst20={high} speed={:.2} positive={}/{} rise={:.1} total={}",
        f64::from(damage[959] + damage[960]) / 2.0,
        p(95),
        p(99),
        p(100),
        speed[speed.len() / 2],
        speed.iter().filter(|&&v| v > 0.0).count(),
        speed.len(),
        rise[rise.len() / 2],
        damage.iter().sum::<i32>()
    );
}

#[test]
#[ignore = "paired damage and rebound across repeated-impact rules"]
fn report_repeated_impacts() {
    let source = sweep(0, CarImpact::Original);
    let regular = sweep(120, CarImpact::Original);
    let mut worst = (0..regular.len()).collect::<Vec<_>>();
    worst.sort_by_key(|&i| std::cmp::Reverse(regular[i].damage));
    worst.truncate(20);
    report("source", &source, &source, &worst);
    report("regular", &regular, &source, &worst);
    for (name, clear, cap, guard) in [
        ("clear", true, false, false),
        ("cap", false, true, false),
        ("guard", false, false, true),
        ("clear+cap", true, true, false),
        ("clear+guard", true, false, true),
        ("cap+guard", false, true, true),
        ("all", true, true, true),
    ] {
        report(
            name,
            &sweep(120, policy(clear, cap, guard)),
            &source,
            &worst,
        );
    }
    for hz in [21, 60, 120, 240] {
        report(
            &format!("relative-{hz}"),
            &sweep(hz, CarImpact::Relative),
            &source,
            &worst,
        );
        report(
            &format!("outward-{hz}"),
            &sweep(hz, CarImpact::Outward),
            &source,
            &worst,
        );
        if hz == 120 {
            continue;
        }
        report(
            &format!("regular-{hz}"),
            &sweep(hz, CarImpact::Original),
            &source,
            &worst,
        );
        report(
            &format!("all-{hz}"),
            &sweep(hz, policy(true, true, true)),
            &source,
            &worst,
        );
    }
}

#[test]
fn clearing_dominance_prevents_a_distant_transfer_after_broadphase_exit() {
    for clear in [false, true] {
        let mut sim = fixture(13, impact_step(120, policy(clear, false, false)), true);
        sim.world.run_system_once(collide).unwrap();
        sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 1000.0;
        for (i, e) in sim.entities.iter().copied().enumerate() {
            sim.world.get_mut::<VehiclePhysics>(e).unwrap().scz =
                [if i == 0 { 900.0 } else { -100.0 }; 4];
        }
        let before = totals(&sim);
        sim.world.run_system_once(collide).unwrap();
        let state = sim.snapshot();
        assert!(!state.cars[0].physics.caught[1]);
        assert_eq!(state.cars[0].physics.dominate[1], !clear);
        assert_eq!(totals(&sim) == before, clear);
    }
}

#[test]
fn radius_limit_survives_rollback_and_releases_only_after_raw_clearance() {
    let mut sim = fixture(13, impact_step(120, policy(false, true, false)), true);
    sim.world.run_system_once(collide).unwrap();
    let entry = sim.snapshot();
    let mut uncapped = entry.clone();
    uncapped.cars[0].integration.contact_speeds.clear();
    assert_ne!(entry.digest(), uncapped.digest());
    for start in [&uncapped, &entry] {
        sim.restore(start);
        sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 900.0;
        for (i, e) in sim.entities.iter().copied().enumerate() {
            sim.world.get_mut::<VehiclePhysics>(e).unwrap().scz =
                [if i == 0 { 900.0 } else { -100.0 }; 4];
        }
        let before = totals(&sim);
        sim.world.run_system_once(collide).unwrap();
        assert_eq!(before == totals(&sim), start == &entry);
    }
    let held = sim.snapshot();
    sim.world.run_system_once(collide).unwrap();
    assert_eq!(held, sim.snapshot());
    sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 5000.0;
    sim.world.run_system_once(collide).unwrap();
    assert!(sim.snapshot().cars[0].integration.contact_speeds.is_empty());
}

#[test]
fn narrow_guard_requires_both_opening_signs() {
    for (speed, closing_centers) in [(120.0, true), (-120.0, false)] {
        let mut sim = fixture(13, impact_step(120, policy(false, false, true)), true);
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .scz = [-120.0, speed, speed, 120.0];
        let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
        assert!(
            samples
                .iter()
                .any(|s| s.pair_separation < 0.0 && s.transfers != 0)
        );
        let opening = samples
            .iter()
            .filter(|s| s.pair_separation > 0.0)
            .collect::<Vec<_>>();
        assert!(!opening.is_empty());
        assert!(
            opening
                .iter()
                .all(|s| (s.center_separation < 0.0) == closing_centers)
        );
        assert_eq!(opening.iter().any(|s| s.transfers != 0), closing_centers);
    }
}

#[path = "envelopes.rs"]
mod envelopes;

#[test]
fn repeated_transfers_preserve_entry_and_replay_held_contact() {
    for mode in [
        CarImpact::Outward,
        CarImpact::Relative,
        CarImpact::Ramp {
            percent: 15,
            follow_only: true,
        },
    ] {
        let mut sim = fixture(13, impact_step(120, mode), true);
        let mut control = fixture(13, impact_step(120, CarImpact::Original), true);
        sim.world.run_system_once(collide).unwrap();
        control.world.run_system_once(collide).unwrap();
        let mut expected = control.snapshot();
        let entry = sim.snapshot();
        assert!(entry.cars[0].integration.car_contacts.contains(1));
        expected.cars[0].integration.car_contacts = entry.cars[0].integration.car_contacts;
        assert_eq!(entry, expected);

        for (speed, allowed) in [(-150.0, mode != CarImpact::Outward), (150.0, true)] {
            let mut held = entry.clone();
            held.cars[0].physics.scz = [speed; 4];
            held.cars[1].physics.scz = [0.0; 4];
            sim.restore(&held);
            let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
            assert!(!samples.is_empty());
            assert_eq!(samples.iter().any(|s| s.transfers & 2 != 0), allowed);
            let after = sim.snapshot();
            sim.restore(&held);
            sim.world.run_system_once(collide).unwrap();
            assert_eq!(sim.snapshot(), after);
        }
    }
}

#[test]
#[ignore = "compare geometric repeat eligibility with original transfers"]
fn report_progression_rules() {
    use collision_trace::Progression::{Depth, Growth, HalfTrack};
    let source = sweep(0, CarImpact::Original);
    let regular = sweep(120, CarImpact::Original);
    let mut worst = (0..regular.len()).collect::<Vec<_>>();
    worst.sort_by_key(|&i| std::cmp::Reverse(regular[i].damage));
    worst.truncate(20);
    for hz in [120, 60, 240, 21, 90, 144] {
        for mode in [
            CarImpact::Original,
            CarImpact::Progress(Depth),
            CarImpact::Progress(HalfTrack),
            CarImpact::Progress(Growth),
        ] {
            let rows = sweep(hz, mode);
            report(&format!("{hz}-{mode:?}"), &rows, &source, &worst);
        }
    }
}

#[test]
#[ignore = "separate the effects of retaining contact and limiting wheel transfers"]
fn report_hysteresis() {
    use collision_trace::Progression::{
        BlockReturns, Depth, EntryDepth, HeldDepth, HeldOnce, Once, ReturnDepth,
    };
    let source = sweep(0, CarImpact::Original);
    let regular = sweep(120, CarImpact::Original);
    let mut worst = (0..regular.len()).collect::<Vec<_>>();
    worst.sort_by_key(|&i| std::cmp::Reverse(regular[i].damage));
    worst.truncate(20);
    for hz in [120, 60, 240, 21, 90, 144] {
        for mode in [
            CarImpact::Original,
            CarImpact::Progress(BlockReturns),
            CarImpact::Progress(Depth),
            CarImpact::Progress(HeldDepth),
            CarImpact::Progress(EntryDepth),
            CarImpact::Progress(ReturnDepth),
            CarImpact::Progress(Once),
            CarImpact::Progress(HeldOnce),
        ] {
            let rows = sweep(hz, mode);
            report(&format!("{hz}-{mode:?}"), &rows, &source, &worst);
            println!("MASHEEN {hz} {mode:?} {}", rows[1122].damage);
        }
    }
}

#[test]
#[ignore = "compare wheel limits at fixed collision rules"]
fn report_wheel_clamps() {
    use crate::legacy_physics::contact_trace::Horizontal;
    let source = sweep(0, CarImpact::Original);
    let regular = sweep(120, CarImpact::Original);
    let mut worst = (0..regular.len()).collect::<Vec<_>>();
    worst.sort_by_key(|&i| std::cmp::Reverse(regular[i].damage));
    worst.truncate(20);
    for hz in [120, 60, 240, 21, 90, 144] {
        for mode in [
            Horizontal::Original,
            Horizontal::Project,
            Horizontal::Rescale,
            Horizontal::NoClamp,
        ] {
            let rows = mode.during(|| sweep(hz, CarImpact::Original));
            report(&format!("{hz}-{mode:?}"), &rows, &source, &worst);
            println!("MASHEEN {hz} {mode:?} {}", rows[1122].damage);
        }
    }
}

#[test]
#[ignore = "rate-to-rate differences for identical starts and elapsed windows"]
fn report_clamp_consistency() {
    use crate::legacy_physics::contact_trace::Horizontal;
    for mode in [
        Horizontal::Original,
        Horizontal::Project,
        Horizontal::Settle,
        Horizontal::KeepFirst,
        Horizontal::Rescale,
    ] {
        let mut grid = Vec::new();
        for hz in [21, 30, 45, 60, 90, 120, 144, 180, 240] {
            let rows = mode.during(|| sweep(hz, CarImpact::Original));
            println!("CASE 1122 {mode:?} {hz} {}", rows[1122].damage);
            grid.push((hz, rows));
        }
        report_spread(&format!("{mode:?}"), &grid);
    }
}

fn report_spread(name: &str, grid: &[(u32, Vec<Observation>)]) {
    for minimum in [21, 60] {
        let mut damage = Vec::new();
        let mut rebound = Vec::new();
        let mut flips = 0;
        for id in 0..1920 {
            let mut lo = i32::MAX;
            let mut hi = i32::MIN;
            let mut slow = f32::INFINITY;
            let mut fast = f32::NEG_INFINITY;
            let mut matched = true;
            for (_, rows) in grid.iter().filter(|(hz, _)| *hz >= minimum) {
                let r = &rows[id];
                lo = lo.min(r.damage);
                hi = hi.max(r.damage);
                assert_eq!(r.rebound.is_some(), r.timed_speed.is_some());
                if let Some(v) = r.timed_speed {
                    slow = slow.min(v);
                    fast = fast.max(v);
                } else {
                    matched = false;
                }
            }
            damage.push(hi - lo);
            if matched {
                rebound.push(fast - slow);
                flips += usize::from(slow <= 0. && fast > 0.);
            }
        }
        damage.sort_unstable();
        rebound.sort_by(f32::total_cmp);
        let p = |n: usize, len: usize| (n * len).div_ceil(100) - 1;
        println!(
            "SPREAD {name} {minimum} damage p50={:.1} p90={} p99={} max={} speed p90={:.2} p99={:.2} flips={flips}/{}",
            f64::midpoint(f64::from(damage[959]), f64::from(damage[960])),
            damage[p(90, 1920)],
            damage[p(99, 1920)],
            damage[1919],
            rebound[p(90, rebound.len())],
            rebound[p(99, rebound.len())],
            rebound.len()
        );
    }
}

#[path = "clamp_motion.rs"]
mod clamp_motion;

#[test]
#[ignore = "momentum transition sensitivity across matching starts"]
fn report_momentum_ramps() {
    use crate::legacy_physics::contact_trace::Horizontal;
    for (mode, percent, follow_only) in [
        (Horizontal::Original, 0, false),
        (Horizontal::Project, 0, false),
        (Horizontal::Project, 5, false),
        (Horizontal::Project, 15, false),
        (Horizontal::Project, 30, false),
        (Horizontal::Project, 100, false),
        (Horizontal::Project, 5, true),
        (Horizontal::Project, 15, true),
        (Horizontal::Project, 30, true),
        (Horizontal::Project, 100, true),
    ] {
        let policy = if percent == 0 {
            CarImpact::Original
        } else {
            CarImpact::Ramp {
                percent,
                follow_only,
            }
        };
        let name = format!("{mode:?}-{percent}-{follow_only}");
        compare_rates(mode, policy, &name);
    }
}

#[test]
#[ignore = "partially transfer on either side of a momentum tie"]
fn report_centered_ramps() {
    use crate::legacy_physics::contact_trace::Horizontal;
    for percent in [5, 15] {
        compare_rates(
            Horizontal::Project,
            CarImpact::Centered(percent),
            &format!("center-{percent}"),
        );
    }
}

fn compare_rates(
    mode: crate::legacy_physics::contact_trace::Horizontal,
    policy: CarImpact,
    name: &str,
) {
    let mut grid = Vec::new();
    for hz in [21, 30, 45, 60, 90, 120, 144, 180, 240] {
        let rows = mode.during(|| sweep(hz, policy));
        let mut damage = rows.iter().map(|r| r.damage).collect::<Vec<_>>();
        damage.sort_unstable();
        let mut speed = rows
            .iter()
            .filter_map(|r| r.timed_speed)
            .collect::<Vec<_>>();
        speed.sort_by(f32::total_cmp);
        println!(
            "RAMP {name} {hz} {} {} {} {:.2} {} {}",
            (damage[959] + damage[960]) as f32 / 2.,
            damage[1900],
            damage[1919],
            speed[speed.len() / 2],
            rows[1122].damage,
            damage.iter().sum::<i32>()
        );
        grid.push((hz, rows));
    }
    report_spread(name, &grid);
}

#[test]
#[ignore = "geometry-based first impact sharing across matched rates"]
fn report_shared_rates() {
    use crate::legacy_physics::{collision_trace::Reach, contact_trace::Horizontal};
    for reach in [Reach::Limited, Reach::HalfTrack, Reach::SpeedBonus] {
        compare_rates(
            Horizontal::Project,
            CarImpact::Share(reach),
            &format!("{reach:?}"),
        );
    }
}

#[test]
#[ignore = "compare sharing motion without extra damage on entry"]
fn report_carried_rates() {
    use crate::legacy_physics::{collision_trace::Reach, contact_trace::Horizontal};
    for reach in [Reach::Carry, Reach::Fade, Reach::Divide] {
        compare_rates(
            Horizontal::Project,
            CarImpact::Share(reach),
            &format!("{reach:?}"),
        );
    }
}

#[test]
#[ignore = "locate the largest paired damage regressions"]
fn report_sharing_outliers() {
    use crate::legacy_physics::{collision_trace::Reach, contact_trace::Horizontal};
    Horizontal::Project.during(|| {
        for hz in [120, 240] {
            let original = sweep(hz, CarImpact::Original);
            for reach in [Reach::Carry, Reach::Fade, Reach::HalfTrack] {
                let shared = sweep(hz, CarImpact::Share(reach));
                let mut differences = shared
                    .iter()
                    .zip(&original)
                    .enumerate()
                    .map(|(id, (s, o))| (s.damage - o.damage, id))
                    .collect::<Vec<_>>();
                differences.sort_unstable();
                for &(delta, id) in differences.iter().rev().take(3) {
                    println!(
                        "OUTLIER {hz} {reach:?} {id} {} {delta}",
                        original[id].damage
                    );
                }
            }
        }
    });
}

#[test]
#[ignore = "distinguish first entry from a one-tick gap in probe overlap"]
fn report_sharing_encounter() {
    use crate::legacy_physics::{collision_trace::Reach, contact_trace::Horizontal};
    compare_rates(
        Horizontal::Project,
        CarImpact::Share(Reach::Encounter),
        "Encounter",
    );
}

#[test]
fn a_gap_between_wheel_contacts_does_not_restart_sharing_inside_broadphase() {
    use crate::legacy_physics::{collision_trace::Reach, contact_trace::Horizontal};
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    Horizontal::Project.during(|| {
        let mut results = Vec::new();
        for policy in [
            CarImpact::Original,
            CarImpact::Share(Reach::Carry),
            CarImpact::Share(Reach::Encounter),
        ] {
            let mut sim =
                impact_analysis::launch(&def, 160., -120., 0., 1020., impact_step(120, policy));
            let mut total = 0;
            let mut was_touching = false;
            let mut entries = Vec::new();
            for tick in 0..120 {
                let samples =
                    collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                let touching = !samples.is_empty();
                let damage = samples.iter().flat_map(|s| s.damage).sum::<i32>();
                total += damage;
                if touching && !was_touching {
                    entries.push((tick, damage));
                }
                if !touching && was_touching && policy == CarImpact::Share(Reach::Encounter) {
                    let state = sim.snapshot();
                    if state.cars[0].physics.caught[1] {
                        assert!(state.cars[0].integration.car_contacts.contains(1));
                    }
                }
                was_touching = touching;
                sim.world.run_system_once(drive).unwrap();
            }
            println!("REARM {policy:?} {entries:?} {total}");
            assert!(entries.len() >= 2);
            results.push((entries[0], total));
        }
        assert_eq!(results[0].0, results[1].0);
        assert_eq!(results[0], results[2]);
        assert!(results[1].1 > results[2].1);
    });
}

#[path = "follow_up.rs"]
mod follow_up;

#[test]
#[ignore = "separate eligibility feedback from impulse feedback within each directed pass"]
fn report_feedback_rates() {
    use crate::legacy_physics::contact_trace::Horizontal;
    std::thread::scope(|scope| {
        for (name, gate, impulse) in [
            ("live", false, false),
            ("gate", true, false),
            ("force", false, true),
            ("both", true, true),
        ] {
            scope.spawn(move || {
                let mode = if gate || impulse {
                    CarImpact::ReadEntry { gate, impulse }
                } else {
                    CarImpact::Original
                };
                compare_rates(Horizontal::Original, mode, name);
            });
        }
    });
}
