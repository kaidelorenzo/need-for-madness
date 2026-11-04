//! Player-input reproductions, retaining solver phases rather than inferring
//! impulses from body motion alone. Reports are observations, not parity limits.
use super::*;
use crate::legacy_physics::contact_trace;
use std::{fmt::Write, fs};

mod contrast;
mod long_delay;

fn isolated_fall(hz: u32) -> Simulation {
    let definition = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut initial = sim.snapshot();
    let car = &mut initial.cars[0];
    car.body.x = 0.0;
    car.body.y = 82.0;
    car.body.z = 0.0;
    car.body.xy = 0.0;
    car.body.zy = 55.0;
    car.body.xz = 0.0;
    car.body.polygons = Arc::from([]);
    car.physics.pxy = 0.0;
    car.physics.pzy = 55.0;
    car.physics.scy = [125.0; 4];
    car.physics.scz = [240.0; 4];
    car.physics.speed = 240.0;
    car.physics.power = 98.0;
    car.physics.wtouch = false;
    car.physics.mtouch = false;
    sim.restore(&initial);
    sim
}

fn source_fall_trace(input: Input) -> Vec<contact_trace::Sample> {
    trace_source_fall(isolated_fall(21), input)
}

fn trace_source_fall(mut sim: Simulation, input: Input) -> Vec<contact_trace::Sample> {
    contact_trace::capture(|| {
        for _ in 0..12 {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            sim.step_legacy_reference([input]);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[0];
            contact_trace::record(
                "final",
                &car.physics,
                &car.body,
                car.body.geometry.grat,
                None,
            );
        }
    })
}

#[test]
fn large_fall_with_down_held_matches_native_java() {
    contact_trace::assert_java_phases(
        include_str!("../../../tests/fixtures/landing_held_down_large_fall_steps.csv"),
        &source_fall_trace(Input::from_bits(Input::HANDBRAKE | Input::DOWN).unwrap()),
    );
}

#[test]
fn large_fall_can_rebound_in_two_wheel_pairs_in_native_java() {
    let trace = source_fall_trace(Input::NEUTRAL);
    contact_trace::assert_java_phases(
        include_str!("../../../tests/fixtures/landing_staggered_large_fall_steps.csv"),
        &trace,
    );
    let mut final_phases = trace.iter().filter(|s| s.stage == "final");
    let first = final_phases.next().unwrap();
    let second = final_phases.next().unwrap();
    assert!(first.velocity[..2].iter().all(|v| *v > 0.0));
    assert!(first.velocity[2..].iter().all(|v| *v < 0.0));
    assert!(second.velocity.iter().all(|v| *v < 0.0));
    assert!(
        second.origin[1] < first.origin[1],
        "the body rises after the second pair hits"
    );
}

#[test]
fn touchdown_air_translation_is_travel_for_the_eligible_update_not_a_stored_impulse() {
    let balanced = Input::from_bits(Input::HANDBRAKE | Input::UP | Input::DOWN).unwrap();
    for (source, hz) in [(true, 21), (false, 120)] {
        let mut neutral = isolated_fall(hz);
        let mut lifting = isolated_fall(hz);
        let advance = |sim: &mut Simulation, input| {
            if source {
                sim.step_legacy_reference([input]);
            } else {
                sim.step([input]);
            }
        };
        advance(&mut neutral, Input::NEUTRAL);
        advance(&mut lifting, balanced);
        let neutral = neutral.snapshot();
        let lifted = lifting.snapshot();
        let n = &neutral.cars[0];
        let c = &lifted.cars[0];
        // Balanced pitch isolates commanded translation from attitude changes.
        assert!((n.physics.pzy - c.physics.pzy).abs() < 0.001);
        assert_eq!(
            n.physics.scy, c.physics.scy,
            "lift does not add wheel momentum"
        );
        let h = if source {
            1.0
        } else {
            LEGACY_UPDATES_PER_SECOND / hz as f32
        };
        assert!((n.body.y - c.body.y - TORNADO.airc as f32 * h).abs() < 0.001);
        assert!(c.physics.wtouch);
        assert_eq!(
            c.physics.loop_state, 2,
            "eligibility came from the pre-contact state"
        );
        advance(&mut lifting, balanced);
        assert_eq!(
            lifting.snapshot().cars[0].physics.loop_state,
            -1,
            "latched touchdown enters recovery on the next update; held lift is no longer eligible"
        );
    }
}

#[test]
#[ignore = "compare isolated staged rebound clocks; writes solver phases under /tmp"]
fn report_isolated_large_fall_rebound() {
    let mut summary = String::from(
        "mode,held,tick,end_ms,y,pitch,mean_vy,reflected_mask,free_degrees,contact_degrees,applied_degrees\n",
    );
    for (mode, hz) in [
        ("source", 21),
        ("experimental21", 21),
        ("experimental120", 120),
    ] {
        for held in [false, true] {
            let mut sim = isolated_fall(hz);
            let mut report = format!("{}\n", contact_trace::HEADER);
            let bits = if held {
                Input::HANDBRAKE | Input::DOWN
            } else {
                0
            };
            let clock = if mode == "source" {
                f64::from(LEGACY_UPDATES_PER_SECOND)
            } else {
                f64::from(hz)
            };
            for tick in 1..=hz {
                let mut phases = Vec::new();
                let alignment = contact_trace::capture_alignment(|| {
                    phases = contact_trace::capture(|| {
                        let input = Input::from_bits(bits).unwrap();
                        if mode == "source" {
                            sim.step_legacy_reference([input]);
                        } else {
                            sim.step([input]);
                        }
                    });
                });
                let c = sim.snapshot().cars.remove(0);
                let mask = c
                    .physics
                    .scy
                    .iter()
                    .enumerate()
                    .fold(0_u8, |mask, (k, v)| mask | (u8::from(*v < 0.0) << k));
                let pitch = alignment
                    .iter()
                    .filter(|a| a.axis == 0)
                    .max_by(|a, b| a.applied.abs().total_cmp(&b.applied.abs()));
                writeln!(
                    summary,
                    "{mode},{held},{tick},{},{},{},{},{mask},{},{},{}",
                    f64::from(tick) * 1000.0 / clock,
                    c.body.y,
                    c.physics.pzy,
                    c.physics.scy.iter().sum::<f32>() / 4.0,
                    pitch.map_or(0.0, |p| p.free),
                    pitch.map_or(0.0, |p| p.contact),
                    pitch.map_or(0.0, |p| p.applied)
                )
                .unwrap();
                for phase in phases {
                    writeln!(report, "{}", phase.row(usize::try_from(tick).unwrap())).unwrap();
                }
            }
            let path = std::env::temp_dir().join(format!("nfm-isolated-fall-{mode}-{held}.csv"));
            fs::write(&path, report).unwrap();
            println!("{}", path.display());
        }
    }
    let path = std::env::temp_dir().join("nfm-isolated-fall-timing.csv");
    fs::write(&path, summary).unwrap();
    println!("{}", path.display());
}

#[test]
#[ignore = "trace real Garden Down-assisted falls; writes bounded CSV files in /tmp"]
fn report_down_assisted_large_falls() {
    let text = include_str!("../../../../../assets/models/2000tornados.rad");
    let car = Arc::new(CarDefinition::from_rad(text, crate::car::BUILTIN_SPECS[0]).unwrap());
    let definition = RaceDefinition::new(
        original_stage(include_str!("../../../../../assets/stages/17.txt")),
        vec![car],
        0,
    )
    .unwrap()
    .with_tick_hz(120)
    .unwrap();
    let mut summary =
        String::from("hold,tick,input,y,dy,roll,pitch,loop,contact,full,vy0,vy1,vy2,vy3\n");
    for hold in [0, 60, 120, 180, 240, 360, 2400] {
        let mut sim = Simulation::from_definition(&definition);
        let mut phases = format!("hold,{}\n", contact_trace::HEADER);
        let mut flight = None;
        let mut first_contact = None;
        let mut previous_y = sim.snapshot().cars[0].body.y;
        for tick in 0..120 * 12 {
            let bits = match flight {
                None => Input::UP,
                Some(start) if tick - start < hold => Input::HANDBRAKE | Input::DOWN,
                Some(_) => 0,
            };
            let trace = contact_trace::capture(|| {
                sim.step([Input::from_bits(bits).unwrap()]);
            });
            let snapshot = sim.snapshot();
            let c = &snapshot.cars[0];
            if tick > 120 && !c.physics.wtouch && flight.is_none() {
                flight = Some(tick);
            }
            if flight.is_some() && c.physics.wtouch && first_contact.is_none() {
                first_contact = Some(tick);
                println!(
                    "hold={hold} contact={tick} pitch={} x={} y={} z={}",
                    c.physics.pzy, c.body.x, c.body.y, c.body.z
                );
            }
            if first_contact.is_some_and(|contact| tick <= contact + 180) {
                for phase in trace {
                    writeln!(
                        phases,
                        "{hold},{}",
                        phase.row(usize::try_from(tick).unwrap())
                    )
                    .unwrap();
                }
                let p = &c.physics;
                writeln!(
                    summary,
                    "{hold},{tick},{bits},{},{},{},{},{},{},{},{},{},{},{}",
                    c.body.y,
                    previous_y - c.body.y,
                    p.pxy,
                    p.pzy,
                    p.loop_state,
                    p.wtouch,
                    p.mtouch,
                    p.scy[0],
                    p.scy[1],
                    p.scy[2],
                    p.scy[3]
                )
                .unwrap();
            }
            previous_y = c.body.y;
        }
        let path = std::env::temp_dir().join(format!("nfm-large-fall-{hold}-phases.csv"));
        fs::write(path, phases).unwrap();
    }
    let path = std::env::temp_dir().join("nfm-large-fall-summary.csv");
    fs::write(&path, summary).unwrap();
    println!("{}", path.display());
}
