//! Distinguish changes in the speed-dependent radius from probe motion.
//! Follow the final gap before each directed pair's first damaging return.
use super::*;
use collision_trace::SquaredScan;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum Edge {
    #[default]
    Unavailable,
    Motion,
    Collision,
    Later,
}

fn boundary(
    old: Option<SquaredScan>,
    new: Option<SquaredScan>,
    pair: usize,
    entering: bool,
) -> Edge {
    let (Some(a), Some(b)) = (old, new) else {
        return Edge::Unavailable;
    };
    let d = b.distances[pair];
    // Hold the new geometry fixed. Try the previous radius, then the one
    // implied by the previous directed exchange before driving.
    if (d < a.radius) == entering {
        Edge::Motion
    } else if (d < a.radius_after) == entering {
        Edge::Collision
    } else {
        Edge::Later
    }
}

#[derive(Clone, Copy, Default)]
struct Gap {
    exit: Edge,
    entry: Edge,
    tick: u32,
    old_sq: f32,
    exit_sq: f32,
    returned: u32,
    max_sq: f32,
    distance_sq: f32,
}

#[derive(Clone, Copy, Default)]
struct Pair {
    seen: bool,
    hit: bool,
    gap: Gap,
}

#[derive(Default)]
struct Summary {
    edges: [[i32; 4]; 4],
    contained: i32,
    retained: i32,
    fixed_pose: i32,
    unavailable: i32,
}

struct Return {
    gap: Gap,
    slot: usize,
    pair: usize,
    damage: i32,
}

fn record(sim: &mut Simulation, hz: u32) -> Vec<Return> {
    let mut previous = [None; 2];
    let mut pairs = [[Pair::default(); 16]; 2];
    let mut returns = Vec::new();
    for tick in 0..hz.max(21) {
        let (scans, samples) =
            collision_trace::capture_scans(|| sim.world.run_system_once(collide).unwrap());
        let mut damage = [[0; 16]; 2];
        for s in samples {
            let pair = s.wheels[0] * 4 + s.wheels[1];
            damage[s.ids[0]][pair] = s.damage.iter().sum::<i32>();
        }
        for slot in 0..2 {
            let old: Option<SquaredScan> = previous[slot];
            let new = scans[slot];
            for (i, state) in pairs[slot].iter_mut().enumerate() {
                let inside = |s: SquaredScan| s.distances[i] < s.radius;
                let was = old.is_some_and(inside);
                let now = new.is_some_and(inside);
                if was && !now {
                    state.gap = Gap {
                        exit: boundary(old, new, i, false),
                        tick,
                        old_sq: old.unwrap().radius,
                        exit_sq: new.map_or(0.0, |s| s.radius),
                        distance_sq: new.map_or(f32::INFINITY, |s| s.distances[i]),
                        ..Gap::default()
                    };
                    state.hit = false;
                }
                if !now {
                    state.gap.max_sq = state
                        .gap
                        .max_sq
                        .max(new.map_or(f32::INFINITY, |s| s.distances[i]));
                    continue;
                }
                if !was {
                    state.gap.returned = tick;
                    state.gap.entry = boundary(old, new, i, true);
                }
                let amount = damage[slot][i];
                if amount > 0 {
                    if state.seen && !state.hit {
                        returns.push(Return {
                            gap: state.gap,
                            slot,
                            pair: i,
                            damage: amount,
                        });
                    }
                    state.seen = true;
                    state.hit = true;
                }
            }
        }
        previous = scans;
        sim.world.run_system_once(drive).unwrap();
    }
    returns
}

// Replay just the ticks preceding observed exits. Omitting collision for
// one tick changes both the next pose and the radius. Check them separately.
fn observe(mut sim: Simulation, hz: u32, id: usize, summary: &mut Summary) {
    let initial = sim.snapshot();
    let mut returns = record(&mut sim, hz);
    returns.sort_by_key(|r| r.gap.tick);
    sim.restore(&initial);
    let mut tick = 0;
    for r in returns {
        let gap = r.gap;
        summary.edges[gap.exit as usize][gap.entry as usize] += r.damage;
        if gap.max_sq < gap.old_sq {
            summary.contained += r.damage;
        }
        while tick + 1 < gap.tick {
            sim.world.run_system_once(collide).unwrap();
            sim.world.run_system_once(drive).unwrap();
            tick += 1;
        }
        let before = sim.snapshot();
        sim.world.run_system_once(drive).unwrap();
        let (alternate, _) =
            collision_trace::capture_scans(|| sim.world.run_system_once(collide).unwrap());
        sim.restore(&before);
        if let Some(scan) = alternate[r.slot] {
            if scan.distances[r.pair] < scan.radius {
                summary.retained += r.damage;
            }
            if gap.distance_sq < scan.radius {
                summary.fixed_pose += r.damage;
            }
            if id == 1122 {
                println!(
                    "FORK {hz} {} {} {:?} {:?} damage={} old_r={:.1} exit_r={:.1} return_tick={} gap_max={:.1} exit_d={:.1} alt_r={:.1} alt_d={:.1}",
                    gap.tick,
                    r.pair,
                    gap.exit,
                    gap.entry,
                    r.damage,
                    gap.old_sq.sqrt(),
                    gap.exit_sq.sqrt(),
                    gap.returned,
                    gap.max_sq.sqrt(),
                    gap.distance_sq.sqrt(),
                    scan.radius.sqrt(),
                    scan.distances[r.pair].sqrt()
                );
            }
        } else {
            summary.unavailable += r.damage;
        }
    }
}

#[test]
#[ignore = "distinguish motion, collision and drive at both boundaries of each return"]
fn report_reentry() {
    for hz in [0, 21, 30, 45, 60, 90, 120, 144, 180, 240] {
        let mut summary = Summary::default();
        let mut id = 0;
        encounters(impact_step(hz, CarImpact::Original), |sim| {
            observe(sim, hz, id, &mut summary);
            id += 1;
        });
        println!("EDGES {hz} {:?}", summary.edges);
        println!(
            "GAPS {hz} contained={} retained={} fixed_pose={} unavailable={}",
            summary.contained, summary.retained, summary.fixed_pose, summary.unavailable
        );
    }
}

#[test]
fn masheen_returns_even_without_leaving_the_previous_radius() {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    let mut sim = launch(
        &def,
        160.,
        -120.,
        0.,
        980.,
        impact_step(120, CarImpact::Original),
    );
    let returns = record(&mut sim, 120);
    let hit = returns
        .iter()
        .find(|r| r.slot == 1 && r.pair == 12 && r.gap.tick == 11)
        .unwrap();
    assert_eq!(hit.gap.exit, Edge::Collision);
    assert_eq!(hit.gap.entry, Edge::Motion);
    assert!(hit.gap.exit_sq <= hit.gap.distance_sq);
    assert!(hit.gap.max_sq < hit.gap.old_sq);
    assert_eq!(hit.damage, 2283);
    assert_eq!(returns.iter().map(|r| r.damage).sum::<i32>(), 8677);
}
