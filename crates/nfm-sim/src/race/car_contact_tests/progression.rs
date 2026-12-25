//! Follow a directed wheel pair across an uninterrupted run of overlap.
use super::*;
use collision_trace::Sample;

#[derive(Clone, Copy)]
struct Hit {
    sample: Sample,
    angles: [f32; 6],
    tick: u32,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

fn rotation(a: [f32; 6], b: [f32; 6]) -> f32 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| ((x - y + 180.).rem_euclid(360.) - 180.).abs())
        .fold(0., f32::max)
}

fn relative(v: [[f32; 3]; 2]) -> [f32; 3] {
    std::array::from_fn(|i| v[1][i] - v[0][i])
}

#[derive(Default)]
struct Summary {
    damage: [i32; 3],
    repeats: Vec<[f32; 6]>,
}

impl Summary {
    fn report(&self, hz: u32) {
        let medians: [f32; 6] = std::array::from_fn(|i| {
            let mut values = self.repeats.iter().map(|row| row[i]).collect::<Vec<_>>();
            values.sort_by(f32::total_cmp);
            let mid = values.len() / 2;
            values[mid].midpoint(values[(values.len() - 1) / 2])
        });
        println!(
            "PROGRESSION {hz} first/reentry/repeat={:?} repeats={} medians={medians:.2?}",
            self.damage,
            self.repeats.len()
        );
    }
}

fn trace(mut sim: Simulation, id: usize, hz: u32, summary: &mut Summary) {
    let mut seen = [[false; 16]; 2];
    let mut last = [[None::<Hit>; 16]; 2];
    for tick in 0..hz.max(21) {
        let mut next = [[None; 16]; 2];
        let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
        for s in samples {
            let slot = s.ids[0];
            let pair = s.wheels[0] * 4 + s.wheels[1];
            let old = last[slot][pair];
            next[slot][pair] = old;
            let damage = s.damage.iter().sum::<i32>();
            if damage == 0 {
                continue;
            }
            let [a, b] = s
                .ids
                .map(|i| sim.world.get::<VehicleBody>(sim.entities[i]).unwrap());
            let angles = [a.xz, a.xy, a.zy, b.xz, b.xy, b.zy];
            let depth = s.envelope - s.probe_distance;
            if let Some(previous) = old {
                summary.damage[2] += damage;
                let p = previous.sample;
                let travel = distance(p.probe_delta, s.probe_delta);
                let turn = rotation(angles, previous.angles);
                let dv = distance(relative(p.after), relative(s.before));
                let elapsed = tick - previous.tick;
                let old_depth = p.envelope - p.probe_distance;
                let approach = p.probe_distance - s.probe_distance;
                summary
                    .repeats
                    .push([travel, turn, old_depth, depth, approach, dv]);
                println!(
                    "REPEAT {hz} {id} {tick} {slot} {pair} {damage} {elapsed} {travel} {turn} {old_depth} {depth} {approach} {dv}"
                );
            } else {
                let reentry = seen[slot][pair];
                summary.damage[usize::from(reentry)] += damage;
                seen[slot][pair] = true;
                let kind = if reentry { "REENTRY" } else { "FIRST" };
                println!("{kind} {hz} {id} {tick} {slot} {pair} {damage}");
            }
            next[slot][pair] = Some(Hit {
                sample: s,
                angles,
                tick,
            });
        }
        last = next;
        sim.world.run_system_once(drive).unwrap();
    }
}

#[test]
#[ignore = "per-pair motion between damaging wheel exchanges"]
fn report_contact_progression() {
    for hz in [0, 21, 30, 45, 60, 90, 120, 144, 180, 240] {
        let step = impact_step(hz, CarImpact::Original);
        trace(fixture(15, step, true), 1920, hz, &mut Summary::default());
        let mut summary = Summary::default();
        let mut id = 0;
        encounters(step, |sim| {
            trace(sim, id, hz, &mut summary);
            id += 1;
        });
        summary.report(hz);
    }
}

#[test]
fn opening_repeat_matches_the_saved_java_damage() {
    let mut sim = fixture(15, Step::SOURCE, true);
    let contact = |sim: &mut Simulation| {
        collision_trace::capture(|| sim.world.run_system_once(collide).unwrap())
            .into_iter()
            .find(|s| s.wheels == [0, 0])
            .unwrap()
    };
    let first = contact(&mut sim);
    assert_eq!(totals(&sim), [0, 1868]);
    sim.world.run_system_once(drive).unwrap();
    let second = contact(&mut sim);
    assert_eq!(totals(&sim), [439, 2443]);
    assert_eq!(second.damage, [439, 575]);
    assert!(second.probe_distance > first.probe_distance);
    assert!(second.center_separation > 0.0);
}

#[test]
#[ignore = "compare the saved opening repeat and the Masheen damage spike"]
fn report_progression_examples() {
    use collision_trace::Progression::{
        BlockReturns, Depth, EntryDepth, Growth, HalfTrack, HeldDepth, HeldOnce, Once, ReturnDepth,
    };
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    for hz in [0, 21, 30, 45, 60, 90, 120, 144, 180, 240] {
        for mode in [
            CarImpact::Original,
            CarImpact::Progress(Depth),
            CarImpact::Progress(HalfTrack),
            CarImpact::Progress(Growth),
            CarImpact::Progress(BlockReturns),
            CarImpact::Progress(HeldDepth),
            CarImpact::Progress(EntryDepth),
            CarImpact::Progress(ReturnDepth),
            CarImpact::Progress(Once),
            CarImpact::Progress(HeldOnce),
        ] {
            let step = impact_step(hz, mode);
            let mut opening = fixture(15, step, true);
            let mut spike = launch(&def, 160., -120., 0., 980., step);
            let mut second = None;
            let mut damage = [0; 2];
            for tick in 0..hz.max(21) {
                for (id, sim) in [&mut opening, &mut spike].into_iter().enumerate() {
                    let before = totals(sim);
                    sim.world.run_system_once(collide).unwrap();
                    let after = totals(sim);
                    let change = after[0] - before[0] + after[1] - before[1];
                    damage[id] += change;
                    if id == 0 && tick > 0 && change > 0 && second.is_none() {
                        second = Some((tick, change));
                    }
                    sim.world.run_system_once(drive).unwrap();
                }
            }
            println!("EXAMPLE {hz} {mode:?} second={second:?} damage={damage:?}");
        }
    }
}

#[test]
fn contraction_retains_the_first_transfer_until_clearance() {
    use collision_trace::{
        Anchor,
        Progression::{BlockReturns, Depth, EntryDepth, HeldDepth, ReturnDepth},
    };
    let entry = Anchor {
        delta: [0., 0., 80.],
        depth: 20.,
        entry_radius_sq: 10000.,
        interrupted: false,
    };
    let nearby = Anchor {
        delta: [0., 0., 85.],
        depth: 10.,
        entry_radius_sq: 9025.,
        interrupted: false,
    };
    let mut regular = Some(entry);
    Depth.miss(&mut regular, 90. * 90.);
    assert!(regular.is_none());
    for rule in [BlockReturns, HeldDepth, EntryDepth, ReturnDepth] {
        let mut slot = Some(entry);
        rule.miss(&mut slot, 90. * 90.);
        assert!(!rule.allows(slot.unwrap(), nearby, 65.));
        let deeper = Anchor {
            delta: [0., 0., 55.],
            depth: 40.,
            ..nearby
        };
        assert_eq!(
            rule.allows(slot.unwrap(), deeper, 65.),
            rule != BlockReturns
        );
        rule.miss(&mut slot, 100. * 100.);
        assert!(slot.is_none());
    }
}

#[test]
fn interrupted_pair_replays_without_losing_the_opening_hit() {
    use collision_trace::Progression::BlockReturns;
    let step = impact_step(120, CarImpact::Progress(BlockReturns));
    let mut opening = fixture(15, step, true);
    opening.world.run_system_once(collide).unwrap();
    opening.world.run_system_once(drive).unwrap();
    opening.world.run_system_once(collide).unwrap();
    assert_eq!(totals(&opening), [439, 2443]);
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    let mut sim = launch(&def, 160., -120., 0., 980., step);
    let advance = |s: &mut Simulation| {
        s.world.run_system_once(collide).unwrap();
        s.world.run_system_once(drive).unwrap();
    };
    for _ in 0..12 {
        advance(&mut sim);
    }
    let gap = sim.snapshot();
    assert!(
        gap.cars[1].integration.anchors.as_ref().unwrap()[12]
            .unwrap()
            .interrupted
    );
    for _ in 12..30 {
        advance(&mut sim);
    }
    let outcome = sim.snapshot();
    sim.restore(&gap);
    for _ in 12..30 {
        advance(&mut sim);
    }
    assert_eq!(sim.snapshot(), outcome);
}
