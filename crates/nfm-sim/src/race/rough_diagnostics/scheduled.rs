//! Observe production ticks with the shared disturbance clock enabled.
use super::traction::Clock;
use super::*;
use std::io::Write;

fn simulation(seed: u64, hz: u32) -> Simulation {
    let mut track = Track {
        trackers: vec![tracker(3)],
        ..Track::default()
    };
    for checkpoint in &mut track.checkpoints {
        checkpoint.z = 90_000;
    }
    let definition =
        crate::definition::RaceDefinition::new(track, vec![CarDefinition::tornado()], seed)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_scheduled_roughness(true);
    Simulation::from_definition(&definition)
}

fn observe(sim: &mut Simulation) -> (Vec<contact_trace::Sample>, Vec<DriveEvent>) {
    let mut events = Vec::new();
    let phases = contact_trace::capture(|| {
        events = contact_trace::capture_drive(|| sim.step([Input::from_bits(Input::UP).unwrap()]));
    });
    (phases, events)
}

#[test]
#[ignore = "scheduled rough-road phase trace and causal exclusions; writes CSV"]
fn report_scheduled_rough_traction() {
    println!(
        "SCHEDULE_CAUSE,hz,reset,power_decay,scalar,physical,power,grip_fraction,partial_fraction,reset_loss"
    );
    for hz in [21_u32, 120, 240] {
        for reset in [true, false] {
            for power_decay in [true, false] {
                let m = feedback(3, hz, reset, power_decay, true);
                println!(
                    "SCHEDULE_CAUSE,{hz},{reset},{power_decay},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6}",
                    m.speed / 40.0,
                    m.wheel_speed / 40.0,
                    m.power / 40.0,
                    f64::from(m.applied_grip_ticks) / f64::from(hz * 40),
                    f64::from(m.partial_ticks) / f64::from(hz * 40),
                    m.reconciliation_loss / 8.0,
                );
            }
        }
    }
    let path = std::env::temp_dir().join("nfm-scheduled-rough-traction.csv");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(out, "seed,hz,tick,seconds,phase,speed,forward,vertical,y,pitch,roll,full,any,rough_phase,handoff,grip_enabled").unwrap();
    for seed in 0..3 {
        for hz in [21_u32, 120, 240] {
            let mut sim = simulation(seed, hz);
            for tick in 1..=hz * 2 {
                let (phases, events) = observe(&mut sim);
                let grip = events
                    .iter()
                    .any(|e| matches!(e, DriveEvent::Grip { enabled: true, .. }));
                let snapshot = sim.snapshot();
                let state = &snapshot.cars[0];
                for p in phases {
                    writeln!(out, "{seed},{hz},{tick},{:.9},{},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{},{},{:.9},{:?},{}",
                        f64::from(tick)/f64::from(hz),p.stage,p.speed,
                        p.forward_velocity.iter().sum::<f32>()/4.0,
                        p.velocity.iter().sum::<f32>()/4.0,p.origin[1],p.pose[1],p.pose[0],
                        u8::from(p.support[0]),u8::from(p.support[1]),
                        state.integration.roughness_phase,state.integration.drive_reconciliation,u8::from(grip)).unwrap();
                }
            }
        }
    }
    println!("{}", path.display());
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Short report horizon rounded to the nearest whole production tick"
)]
#[test]
#[ignore = "single small upward kick isolates gravity/support sampling, without later roughness"]
fn report_small_kick_traction() {
    println!(
        "SMALL_KICK,pattern,kick,clock,seconds,grip_seconds,any_support_seconds,peak_lift,pitch,roll,forward,reset_loss"
    );
    for pattern in ["all", "one", "diagonal"] {
        for kick in [2.0, 6.0, 12.0, 24.0] {
            for clock in [
                Clock::Source,
                Clock::Experimental(21),
                Clock::Experimental(120),
                Clock::Experimental(240),
            ] {
                let hz = clock.hz();
                let ticks = (hz * 0.15).round() as u32;
                let mut car = initial();
                car.physics.scy = match pattern {
                    "one" => [-kick, 0.0, 0.0, 0.0],
                    "diagonal" => [-kick, 0.0, 0.0, -kick],
                    _ => [-kick; 4],
                };
                let mut integration = Integration::default();
                let mut random = PhysicsRandom::new(0);
                let mut grip_seconds = 0.0;
                let mut support_seconds = 0.0;
                let mut rise = 0.0_f32;
                let mut reset_loss = 0.0;
                for _ in 0..ticks {
                    let events = contact_trace::capture_drive(|| {
                        advance_motion(
                            &mut car.physics,
                            &mut car.body,
                            Input::from_bits(Input::UP).unwrap(),
                            TORNADO,
                            &[tracker(0)],
                            &mut random,
                            &mut MotionStep::new(clock.step(), &mut integration),
                        );
                    });
                    for event in events {
                        match event {
                            DriveEvent::Grip { enabled, .. } => {
                                grip_seconds += f64::from(u8::from(enabled)) / hz;
                            }
                            DriveEvent::Reconciliation { before, after, .. } => {
                                reset_loss += f64::from(before - after);
                            }
                        }
                    }
                    support_seconds += f64::from(u8::from(car.physics.wtouch)) / hz;
                    rise = rise.max(206.0 - car.body.y);
                }
                println!(
                    "SMALL_KICK,{pattern},{kick},{},{:.9},{grip_seconds:.9},{support_seconds:.9},{rise:.9},{:.9},{:.9},{:.9},{reset_loss:.9}",
                    clock.name(),
                    f64::from(ticks) / hz,
                    car.physics.pzy,
                    car.physics.pxy,
                    car.physics.scz.iter().sum::<f32>() / 4.0
                );
            }
        }
    }
}

#[test]
fn scheduled_rough_acceleration_is_accounted_for_by_supported_grip() {
    for hz in [21, 120, 240] {
        for seed in 0..3 {
            let mut traced = simulation(seed, hz);
            let mut plain = simulation(seed, hz);
            let mut transferred = 0.0_f64;
            for tick in 0..hz * 2 {
                let (phases, events) = observe(&mut traced);
                plain.step([Input::from_bits(Input::UP).unwrap()]);
                assert_eq!(
                    traced.snapshot(),
                    plain.snapshot(),
                    "observer changed {hz} Hz seed {seed} tick {tick}"
                );
                for pair in phases.windows(2) {
                    let before = &pair[0];
                    let after = &pair[1];
                    if before.stage == "free" && after.stage == "collision" {
                        let change = after
                            .forward_velocity
                            .iter()
                            .map(|v| f64::from(*v))
                            .sum::<f64>()
                            / 4.0
                            - before
                                .forward_velocity
                                .iter()
                                .map(|v| f64::from(*v))
                                .sum::<f64>()
                                / 4.0;
                        // Rocking can reduce world-forward speed while grip
                        // follows the current pitch. Check signed transfer and
                        // its force bound, not a trajectory-specific monotonicity.
                        let bound = f64::from(TORNADO.grip * Step::at(hz).authored_dt);
                        assert!(
                            change.abs() <= bound + 0.001,
                            "{hz} Hz seed {seed} tick {tick}: grip transfer {change} exceeds {bound}"
                        );
                        if change != 0.0 {
                            assert!(
                                events
                                    .iter()
                                    .any(|e| matches!(e, DriveEvent::Grip { enabled: true, .. }))
                            );
                        }
                        transferred += change;
                    } else {
                        assert_eq!(
                            before.forward_velocity, after.forward_velocity,
                            "forward velocity changed outside grip: {} -> {} at {hz} Hz seed {seed} tick {tick}",
                            before.stage, after.stage
                        );
                    }
                }
            }
            let actual = traced.snapshot().cars[0]
                .physics
                .scz
                .iter()
                .map(|v| f64::from(*v))
                .sum::<f64>()
                / 4.0;
            assert!(
                (actual - transferred).abs() < 1e-9,
                "unaccounted forward motion at {hz} Hz seed {seed}"
            );
        }
    }
}

#[test]
#[ignore = "per-wheel support opportunities in the unchanged production trajectory"]
fn report_partial_support_opportunities() {
    println!(
        "SUPPORT_OPPORTUNITY,hz,grip_fraction,mean_supported_wheel_fraction,unused_supported_wheel_fraction,unsupported_grip_fraction,full_contact_fraction"
    );
    for hz in [21, 120, 240] {
        let mut enabled_ticks = 0;
        let mut corners = 0;
        let mut unused_corners = 0;
        let mut unsupported_grip = 0;
        let mut full_ticks = 0;
        for seed in 0..8 {
            let mut sim = simulation(seed, hz);
            for _ in 0..hz * 5 {
                let (phases, events) = observe(&mut sim);
                let entry = phases.iter().find(|p| p.stage == "entry").unwrap();
                let free = phases.iter().find(|p| p.stage == "free").unwrap();
                let count =
                    contact_trace::supported_wheel_count(free.points, entry.points, &[tracker(3)]);
                let enabled = events
                    .iter()
                    .any(|e| matches!(e, DriveEvent::Grip { enabled: true, .. }));
                enabled_ticks += u32::from(enabled);
                corners += u32::try_from(count).unwrap();
                if !enabled {
                    unused_corners += u32::try_from(count).unwrap();
                }
                unsupported_grip += u32::from(enabled && count == 0);
                full_ticks += u32::from(count == 4);
            }
        }
        let time = f64::from(hz * 40);
        println!(
            "SUPPORT_OPPORTUNITY,{hz},{:.9},{:.9},{:.9},{:.9},{:.9}",
            f64::from(enabled_ticks) / time,
            f64::from(corners) / (4.0 * time),
            f64::from(unused_corners) / (4.0 * time),
            f64::from(unsupported_grip) / time,
            f64::from(full_ticks) / time
        );
    }
}
