//! Paired handling observations with the limiter active throughout the approach.
use super::*;
use crate::legacy_physics::contact_trace::Horizontal;
use crate::race::jump_tests::{flight, launch, stage_26};
use crate::race::timestep_tests::{input, simulation, wall_impacts};

#[test]
#[ignore = "compare flat driving, handbrake and wall responses"]
fn report_clamp_driving() {
    for hz in [21, 30, 60, 90, 120, 144, 180, 240] {
        for skid in [false, true] {
            let mut a = simulation(hz, 1);
            let mut b = simulation(hz, 1);
            let mut changed = 0;
            for tick in 0..hz * 10 {
                let flags = if skid && tick >= 2 * hz {
                    Input::LEFT | Input::HANDBRAKE
                } else if (5 * hz..7 * hz).contains(&tick) {
                    Input::RIGHT
                } else {
                    0
                };
                let controls = [input(Input::UP | flags)];
                a.step(controls);
                Horizontal::Project.during(|| b.step(controls));
                changed += usize::from(a.snapshot() != b.snapshot());
            }
            println!("ROAD {hz} {skid} {changed}");
        }
    }
    let def = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(21)
        .unwrap();
    let takeoff = launch(&def);
    for hz in [21, 30, 60, 90, 120, 144, 180, 240] {
        let race = def.clone().with_tick_hz(hz).unwrap();
        let a = flight(&race, &takeoff);
        let b = Horizontal::Project.during(|| flight(&race, &takeoff));
        println!("JUMP {hz} {a:?} {b:?}");
    }
    for (a, b) in wall_impacts()
        .into_iter()
        .zip(Horizontal::Project.during(wall_impacts))
    {
        println!("WALL {a:?} {b:?}");
    }
}

#[test]
#[ignore = "follow natural case 1122 through the full damage window"]
fn report_clamp_spike() {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    for hz in [120, 144, 179, 180, 181, 240] {
        Horizontal::Project.during(|| {
            let mut sim = super::impact_analysis::launch(
                &def,
                160.,
                -120.,
                0.,
                980.,
                impact_step(hz, CarImpact::Original),
            );
            let initial = sim.snapshot();
            let mut start = None;
            let mut total = 0;
            for tick in 0..hz {
                if matches!(hz, 180 | 181) && start.is_some_and(|entry| tick == entry + 35) {
                    let state = sim.snapshot();
                    let specs = &crate::car::BUILTIN_SPECS;
                    let cutoff =
                        state.cars[1].physics.scz[3].abs() * specs[13].moment / specs[15].moment;
                    for v in [-cutoff - 0.001, -cutoff + 0.001] {
                        sim.restore(&state);
                        sim.world
                            .get_mut::<VehiclePhysics>(sim.entities[0])
                            .unwrap()
                            .scz[1] = v;
                        let damage = total + remaining_damage(&mut sim, hz - tick, None);
                        println!("THRESHOLD {hz} {v} {damage}");
                        for percent in [5, 15, 30, 100] {
                            sim.restore(&state);
                            sim.world
                                .get_mut::<VehiclePhysics>(sim.entities[0])
                                .unwrap()
                                .scz[1] = v;
                            sim.world.resource_mut::<FixedStep>().0.car_impact = CarImpact::Ramp {
                                percent,
                                follow_only: false,
                            };
                            let result = total + remaining_damage(&mut sim, hz - tick, None);
                            println!("SOFT {hz} {v} {percent} {result}");
                        }
                        sim.world.resource_mut::<FixedStep>().0.car_impact = CarImpact::Original;
                    }
                    sim.restore(&state);
                }
                let gap = positions(&sim).1;
                let pairs =
                    collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                if !pairs.is_empty() {
                    let t = tick - *start.get_or_insert(tick);
                    let damage = pairs.iter().flat_map(|s| s.damage).sum::<i32>();
                    total += damage;
                    let axes = pairs.iter().map(|s| s.transfers.count_ones()).sum::<u32>();
                    if axes > 0 || damage > 0 {
                        println!(
                            "HIT {hz} {t} {gap:.1} {} {axes} {damage} {total}",
                            pairs.len()
                        );
                        for s in pairs.iter().filter(|s| s.transfers != 0 || t == 35) {
                            println!(
                                "PAIR {hz} {t} {:?} {:?} {:.2?} {:.2?} {:?} {:.2} {:.2}",
                                s.ids,
                                s.wheels,
                                s.before,
                                s.after,
                                s.damage,
                                s.probe_distance,
                                s.envelope
                            );
                        }
                    }
                }
                sim.world.run_system_once(drive).unwrap();
            }
            println!("SPIKE {hz} {start:?} {total}");
            if hz == 180 {
                for skip in [15, 16, 17, 35, 36, 37, 38, 39, 47] {
                    sim.restore(&initial);
                    let damage = remaining_damage(&mut sim, hz, Some(start.unwrap() + skip));
                    println!("OMIT {skip} {damage}");
                }
            }
        });
    }
}

fn remaining_damage(sim: &mut Simulation, ticks: u32, skip: Option<u32>) -> i32 {
    let mut damage = 0;
    let policy = sim.world.resource::<FixedStep>().0.car_impact;
    for tick in 0..ticks {
        let prior = totals(sim);
        sim.world.resource_mut::<FixedStep>().0.car_impact = if Some(tick) == skip {
            CarImpact::Sustained
        } else {
            policy
        };
        sim.world.run_system_once(collide).unwrap();
        let after = totals(sim);
        damage += after[0] - prior[0] + after[1] - prior[1];
        sim.world.run_system_once(drive).unwrap();
    }
    damage
}

// Both cars start upright at zero yaw. Track the largest excursion from that
// pose, wrapping angles so crossing zero cannot count as a full revolution.
fn motion(sim: Simulation, hz: u32) -> Option<[f32; 7]> {
    let mut peak = [0_f32; 4];
    let mut distance = 0.;
    let row = observe_motion(sim, hz, |s, initial| {
        let bodies = [0, 1].map(|i| s.world.get::<VehicleBody>(s.entities[i]).unwrap());
        distance = (bodies[0].x - bodies[1].x).hypot(bodies[0].z - bodies[1].z);
        for (i, b) in bodies.into_iter().enumerate() {
            for (p, v) in peak.iter_mut().zip([b.xz, b.xy, b.zy]) {
                *p = p.max(((v + 180.).rem_euclid(360.) - 180.).abs());
            }
            peak[3] = peak[3].max(initial[i] - b.y);
        }
    });
    let [yaw, roll, pitch, rise] = peak;
    Some([
        row.damage as f32,
        row.timed_speed.or(row.rebound)?,
        yaw,
        roll,
        pitch,
        rise,
        distance,
    ])
}

#[test]
#[ignore = "peak rotation, rise, separation and damage among starts making contact"]
fn report_clamp_motion() {
    for hz in [0, 21, 30, 60, 90, 120, 144, 180, 240] {
        for mode in [Horizontal::Original, Horizontal::Project] {
            if hz == 0 && mode == Horizontal::Project {
                continue;
            }
            report_motion(hz, mode, CarImpact::Original, &format!("{mode:?}"));
        }
    }
}

#[test]
#[ignore = "compare rotation and separation after softening transfers"]
fn report_momentum_motion() {
    for hz in [120, 240] {
        for (percent, follow_only) in [(15, false), (5, true), (15, true), (30, true), (100, true)]
        {
            report_motion(
                hz,
                Horizontal::Project,
                CarImpact::Ramp {
                    percent,
                    follow_only,
                },
                &format!("{percent}-{follow_only}"),
            );
        }
    }
}
fn report_motion(hz: u32, mode: Horizontal, policy: CarImpact, label_mode: &str) {
    let mut rows = Vec::new();
    mode.during(|| {
        encounters(impact_step(hz, policy), |sim| {
            rows.extend(motion(sim, hz));
        });
    });
    let n = rows.len();
    for (i, label) in [
        "damage",
        "gap_speed",
        "yaw",
        "roll",
        "pitch",
        "rise",
        "distance",
    ]
    .iter()
    .enumerate()
    {
        rows.sort_unstable_by(|a, b| a[i].total_cmp(&b[i]));
        let median = rows[(n - 1) / 2][i].midpoint(rows[n / 2][i]);
        let p90 = rows[(90 * n).div_ceil(100) - 1][i];
        let p99 = rows[(99 * n).div_ceil(100) - 1][i];
        println!("MOTION {hz} {label_mode} {n} {label} {median:.2} {p90:.2} {p99:.2}");
    }
}

#[test]
#[ignore = "look for relocated damage spikes at neighboring rates"]
fn report_momentum_neighbors() {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    for follow_only in [false, true] {
        for percent in [0, 5, 15, 30, 100] {
            let policy = if percent == 0 {
                CarImpact::Original
            } else {
                CarImpact::Ramp {
                    percent,
                    follow_only,
                }
            };
            let mut rows = Vec::new();
            Horizontal::Project.during(|| {
                for hz in 150..=210 {
                    let sim = super::impact_analysis::launch(
                        &def,
                        160.,
                        -120.,
                        0.,
                        980.,
                        impact_step(hz, policy),
                    );
                    rows.push(observe(sim, hz).damage);
                }
            });
            let nearby = rows[29..=31].to_vec();
            rows.sort_unstable();
            println!(
                "NEAR {percent} {follow_only} {nearby:?} {} {} {}",
                rows[30], rows[54], rows[60]
            );
        }
    }
}

#[test]
#[ignore = "orientation and separation with geometry-based entry response"]
fn report_shared_motion() {
    use collision_trace::Reach;
    for hz in [120, 240] {
        for reach in [
            Reach::HalfTrack,
            Reach::Carry,
            Reach::Fade,
            Reach::Divide,
            Reach::Encounter,
        ] {
            report_motion(
                hz,
                Horizontal::Project,
                CarImpact::Share(reach),
                &format!("{reach:?}"),
            );
        }
    }
}

#[test]
#[ignore = "separation and rotation under repeated impulse rules"]
fn report_follow_up_motion() {
    use crate::legacy_physics::follow_up::Rule;
    for rule in [
        Rule::Duration,
        Rule::Closing,
        Rule::NewPair,
        Rule::AxisDuration,
        Rule::AxisClosing,
    ] {
        report_motion(
            120,
            Horizontal::Project,
            CarImpact::Follow(rule),
            &format!("{rule:?}"),
        );
    }
}
