//! Separate an original contact's approach direction from absolute-momentum eligibility.
use super::*;
use crate::legacy_physics::collision_trace;

#[test]
fn separating_centers_do_not_hide_an_individual_closing_corner() {
    let mut sim = fixture(
        13,
        Step {
            car_impact: CarImpact::ApproachGuard,
            ..Step::SOURCE
        },
        true,
    );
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
        let mut fixed = fixture(
            slot,
            Step {
                car_impact: CarImpact::ApproachGuard,
                ..Step::SOURCE
            },
            true,
        );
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
        for guard in [false, true] {
            let mut sim = fixture(
                12,
                Step {
                    car_impact: if guard {
                        CarImpact::ApproachGuard
                    } else {
                        CarImpact::Original
                    },
                    ..Step::at(hz)
                        .with_experimental_scaling(true)
                        .with_java_bug_fixes(true)
                },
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
        for guard in [false, true] {
            let mut timing = Step::at(hz)
                .with_experimental_scaling(true)
                .with_java_bug_fixes(true);
            timing.car_impact = if guard {
                CarImpact::ApproachGuard
            } else {
                CarImpact::Original
            };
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
            if guard {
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
                if guard {
                    moved_gap > initial_gap
                } else {
                    moved_gap < initial_gap
                },
                "{hz} Hz guard={guard}: actual car travel must expose the original reversal, {initial_gap} -> {moved_gap}"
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

#[test]
fn renewed_approach_can_hit_on_the_very_next_step() {
    let mut timing = Step::at(120);
    timing.car_impact = CarImpact::ApproachGuard;
    let mut sim = fixture(13, timing, true);
    for sign in [-1.0, 1.0] {
        for (entity, speed) in sim.entities.iter().zip([120.0, -45.0]) {
            let mut car = sim.world.get_mut::<VehiclePhysics>(*entity).unwrap();
            car.speed = speed * sign;
            car.scz.fill(speed * sign);
        }
        sim.world.run_system_once(collide).unwrap();
        let damage = sim.snapshot().cars[1].physics.hitmag;
        assert_eq!(damage, if sign < 0.0 { 0 } else { 6544 });
    }
}

/// Vary entry distance to sample different phases of the collision envelope.
/// The source row uses Rust's fixture-checked source step, not a new Java run.
#[test]
#[ignore = "compare free approaches and the saved deep overlap with and without the guard"]
fn report_approach_guard() {
    for slot in [0, 12, 13, 14, 15] {
        for (case, offset, speed) in [
            ("head_on", 0.0, -45.0),
            ("offset", 140.0, -45.0),
            ("rear", 0.0, 45.0),
            ("overlap", 0.0, -45.0),
        ] {
            let gaps: &[u16] = if case == "overlap" {
                &[100]
            } else {
                &[900, 940, 980, 1020]
            };
            for &gap in gaps {
                for hz in [0, 21, 60, 120, 240] {
                    for guard in [false, true] {
                        let mut timing = if hz == 0 {
                            Step::SOURCE
                        } else {
                            Step::at(hz)
                                .with_experimental_scaling(true)
                                .with_java_bug_fixes(true)
                                .with_contact_history(true)
                                .with_scheduled_roughness(true)
                        };
                        timing.car_impact = if guard {
                            CarImpact::ApproachGuard
                        } else {
                            CarImpact::Original
                        };
                        let mut sim = fixture(slot, timing, true);
                        let target = sim.entities[1];
                        {
                            let mut body = sim.world.get_mut::<VehicleBody>(target).unwrap();
                            body.z = f32::from(gap);
                            body.x = offset;
                        }
                        {
                            let mut p = sim.world.get_mut::<VehiclePhysics>(target).unwrap();
                            p.speed = speed;
                            p.scz.fill(speed);
                        }
                        let mut damage = 0;
                        let mut opening = 0;
                        let mut first = None;
                        for tick in 0..if hz == 0 { 21 } else { hz } {
                            let samples = collision_trace::capture(|| {
                                sim.world.run_system_once(collide).unwrap();
                            });
                            if !samples.is_empty() && first.is_none() {
                                assert_eq!(tick == 0, case == "overlap");
                                first = Some(tick);
                            }
                            for s in samples {
                                let added = s.damage.iter().sum::<i32>();
                                damage += added;
                                if s.pair_separation > 0.0 {
                                    opening += added;
                                }
                            }
                            sim.world.run_system_once(drive).unwrap();
                        }
                        println!(
                            "APPROACH {slot} {case} {gap} {hz} {guard} {} {damage} {opening}",
                            first.is_some()
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn head_on_ties_and_power_mismatches_keep_a_chassis_width_of_clearance() {
    for hz in [21, 60, 120, 240] {
        for (speed, power) in [(120., 98.), (130., 85.)] {
            for fixes in [false, true] {
                let definition = RaceDefinition::new(
                    Track {
                        trackers: vec![],
                        ..Track::default()
                    },
                    vec![CarDefinition::tornado(); 2],
                    0,
                )
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_java_bug_fixes(fixes);
                let mut sim = Simulation::from_definition(&definition);
                let mut state = sim.snapshot();
                for (i, c) in state.cars.iter_mut().enumerate() {
                    c.body.x = 0.;
                    c.body.z = [-500., 500.][i];
                    c.body.y = 250. - c.body.geometry.grat as f32;
                    c.body.xz = [0., 180.][i];
                    c.physics.mxz = c.body.xz;
                    c.physics.txz = c.body.xz;
                    c.physics.speed = [120., speed][i];
                    c.physics.scz = [[120.; 4], [-speed; 4]][i];
                    c.physics.power = [98., power][i];
                }
                sim.restore(&state);
                let mut distance = f32::MAX;
                let mut first_gap = f32::MAX;
                for _ in 0..hz {
                    sim.step([Input::NEUTRAL; 2]);
                    let s = sim.snapshot();
                    let a = &s.cars[0].body;
                    let b = &s.cars[1].body;
                    distance = distance.min((b.z - a.z).hypot(b.x - a.x).hypot(b.y - a.y));
                    if sim.frame() <= hz / 3 {
                        first_gap = first_gap.min(b.z - a.z);
                    }
                }
                // After the initial impact they can turn and pass alongside
                // each other. Check 3D clearance throughout the full second.
                assert_eq!(
                    first_gap > 0.,
                    fixes,
                    "{hz} Hz, speed {speed}, fixes {fixes}, early gap {first_gap}"
                );
                assert_eq!(
                    distance >= 129.,
                    fixes,
                    "{hz} Hz, speed {speed}, fixes {fixes}, closest {distance}"
                );
            }
        }
    }
}
