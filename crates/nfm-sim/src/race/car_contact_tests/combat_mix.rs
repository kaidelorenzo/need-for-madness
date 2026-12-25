//! Group wheel samples by directed proximity encounter in live seven-car races.
use super::*;

fn settings() -> impl Iterator<Item = (&'static str, CarImpact)> {
    [("stock", CarImpact::Original)]
        .into_iter()
        .chain(super::super::sustained::WEAR)
        .chain(
            (CarImpact::BUILD == CarImpact::ImpactWear).then_some(("playable", CarImpact::BUILD)),
        )
}

#[derive(Default)]
struct Encounter {
    start: u32,
    last: u32,
    heading: f32,
    speed: f32,
    damage: [i32; 2],
    ticks: u32,
}

fn models() -> Vec<Arc<CarDefinition>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    crate::catalog::CAR_NAMES
        .iter()
        .enumerate()
        .map(|(slot, name)| {
            let source = std::fs::read_to_string(root.join(format!("{name}.rad"))).unwrap();
            Arc::new(CarDefinition::from_rad(&source, crate::car::BUILTIN_SPECS[slot]).unwrap())
        })
        .collect()
}

fn run(def: &RaceDefinition, slots: [usize; 7], hz: u32, label: &str, mode: CarImpact) {
    let mut sim = Simulation::from_definition(def);
    let mut timing = sim.motion_timing();
    timing.car_impact = mode;
    let mut active = std::collections::BTreeMap::new();
    let emit = |[a, b]: [usize; 2], e: Encounter| {
        println!(
            "DUEL {label} {} {} {} {} {} {} {} {} {}",
            slots[a],
            slots[b],
            e.start,
            e.last,
            e.ticks,
            e.heading,
            e.speed,
            e.damage[0],
            e.damage[1]
        );
    };
    let throttle = Input::from_bits(Input::UP).unwrap();
    for tick in 0..hz * 12 {
        if sim.is_finished() {
            break;
        }
        let headings = sim
            .entities
            .iter()
            .map(|&id| sim.world.get::<VehicleBody>(id).unwrap().xz)
            .collect::<Vec<_>>();
        let hits = collision_trace::capture(|| sim.step_with_timing(&[throttle], timing));
        for hit in hits.into_iter().filter(|s| s.transfers != 0) {
            let [a, b] = hit.ids;
            let entry = active.entry(hit.ids).or_insert_with(|| {
                let [u, v] = hit.before;
                let angle = (headings[a] - headings[b]).rem_euclid(360.);
                Encounter {
                    start: tick,
                    last: tick,
                    ticks: 1,
                    heading: angle.min(360. - angle),
                    speed: (u[0] - v[0]).hypot(u[2] - v[2]),
                    ..Encounter::default()
                }
            });
            entry.ticks += u32::from(entry.last != tick);
            entry.last = tick;
            entry.damage[0] += hit.damage[0];
            entry.damage[1] += hit.damage[1];
        }
        active.retain(|&[a, b], entry| {
            let held = sim
                .world
                .get::<VehiclePhysics>(sim.entities[a])
                .unwrap()
                .caught[b];
            if !held {
                emit([a, b], std::mem::take(entry));
            }
            held
        });
    }
    for (ids, entry) in active {
        emit(ids, entry);
    }
    let snap = sim.snapshot();
    let lost = snap
        .cars
        .iter()
        .filter(|c| c.progress.eliminated_at.is_some())
        .count();
    println!("FINISH {label} {} {lost}", sim.frame());
}

#[test]
#[ignore = "twelve seconds of mixed seven-car encounters with rotating rosters"]
fn report_playtest_mix() {
    let cars = models();
    std::thread::scope(|scope| {
        for (index, stage) in [1, 3, 6, 10, 15, 21, 22, 26].into_iter().enumerate() {
            let cars = &cars;
            scope.spawn(move || {
                let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../../assets/stages/{stage}.txt"));
                let track = crate::race::test_content::original_stage(
                    &std::fs::read_to_string(path).unwrap(),
                );
                for seat in 0..2 {
                    let slots = std::array::from_fn(|i| (index * 2 + seat + 5 * i) % 16);
                    for hz in [60, 90, 120, 240] {
                        let def = RaceDefinition::new(
                            track.clone(),
                            slots.map(|s| cars[s].clone()).to_vec(),
                            (stage * 10 + seat) as u64,
                        )
                        .unwrap()
                        .with_tick_hz(hz)
                        .unwrap()
                        .with_bots(6)
                        .unwrap();
                        for (name, mode) in settings() {
                            run(
                                &def,
                                slots,
                                hz,
                                &format!("{name} {hz} {stage} {seat}"),
                                mode,
                            );
                        }
                    }
                }
            });
        }
    });
}

#[test]
#[ignore = "matched angles and approach speeds across all 16 models"]
fn report_playtest_angles() {
    let cars = models();
    std::thread::scope(|scope| {
        for (name, mode) in settings() {
            for hz in [60, 90, 120, 240] {
                let cars = &cars;
                scope.spawn(move || {
                    for a in 0..16 {
                        for offset in [1, 4, 8, 15] {
                            let b = (a + offset) % 16;
                            let def = RaceDefinition::new(
                                Track {
                                    trackers: vec![],
                                    ..Track::default()
                                },
                                vec![cars[a].clone(), cars[b].clone()],
                                0,
                            )
                            .unwrap();
                            for yaw in [0_f32, 45., 90., 180.] {
                                for speed in [50_f32, 120., 200.] {
                                    let target = speed * 0.5;
                                    let vx = -target * yaw.to_radians().sin();
                                    let vz = target * yaw.to_radians().cos();
                                    let approach = (speed - vz).hypot(vx);
                                    for miss in [0., 180.] {
                                        // Offset the two incoming paths perpendicular to relative motion.
                                        let x = (-vx * 900. + (speed - vz) * miss) / approach;
                                        let z = ((speed - vz) * 900. + vx * miss) / approach;
                                        let mut sim = impact_analysis::launch(
                                            &def,
                                            speed,
                                            target,
                                            x,
                                            z,
                                            impact_step(hz, mode),
                                        );
                                        let entity = sim.entities[1];
                                        sim.world.get_mut::<VehicleBody>(entity).unwrap().xz = yaw;
                                        let mut car =
                                            sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                                        car.scx = [vx; 4];
                                        car.scz = [vz; 4];
                                        let row = observe(sim, hz);
                                        println!(
                                            "ANGLE {name} {hz} {a} {b} {yaw} {speed} {miss} {} {}",
                                            row.damage,
                                            row.timed_speed.is_some()
                                        );
                                    }
                                }
                            }
                        }
                    }
                });
            }
        }
    });
}

#[test]
fn playable_pushes_match_pair_wear() {
    use crate::legacy_physics::decay::{Curve, Scope};
    let def = push_definition();
    let pushes = |hz, mode| {
        let mut rows = Vec::new();
        visit_pushes(&def, hz, mode, true, |_, counts, distance| {
            rows.push((counts.damage, counts.shoves, distance.to_bits()));
        });
        rows
    };
    for hz in [60, 120, 240] {
        let diagnostic = CarImpact::Decay(Curve::Wear(95), Scope::Pair);
        assert_eq!(pushes(hz, CarImpact::ImpactWear), pushes(hz, diagnostic));
    }
}
