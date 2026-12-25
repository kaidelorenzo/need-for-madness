//! For consecutive damaging hits, replay just the interval between those
//! wheel pairs. Keep all earlier exchanges in the first pass.
use super::*;

fn pass(sim: &mut Simulation, rule: CarImpact) -> Vec<collision_trace::Sample> {
    sim.world.resource_mut::<FixedStep>().0.car_impact = rule;
    collision_trace::capture(|| sim.world.run_system_once(collide).unwrap())
}

fn replay(
    sim: &mut Simulation,
    before: &Snapshot,
    bit: usize,
    other: bool,
    drive_step: bool,
) -> (bool, i32) {
    sim.restore(before);
    let pair = u8::try_from(bit / 2).unwrap();
    let first = if other {
        CarImpact::Original
    } else {
        CarImpact::PairWindow {
            first: 0,
            last: pair,
        }
    };
    let last = if other {
        CarImpact::Original
    } else {
        CarImpact::PairWindow {
            first: pair,
            last: pair,
        }
    };
    let hits = pass(sim, first);
    assert_ne!(damaging_axes(&hits).0 & (1 << bit), 0);
    if drive_step {
        advance(sim, 1);
    }
    let hits = pass(sim, last);
    let transfer = hits.iter().any(|h| {
        16 * h.ids[0] + 4 * h.wheels[0] + h.wheels[1] == bit / 2
            && h.transfers & (1 << (bit % 2)) != 0
    });
    (transfer, damaging_axes(&hits).1[bit])
}

#[test]
#[ignore = "isolate other wheels and drive between consecutive damaging axes"]
fn report_pair_renewal() {
    for hz in [0, 60, 120, 240] {
        let mut index = 0;
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let id = index;
            index += 1;
            let mut previous = 0_u64;
            let mut before = None;
            for tick in 0..if hz == 0 { 21 } else { hz } {
                let start = sim.snapshot();
                let hits = pass(&mut sim, CarImpact::Original);
                let (mask, damage) = damaging_axes(&hits);
                let mut repeats = mask & previous;
                if repeats != 0 {
                    let after = sim.snapshot();
                    while repeats != 0 {
                        let bit = repeats.trailing_zeros() as usize;
                        repeats &= repeats - 1;
                        let mut chain = 0;
                        let mut transfers = 0;
                        let mut damaging = 0;
                        for branch in 0..4 {
                            let (t, d) = replay(
                                &mut sim,
                                before.as_ref().unwrap(),
                                bit,
                                branch & 1 != 0,
                                branch & 2 != 0,
                            );
                            transfers |= i32::from(t) << branch;
                            damaging |= i32::from(d > 0) << branch;
                            if branch == 3 {
                                assert_eq!(d, damage[bit]);
                            }
                            if branch == 0 && d > 0 {
                                chain = 1;
                                let rule = sim.world.resource::<FixedStep>().0.car_impact;
                                for _ in 1..8 {
                                    if damaging_axes(&pass(&mut sim, rule)).1[bit] == 0 {
                                        break;
                                    }
                                    chain += 1;
                                }
                            }
                        }
                        assert_ne!(damaging & 8, 0);
                        if id == 1129 && hz == 120 {
                            let h = hits
                                .iter()
                                .find(|h| 16 * h.ids[0] + 4 * h.wheels[0] + h.wheels[1] == bit / 2)
                                .unwrap();
                            let axis = 2 * (bit % 2);
                            println!(
                                "TRACE {tick} {bit} {chain} {:?} {:?} {}",
                                h.before.map(|v| v[axis]),
                                h.after.map(|v| v[axis]),
                                damage[bit]
                            );
                        }
                        println!("CHAIN {hz} {id} {tick} {bit} {chain} {}", damage[bit]);
                        println!(
                            "RENEW {hz} {id} {tick} {bit} {} {transfers} {damaging}",
                            damage[bit]
                        );
                    }
                    sim.restore(&after);
                }
                previous = mask;
                before = Some(start);
                advance(&mut sim, 1);
            }
        });
    }
}
