//! Measure horizontal amplification in repeated calls to the real solver.
use super::*;

fn peak(sim: &Simulation) -> f32 {
    sim.entities
        .iter()
        .map(|&e| {
            let p = sim.world.get::<VehiclePhysics>(e).unwrap();
            p.scx
                .into_iter()
                .chain(p.scz)
                .map(f32::abs)
                .fold(0., f32::max)
        })
        .fold(0., f32::max)
}

fn query(sim: &mut Simulation) -> Vec<collision_trace::Sample> {
    collision_trace::capture(|| sim.world.run_system_once(collide).unwrap())
}

// Branch before each active pass. No drive, no elapsed time. Keep all
// original eligibility tests including the velocity-dependent radius.
fn frozen(sim: &mut Simulation, state: &Snapshot, mode: CarImpact) -> (u32, u32, i32, f32) {
    sim.restore(state);
    sim.world.resource_mut::<FixedStep>().0.car_impact = mode;
    let mut passes = 0;
    let mut axes = 0;
    let mut damage = 0;
    let mut highest = peak(sim);
    for _ in 0..32 {
        let hits = query(sim);
        let n = hits.iter().map(|h| h.transfers.count_ones()).sum::<u32>();
        if n == 0 {
            break;
        }
        passes += 1;
        axes += n;
        damage += hits.iter().flat_map(|h| h.damage).sum::<i32>();
        highest = highest.max(peak(sim));
    }
    (passes, axes, damage, highest)
}

#[test]
#[ignore = "compare one isolated wheel pair with the whole contact network at fixed poses"]
fn report_feedback_loop() {
    let mut index = 0;
    encounters(impact_step(120, CarImpact::Original), |mut sim| {
        let id = index;
        index += 1;
        if ![1122, 1129].contains(&id) {
            return;
        }
        let initial = sim.snapshot();
        for hz in [0, 60, 120, 240] {
            let timing = impact_step(hz, CarImpact::Original);
            sim.restore(&initial);
            sim.world.resource_mut::<FixedStep>().0 = timing;
            for tick in 0..if hz == 0 { 21 } else { hz } {
                let before = sim.snapshot();
                let incoming = peak(&sim);
                let hits = query(&mut sim);
                let outgoing = peak(&sim);
                let damage = hits.iter().flat_map(|h| h.damage).sum::<i32>();
                if hits.iter().any(|h| h.transfers != 0) {
                    let after = sim.snapshot();
                    let all = frozen(&mut sim, &before, CarImpact::Original);
                    let mut longest = 0;
                    let mut single_peak = 0_f32;
                    for h in hits.iter().filter(|h| h.transfers != 0) {
                        let pair =
                            u8::try_from(h.ids[0] * 16 + h.wheels[0] * 4 + h.wheels[1]).unwrap();
                        let one = frozen(
                            &mut sim,
                            &before,
                            CarImpact::PairWindow {
                                first: pair,
                                last: pair,
                            },
                        );
                        longest = longest.max(one.0);
                        single_peak = single_peak.max(one.3);
                        if id == 1129 && hz == 120 {
                            println!(
                                "PAIR {tick} {pair} {:?} {:?} {:?}",
                                h.before, h.after, h.damage
                            );
                        }
                    }
                    sim.restore(&after);
                    sim.world.resource_mut::<FixedStep>().0 = timing;
                    println!(
                        "LOOP {id} {hz} {tick} {incoming} {outgoing} {damage} {longest} {single_peak} {} {} {} {}",
                        all.0, all.1, all.2, all.3
                    );
                }
                sim.world.run_system_once(drive).unwrap();
            }
        }
    });
}
