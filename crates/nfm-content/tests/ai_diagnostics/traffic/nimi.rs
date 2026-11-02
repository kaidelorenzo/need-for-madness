//! Contact chronology and resource observations; no AI or handling overrides.
use super::*;

fn velocity(car: &CarSnapshot) -> [f64; 3] {
    [car.physics.scx, car.physics.scy, car.physics.scz]
        .map(|axis| axis.into_iter().map(f64::from).sum::<f64>() / 4.0)
}

#[test]
#[ignore = "Nimi contact chronology and power awards in the paired real-race scenarios"]
fn report_nimi_contact_recovery() {
    for hz in [21, 120] {
        let definition = stage_one(hz);
        for solo in [false, true] {
            let mut initial = Simulation::from_definition(&definition).snapshot();
            if solo {
                isolate(&mut initial, 4);
            }
            let mut sim = restored(&definition, initial);
            let mut contacts = 0;
            let mut low80 = 0;
            let mut low90 = 0;
            let mut awarded = 0.0;
            let mut first_gate = None;
            let mut peak_first_leg_offset = 0.0_f64;
            for tick in 1..=hz * 35 {
                let before = sim.snapshot();
                advance(&mut sim);
                let after = sim.snapshot();
                let (a, b) = (&before.cars[4], &after.cars[4]);
                let va = velocity(a);
                let vb = velocity(b);
                if b.progress
                    .last_collision
                    .is_some_and(|hit| hit.frame == before.frame)
                {
                    contacts += 1;
                    println!(
                        "NIMI_CONTACT,{hz},{solo},{tick},{:.3},{},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{},{}",
                        f64::from(tick) / f64::from(hz),
                        b.progress.last_collision.unwrap().player.0,
                        b.body.x,
                        b.body.z,
                        va[0],
                        va[2],
                        vb[0],
                        vb[2],
                        vb[1],
                        (b.body.xz - a.body.xz + 180.0).rem_euclid(360.0) - 180.0,
                        b.touching_wall(),
                        b.physics.hitmag - a.physics.hitmag
                    );
                }
                if a.progress.next_checkpoint == 0 && a.progress.completed_laps == 0 {
                    peak_first_leg_offset = peak_first_leg_offset.max(
                        (f64::from(b.body.x) - f64::from(definition.track().checkpoints[0].x))
                            .abs(),
                    );
                }
                if b.progress.next_checkpoint != 0 {
                    first_gate.get_or_insert(tick);
                }
                low80 += u32::from(b.physics.power < 98.0 * 0.8);
                low90 += u32::from(b.physics.power < 98.0 * 0.9);
                let gain = b.physics.power - a.physics.power;
                if gain > 0.0 {
                    awarded += gain;
                    println!(
                        "NIMI_AWARD,{hz},{solo},{tick},{:.3},{gain:.2},{:.1},{:.1},{:.1}",
                        f64::from(tick) / f64::from(hz),
                        b.physics.power,
                        b.physics.travxy,
                        b.physics.travzy
                    );
                }
                if tick % hz == 0 {
                    println!(
                        "NIMI_PHASE,{hz},{solo},{tick},{},{:.0},{:.0},{:.0},{:.0},{:.0},{:.0},{},{:?},{:?}",
                        b.progress.next_checkpoint,
                        b.body.x,
                        b.body.y,
                        b.body.z,
                        b.body.xz,
                        b.physics.speed,
                        b.physics.power,
                        b.physics.hitmag,
                        b.ai.as_ref().unwrap().controller(),
                        b.ai.as_ref().unwrap().goal()
                    );
                }
            }
            println!(
                "NIMI_RESOURCES,{hz},{solo},contact_ticks={contacts},below80_seconds={:.3},below90_seconds={:.3},observed_power_gain={awarded:.2},first_gate={:?},first_leg_peak_offset={peak_first_leg_offset:.1}",
                f64::from(low80) / f64::from(hz),
                f64::from(low90) / f64::from(hz),
                first_gate.map(|tick| f64::from(tick) / f64::from(hz))
            );
        }
    }
}

#[test]
#[ignore = "inspect solo Nimi's first jump admission and angular execution"]
fn report_nimi_first_flight() {
    for hz in [21, 120] {
        let definition = stage_one(hz);
        let mut initial = Simulation::from_definition(&definition).snapshot();
        isolate(&mut initial, 4);
        let mut sim = restored(&definition, initial);
        for tick in 1..=hz * 9 {
            advance(&mut sim);
            if tick >= hz * 2 && tick % (hz / 4).max(1) == 0 {
                let state = sim.snapshot();
                let car = &state.cars[4];
                println!(
                    "NIMI_FLIGHT,{hz},{tick},{:.3},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:?}",
                    f64::from(tick) / f64::from(hz),
                    car.body.x,
                    car.body.y,
                    car.body.z,
                    car.physics.pxy,
                    car.physics.pzy,
                    car.physics.travxy,
                    car.physics.travzy,
                    car.physics.power,
                    car.ai
                );
            }
        }
    }
}

#[test]
fn solo_nimi_earns_power_on_the_first_ramp() {
    for hz in [21, 120] {
        let definition = stage_one(hz);
        let mut initial = Simulation::from_definition(&definition).snapshot();
        isolate(&mut initial, 4);
        let mut sim = restored(&definition, initial.clone());
        let mut replay =
            nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&definition)).unwrap();
        load(&mut replay.state, initial);
        let mut awarded = false;
        let mut took_off = false;
        for _ in 0..hz * 9 {
            let before = sim.snapshot();
            advance(&mut sim);
            let after = sim.snapshot();
            replay.step([Input::NEUTRAL]).unwrap();
            assert!(
                after == replay.snapshot(),
                "{hz} Hz: first-ramp rollback differs"
            );
            let car = &after.cars[4];
            assert!(
                car.physics.hitmag <= before.cars[4].physics.hitmag,
                "{hz} Hz: power attempt caused damage"
            );
            took_off |= !car.physics.wtouch && !car.physics.mtouch;
            if car.physics.power > before.cars[4].physics.power {
                awarded = true;
                break;
            }
        }
        assert!(
            took_off && awarded,
            "{hz} Hz: Nimi took_off={took_off}, power_award={awarded}"
        );
    }
}
