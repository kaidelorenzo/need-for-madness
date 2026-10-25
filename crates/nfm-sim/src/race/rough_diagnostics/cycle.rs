//! Matched post-burst states, followed through one support/reacquisition cycle.
use super::*;

#[derive(Clone, Copy, Debug)]
enum Clock {
    Source,
    Fixed(u32),
}
impl Clock {
    fn scale(self) -> f64 {
        match self {
            Self::Source => 1.0,
            Self::Fixed(hz) => f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(hz),
        }
    }
    fn name(self) -> String {
        match self {
            Self::Source => "source".into(),
            Self::Fixed(hz) => hz.to_string(),
        }
    }
}
fn burst(seed: u64) -> (CarSnapshot, PhysicsRandom) {
    let mut c = initial();
    let mut random = PhysicsRandom::new(seed);
    let mut integration = Integration::default();
    advance_motion(
        &mut c.physics,
        &mut c.body,
        Input::from_bits(Input::UP).unwrap(),
        TORNADO,
        &[tracker(3)],
        &[],
        &mut random,
        &mut MotionStep::new(Step::SOURCE, &mut integration),
    );
    // The real source update assigned all four random kick choices. Keep their
    // ordering/result and support latch, then using smooth support to isolate this impulse.
    c.integration = integration;
    (c, random)
}
#[derive(Default)]
struct Measurement {
    full: f64,
    partial: f64,
    positive_grip: f64,
    negative_grip: f64,
    lost: Option<f64>,
    regained: Option<f64>,
    transitions: u32,
}
fn run(seed: u64, clock: Clock, updates: u32, trace: bool) {
    let (mut c, mut random) = burst(seed);
    let mut integration = c.integration.clone();
    let start_z = c.body.z;
    let mut m = Measurement::default();
    let mut elapsed = 0.0_f64;
    println!(
        "CYCLE_BEGIN,{seed},{},{updates},{:?}",
        clock.name(),
        c.physics.scy
    );
    while elapsed < f64::from(updates) {
        let scale = clock.scale().min(f64::from(updates) - elapsed);
        let supported = c.physics.mtouch;
        let before = c.physics.scz.iter().sum::<f32>() / 4.0;
        if supported {
            m.full += scale;
        } else if c.physics.wtouch {
            m.partial += scale;
        }
        if trace {
            println!("CYCLE_STEP,{seed},{},{elapsed:.8},{scale:.8}", clock.name());
        }
        #[allow(clippy::cast_possible_truncation)] // Clipped to a supported timestep.
        let timing = Step {
            scale: scale as f32,
            ..Step::SOURCE
        };
        advance_motion(
            &mut c.physics,
            &mut c.body,
            Input::from_bits(Input::UP).unwrap(),
            TORNADO,
            &[tracker(0)],
            &[],
            &mut random,
            &mut MotionStep::new(timing, &mut integration),
        );
        elapsed += scale;
        let after = c.physics.scz.iter().sum::<f32>() / 4.0;
        m.positive_grip += f64::from((after - before).max(0.0));
        m.negative_grip += f64::from((before - after).max(0.0));
        if supported != c.physics.mtouch {
            m.transitions += 1;
            if !c.physics.mtouch {
                m.lost.get_or_insert(elapsed);
            } else if m.lost.is_some() {
                m.regained.get_or_insert(elapsed);
            }
            if trace {
                println!(
                    "CYCLE_SUPPORT,{seed},{},{elapsed:.8},{},{},{:.5},{:.5}",
                    clock.name(),
                    c.physics.mtouch,
                    c.physics.wtouch,
                    c.physics.pxy,
                    c.physics.pzy
                );
            }
        }
        if trace {
            println!(
                "CYCLE_END_STEP,{seed},{},{elapsed:.8},{:.5},{:.5},{:.5},{:.5},{:.5},{:?}",
                clock.name(),
                c.body.y,
                c.body.z,
                c.physics.speed,
                c.physics.pxy,
                c.physics.pzy,
                c.physics.scy
            );
        }
    }
    println!(
        "CYCLE,{seed},{},{updates},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{},{:.6},{:.6},{:.6},{:.6},{:.6}",
        clock.name(),
        c.body.z - start_z,
        c.body.y,
        c.physics.scz.iter().sum::<f32>() / 4.0,
        m.positive_grip,
        m.negative_grip,
        m.full / f64::from(LEGACY_UPDATES_PER_SECOND),
        m.transitions,
        m.partial / f64::from(LEGACY_UPDATES_PER_SECOND),
        m.lost
            .map_or(-1.0, |time| time / f64::from(LEGACY_UPDATES_PER_SECOND)),
        m.regained
            .map_or(-1.0, |time| time / f64::from(LEGACY_UPDATES_PER_SECOND)),
        c.physics.pxy,
        c.physics.pzy
    );
}
#[test]
#[ignore = "matched-time post-burst contact-cycle report; no cross-rate parity assertion"]
fn report_asymmetric_rough_cycle() {
    println!(
        "CYCLE,seed,clock,source_updates,travel_z_cm,body_y_cm,forward_wheel_speed,positive_grip,negative_grip,full_support_seconds,support_transitions,partial_support_seconds,first_loss_seconds,first_reacquisition_seconds,roll,pitch"
    );
    for seed in [0, 1, 2] {
        for clock in [
            Clock::Source,
            Clock::Fixed(20),
            Clock::Fixed(21),
            Clock::Fixed(59),
            Clock::Fixed(120),
            Clock::Fixed(144),
            Clock::Fixed(240),
        ] {
            for updates in [1, 2, 4, 8, 16, 32] {
                // A clipped 20 Hz window of exactly one source update selects
                // Step::SOURCE and its integer policy. Do not label it 20 Hz.
                if matches!(clock, Clock::Fixed(20)) && updates == 1 {
                    continue;
                }
                run(seed, clock, updates, false);
            }
        }
    }
}
#[test]
#[ignore = "per-tick post-burst trace; run alone when temporarily instrumenting movement stages"]
fn trace_asymmetric_rough_cycle() {
    for clock in [Clock::Source, Clock::Fixed(20), Clock::Fixed(120)] {
        run(0, clock, 16, true);
    }
}
