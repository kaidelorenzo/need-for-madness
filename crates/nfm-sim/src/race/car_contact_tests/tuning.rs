//! Isolated playtest parameters. Push values are percentages of each car's
//! coefficients before the original impulse caps.
use super::*;

type Setting = (&'static str, [u8; 4]);

const CLAMP: Setting = ("clamp", [100; 4]);
const HALF: Setting = ("half", [100, 100, 100, 50]);
const LOWER: Setting = ("threshold80", [100, 100, 80, 50]);
const SOFT: Setting = ("soft", [100, 100, 90, 50]);
const QUARTER: Setting = ("quarter80", [100, 100, 80, 25]);
const LIVE: Setting = ("live", [100; 4]);
const FEEDBACK: Setting = ("force", [100; 4]);
const STOCK90: Setting = ("stock90", SOFT.1);
const STOCK100: Setting = ("stock100", HALF.1);

fn response(setting: Setting) -> (Horizontal, CarImpact) {
    match setting {
        LIVE => (Horizontal::Original, CarImpact::Original),
        FEEDBACK => (
            Horizontal::Original,
            CarImpact::ReadEntry {
                gate: false,
                impulse: true,
            },
        ),
        CLAMP => (Horizontal::Project, CarImpact::Original),
        STOCK90 | STOCK100 => (Horizontal::Original, policy(setting.1)),
        _ => (Horizontal::Project, policy(setting.1)),
    }
}

const SWEEP: [Setting; 10] = [
    CLAMP,
    HALF,
    ("push90", [90, 100, 100, 50]),
    ("push110", [110, 100, 100, 50]),
    ("reverse90", [100, 90, 100, 50]),
    ("reverse110", [100, 110, 100, 50]),
    LOWER,
    ("threshold120", [100, 100, 120, 50]),
    ("repeat25", [100, 100, 100, 25]),
    ("repeat75", [100, 100, 100, 75]),
];

fn policy([push, reverse, threshold, repeat]: [u8; 4]) -> CarImpact {
    CarImpact::Deform(Rule::Tune {
        push,
        reverse,
        threshold,
        repeat,
    })
}

fn measure((name, settings): Setting) {
    let def = push_definition();
    let mut grid = Vec::new();
    for hz in [21, 60, 120, 240] {
        let (_, mode) = response((name, settings));
        let mut slow = [0_i32; 2];
        let mut target = Vec::new();
        for throttle in [false, true] {
            visit_pushes(&def, hz, mode, throttle, |speed, c, distance| {
                if speed < 20. {
                    slow[usize::from(throttle)] += c.damage;
                }
                if throttle {
                    target.push(distance);
                }
            });
        }
        target.sort_by(f32::total_cmp);
        let rows = sweep(hz, mode);
        let mut damage = rows.iter().map(|r| r.damage).collect::<Vec<_>>();
        let mut velocity = rows
            .iter()
            .filter_map(|r| r.timed_speed)
            .collect::<Vec<_>>();
        damage.sort_unstable();
        velocity.sort_by(f32::total_cmp);
        println!(
            "TUNE {name} {hz} {} {} {:.2} {} {} {} {:.2}",
            slow[0] / 12,
            slow[1] / 12,
            target[17].midpoint(target[18]),
            (damage[959] + damage[960]) as f32 / 2.,
            damage[1900],
            damage[1919],
            velocity[velocity.len() / 2]
        );
        grid.push((hz, rows));
    }
    report_spread(name, &grid);
}

fn compare(settings: &[Setting]) {
    std::thread::scope(|scope| {
        for &setting in settings {
            scope.spawn(move || Horizontal::Project.during(|| measure(setting)));
        }
    });
}

#[test]
#[ignore = "vary one car combat coefficient at a time"]
fn report_combat_sweep() {
    compare(&SWEEP);
}

const MIX: [Setting; 5] = [
    SOFT,
    QUARTER,
    ("trim", [100, 95, 85, 50]),
    ("lighter", [95, 100, 80, 50]),
    ("counter", [100, 105, 85, 50]),
];

#[test]
#[ignore = "check combinations and intermediate tick rates for spikes"]
fn report_combat_mix() {
    std::thread::scope(|scope| {
        for (name, params) in MIX.into_iter().chain([HALF, LOWER]) {
            scope.spawn(move || {
                Horizontal::Project.during(|| {
                    compare_rates(Horizontal::Project, policy(params), name);
                    let def = push_definition();
                    for hz in [21, 60, 120, 240] {
                        let mut travel = Vec::new();
                        let mut damage = 0;
                        visit_pushes(&def, hz, policy(params), true, |speed, c, d| {
                            travel.push(d);
                            if speed < 20. {
                                damage += c.damage;
                            }
                        });
                        travel.sort_by(f32::total_cmp);
                        println!(
                            "MIX {name} {hz} {:.2} {}",
                            travel[17].midpoint(travel[18]),
                            damage / 12
                        );
                    }
                });
            });
        }
    });
}

type RaceResponse = (&'static str, Horizontal, CarImpact);

fn pack(
    (name, clamp, rule): RaceResponse,
    hz: u32,
    track: &Track,
    stage: usize,
    seed: u64,
    heavy: bool,
    seconds: u32,
) {
    let mut slots = [15, 0, 12, 14, 13, 11, 1];
    if !heavy {
        slots.swap(0, 1);
    }
    let def = RaceDefinition::new(track.clone(), slots.map(attacker).to_vec(), seed)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_bots(6)
        .unwrap();
    let mut sim = Simulation::from_definition(&def);
    let mut timing = sim.motion_timing();
    timing.car_impact = rule;
    let throttle = Input::from_bits(Input::UP).unwrap();
    clamp.during(|| {
        while sim.frame() < hz * seconds && !sim.is_finished() {
            sim.step_with_timing(&[throttle], timing);
        }
    });
    let snapshot = sim.snapshot();
    let repairs = snapshot
        .cars
        .iter()
        .map(|c| c.progress.repair.repairs)
        .sum::<u32>();
    let gates = snapshot
        .cars
        .iter()
        .skip(1)
        .map(|c| {
            usize::from(c.progress.completed_laps) * track.checkpoints.len()
                + c.progress.next_checkpoint
        })
        .sum::<usize>();
    println!(
        "RACE {name} {hz} {stage} {seed} {heavy} {} {repairs} {gates}",
        sim.frame()
    );
    for (id, car) in snapshot.cars.iter().enumerate() {
        if let Some(frame) = car.progress.eliminated_at {
            let credit = car
                .progress
                .wasted_by
                .map_or(99, |other| slots[usize::from(other.0)]);
            println!(
                "LOSS {name} {hz} {stage} {seed} {heavy} {} {frame} {credit}",
                slots[id]
            );
        }
    }
}

fn races(settings: &[Setting], rates: &[u32], seconds: u32) {
    let modes = settings
        .iter()
        .map(|&setting| {
            let (clamp, rule) = response(setting);
            (setting.0, clamp, rule)
        })
        .collect::<Vec<_>>();
    race_responses(&modes, rates, seconds);
}

fn race_responses(settings: &[RaceResponse], rates: &[u32], seconds: u32) {
    std::thread::scope(|scope| {
        for stage in [1, 21, 22, 26] {
            for heavy in [true, false] {
                scope.spawn(move || {
                    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join(format!("../../assets/stages/{stage}.txt"));
                    let track = crate::race::test_content::original_stage(
                        &std::fs::read_to_string(path).unwrap(),
                    );
                    for &setting in settings {
                        for &hz in rates {
                            for seed in 0..4 {
                                pack(setting, hz, &track, stage, seed, heavy, seconds);
                            }
                        }
                    }
                });
            }
        }
    });
}

#[test]
#[ignore = "one-minute fixed mixed rosters with the same four stages and seeds"]
fn report_combat_races() {
    races(&[LIVE, CLAMP, HALF, LOWER], &[21, 120], 60);
}

#[test]
#[ignore = "shortlist with reduced damage threshold and two repeat floors"]
fn report_combat_shortlist() {
    races(&[SOFT, QUARTER], &[21, 120], 60);
}

// Equal incoming speeds isolate the matchup from grid position and AI.
#[test]
#[ignore = "damage by victim in equal-speed heavy versus light contacts"]
fn report_combat_matchups() {
    for heavy in [15, 13] {
        for light in [0, 1] {
            let def = RaceDefinition::new(
                Track {
                    trackers: vec![],
                    ..Track::default()
                },
                vec![attacker(heavy), attacker(light)],
                0,
            )
            .unwrap();
            for hz in [21, 120, 240] {
                for (name, params) in [LIVE, CLAMP, HALF, LOWER, SOFT, QUARTER] {
                    let (clamp, rule) = response((name, params));
                    let mut damage = [0_i64; 2];
                    let mut contacts = 0;
                    clamp.during(|| {
                        for speed in [60., 100., 140., 180.] {
                            for offset in [0., 70., 140., 210.] {
                                for gap in [900., 940., 980., 1020.] {
                                    let mut sim = impact_analysis::launch(
                                        &def,
                                        speed,
                                        -speed,
                                        offset,
                                        gap,
                                        impact_step(hz, rule),
                                    );
                                    let mut hit = false;
                                    for _ in 0..hz {
                                        let before = totals(&sim);
                                        sim.world.run_system_once(collide).unwrap();
                                        let after = totals(&sim);
                                        for slot in 0..2 {
                                            damage[slot] += i64::from(after[slot] - before[slot]);
                                        }
                                        hit |= after != before;
                                        sim.world.run_system_once(drive).unwrap();
                                    }
                                    contacts += u32::from(hit);
                                }
                            }
                        }
                    });
                    println!(
                        "DUEL {name} {hz} {heavy} {light} {contacts} {} {} {} {}",
                        damage[0],
                        damage[1],
                        def.cars()[0].maximum_damage(),
                        def.cars()[1].maximum_damage()
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "check the early pileups at two additional rates"]
fn report_combat_openings() {
    races(&[LIVE, SOFT, QUARTER], &[60, 240], 20);
}

#[test]
#[ignore = "isolate clamp and repeat effects in starting pileups"]
fn report_combat_controls() {
    races(&[CLAMP, HALF, STOCK90], &[60, 240], 20);
    races(&[STOCK100], &[21, 60, 120, 240], 20);
}

#[test]
fn tuning_controls_reproduce_original_and_half_repeat() {
    for (params, control) in [
        (CLAMP.1, CarImpact::Original),
        (HALF.1, CarImpact::Deform(Rule::HalfRepeat)),
    ] {
        let mut a = fixture(13, impact_step(120, control), true);
        let mut b = fixture(13, impact_step(120, policy(params)), true);
        for tick in 0..24 {
            for sim in [&mut a, &mut b] {
                sim.world.run_system_once(collide).unwrap();
                sim.world.run_system_once(drive).unwrap();
            }
            let mut left = a.snapshot();
            let mut right = b.snapshot();
            for car in left.cars.iter_mut().chain(&mut right.cars) {
                car.integration.outgoing.clear();
            }
            assert!(left == right, "{params:?} diverged at tick {tick}");
        }
    }
}

#[test]
#[ignore = "check slow bumps and Dr Monstaa impacts without changing the clamp"]
fn report_combat_stock_clamp() {
    for setting in [LIVE, STOCK90, STOCK100] {
        Horizontal::Original.during(|| measure(setting));
    }
}

#[test]
#[ignore = "one-minute races with only deformation changed"]
fn report_combat_stock_races() {
    races(&[STOCK90], &[21, 120], 60);
}

#[path = "pileup.rs"]
mod pileup;

#[test]
#[ignore = "test directed-pass impulse inputs in mixed starting grids"]
fn report_feedback_pack() {
    races(&[LIVE, FEEDBACK], &[21, 60, 120, 240], 4);
}

#[test]
#[ignore = "mixed opening with each fractional control"]
fn report_fractional_openings() {
    let settings =
        super::sustained::FRACTIONS.map(|(name, mode)| (name, Horizontal::Original, mode));
    race_responses(&settings, &[60, 120, 240], 4);
}

#[test]
#[ignore = "mixed opening with one full shove per proximity encounter"]
fn report_encounter_openings() {
    let settings =
        super::sustained::ENCOUNTERS.map(|(name, mode)| (name, Horizontal::Original, mode));
    race_responses(&settings, &[21, 60, 120, 240], 4);
}

#[test]
#[ignore = "compare encounter decay in seven-car starts"]
fn report_decay_openings() {
    let settings = super::sustained::DECAYS.map(|(name, mode)| (name, Horizontal::Original, mode));
    race_responses(&settings, &[60, 120, 240], 4);
}

#[test]
#[ignore = "measure gentler wheel decay in seven-car starts"]
fn report_gentle_openings() {
    let settings = super::sustained::GENTLE.map(|(name, mode)| (name, Horizontal::Original, mode));
    race_responses(&settings, &[60, 120, 240], 4);
}

#[test]
#[ignore = "separate recoil from deformation in seven-car starts"]
fn report_split_openings() {
    let settings = super::sustained::SPLIT.map(|(name, mode)| (name, Horizontal::Original, mode));
    race_responses(&settings, &[60, 120, 240], 4);
}

#[test]
#[ignore = "vary pair deformation retention in seven-car starts"]
fn report_wear_openings() {
    let settings = super::sustained::WEAR.map(|(name, mode)| (name, Horizontal::Original, mode));
    race_responses(&settings, &[60, 120, 240], 4);
}

#[path = "combat_mix.rs"]
mod combat_mix;
