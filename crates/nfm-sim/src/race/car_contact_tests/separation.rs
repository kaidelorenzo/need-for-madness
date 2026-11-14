//! Separate an original contact's approach direction from absolute-momentum eligibility.
use super::*;
use crate::legacy_physics::collision_trace;

#[test]
fn separating_centers_do_not_hide_an_individual_closing_corner() {
    let mut sim = fixture(13, Step::SOURCE.with_java_bug_fixes(true), true);
    {
        let mut p = sim
            .world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap();
        p.speed = -120.0;
        p.scz = [-120.0, -120.0, -120.0, 120.0];
    }
    {
        let mut p = sim
            .world
            .get_mut::<VehiclePhysics>(sim.entities[1])
            .unwrap();
        p.speed = 45.0;
        p.scz.fill(45.0);
    }
    let samples = collision_trace::capture(|| {
        sim.world.run_system_once(collide).unwrap();
    });
    assert!(
        samples
            .iter()
            .any(|s| s.ids == [0, 1] && s.wheels[0] == 3 && s.transfers != 0),
        "a closing corner must still transfer momentum when the mean motion separates"
    );
    assert!(
        samples
            .iter()
            .filter(|s| s.transfers != 0)
            .all(|s| s.pair_separation <= 0.0),
        "only the incoming closing pairs can apply a new impact"
    );
}

#[test]
fn approach_guard_keeps_the_complete_first_impact_and_separating_contact_lift() {
    for slot in [0, 12, 13, 14, 15] {
        let mut source = fixture(slot, Step::SOURCE, true);
        let mut fixed = fixture(slot, Step::SOURCE.with_java_bug_fixes(true), true);
        source.world.run_system_once(collide).unwrap();
        fixed.world.run_system_once(collide).unwrap();
        assert_eq!(
            source.snapshot(),
            fixed.snapshot(),
            "first closing impact, slot={slot}"
        );
    }
    for hz in [21, 120, 240] {
        let mut results = Vec::new();
        for fixes in [false, true] {
            let mut sim = fixture(
                12,
                Step::at(hz)
                    .with_experimental_scaling(true)
                    .with_java_bug_fixes(fixes),
                true,
            );
            for entity in sim.entities.iter().copied() {
                let mut p = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                p.speed = -p.speed;
                p.scz = p.scz.map(|v| -v);
            }
            sim.world.run_system_once(collide).unwrap();
            let state = sim.snapshot();
            assert!(
                state
                    .cars
                    .iter()
                    .all(|c| c.progress.last_collision.is_some()),
                "retain physical contact attribution"
            );
            results.push(state.cars[1].physics.scy);
        }
        assert_eq!(results[0], results[1], "sustained separating lift, {hz} Hz");
        assert!(results[1].iter().any(|&v| v < 0.0));
    }
}

#[test]
fn separating_contact_replays_through_full_motion_and_rollback() {
    for hz in [21, 120, 240] {
        let definition = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![attacker(13), CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut saved = fixture(13, Step::SOURCE, true).snapshot();
        for c in &mut saved.cars {
            c.physics.speed = -c.physics.speed;
            c.physics.scz = c.physics.scz.map(|v| -v);
        }
        sim.restore(&saved);
        let mut actual = Simulation::from_definition(&definition);
        actual.restore(&saved);
        let mut replay = crate::rollback::SyncTest::new(actual).unwrap();
        for _ in 0..hz {
            sim.step([Input::NEUTRAL; 2]);
            replay.step([Input::NEUTRAL; 2]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
        }
    }
}

#[test]
fn separating_contact_cannot_pull_the_centers_back_together_or_add_impact_damage() {
    for hz in [21, 120, 240] {
        for fixes in [false, true] {
            let timing = Step::at(hz)
                .with_experimental_scaling(true)
                .with_java_bug_fixes(fixes);
            let mut sim = fixture(13, timing, true);
            for entity in sim.entities.iter().copied() {
                let mut p = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                p.speed = -p.speed;
                p.scz = p.scz.map(|v| -v);
            }
            let before = sim.snapshot();
            assert!(before.cars[1].physics.scz[0] - before.cars[0].physics.scz[0] > 0.0);
            sim.world.run_system_once(collide).unwrap();
            let after = sim.snapshot();
            if fixes {
                for (a, b) in before.cars.iter().zip(&after.cars) {
                    assert_eq!(
                        a.physics.scz, b.physics.scz,
                        "a separating car needs no new horizontal impact"
                    );
                    assert_eq!(a.physics.hitmag, b.physics.hitmag);
                }
            } else {
                // The independently generated Java fixture confirms this
                // exact first-call reversal, not merely a high-rate mismatch.
                let speed = |id: usize| after.cars[id].physics.scz.iter().sum::<f32>() / 4.0;
                assert!(
                    speed(1) - speed(0) < 0.0,
                    "source response pulls the cars together"
                );
                assert_eq!(
                    [after.cars[0].physics.hitmag, after.cars[1].physics.hitmag],
                    [5073, 6157]
                );
            }
            sim.world.run_system_once(drive).unwrap();
            let moved = sim.snapshot();
            let initial_gap = before.cars[1].body.z - before.cars[0].body.z;
            let moved_gap = moved.cars[1].body.z - moved.cars[0].body.z;
            assert!(
                if fixes {
                    moved_gap > initial_gap
                } else {
                    moved_gap < initial_gap
                },
                "{hz} Hz fixes={fixes}: actual car travel must expose the original reversal, {initial_gap} -> {moved_gap}"
            );
        }
    }
}

#[test]
#[ignore = "inspect approach and separation without ground grip or driving control"]
fn report_contact_direction() {
    for slot in [0, 12, 13, 14, 15] {
        for speeds in [
            [120.0, -45.0],
            [-120.0, 45.0],
            [45.0, 120.0],
            [120.0, 120.0],
        ] {
            let mut sim = fixture(slot, Step::SOURCE, true);
            for (entity, speed) in sim.entities.iter().copied().zip(speeds) {
                let mut p = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                p.speed = speed;
                p.scz.fill(speed);
            }
            for call in 0..3 {
                let samples = collision_trace::capture(|| {
                    sim.world.run_system_once(collide).unwrap();
                });
                let state = sim.snapshot();
                let speeds_after = state
                    .cars
                    .iter()
                    .map(|c| c.physics.scz.iter().sum::<f32>() / 4.0)
                    .collect::<Vec<_>>();
                let transfers: u32 = samples.iter().map(|s| s.transfers.count_ones()).sum();
                let separating: u32 = samples
                    .iter()
                    .filter(|s| s.center_separation > 0.0)
                    .map(|s| s.transfers.count_ones())
                    .sum();
                let damage = state
                    .cars
                    .iter()
                    .map(|c| c.physics.hitmag)
                    .collect::<Vec<_>>();
                println!(
                    "CONTACT_DIRECTION slot={slot} initial={speeds:?} call={call} after={speeds_after:?} transfers={transfers} separating_transfers={separating} damage={damage:?}"
                );
            }
        }
    }
}
