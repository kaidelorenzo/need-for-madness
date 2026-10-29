//! Production-clock trace from one shared, source-generated rough burst.
use super::*;
use crate::legacy_physics::contact_trace::{self, DriveEvent};
use std::{fmt::Write as _, io::Write};

#[derive(Clone, Copy, Debug)]
pub(super) enum Clock {
    Source,
    Baseline21,
    Experimental(u32),
}
impl Clock {
    pub(super) fn hz(self) -> f64 {
        match self {
            Self::Source => f64::from(LEGACY_UPDATES_PER_SECOND),
            Self::Baseline21 => 21.0,
            Self::Experimental(hz) => f64::from(hz),
        }
    }
    pub(super) fn step(self) -> Step {
        match self {
            Self::Source => Step::SOURCE,
            Self::Baseline21 => Step::at(21),
            Self::Experimental(hz) => Step::at(hz).with_experimental_scaling(true),
        }
    }
    pub(super) fn name(self) -> String {
        match self {
            Self::Source => "source".into(),
            Self::Baseline21 => "baseline21".into(),
            Self::Experimental(hz) => format!("default{hz}"),
        }
    }
}
fn mean(v: [f32; 4]) -> f64 {
    v.into_iter().map(f64::from).sum::<f64>() / 4.0
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Bounded diagnostic horizon rounded down to whole ticks"
)]
fn run(seed: u64, clock: Clock, out: &mut impl Write) {
    let (mut car, mut random) = super::cycle::burst(seed);
    let mut integration = car.integration.clone();
    let count = (clock.hz() * 0.6).floor() as u32;
    for tick in 1..=count {
        let before = car.clone();
        let rng_before = random.clone();
        let integration_before = integration.clone();
        let mut events = Vec::new();
        let phases = contact_trace::capture(|| {
            events = contact_trace::capture_drive(|| {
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
        });
        // Repeat each actual update from the same complete state. Observers
        // must not consume RNG or otherwise alter the source/production path.
        let mut replay = before;
        let mut replay_rng = rng_before;
        let mut replay_integration = integration_before;
        advance_motion(
            &mut replay.physics,
            &mut replay.body,
            Input::from_bits(Input::UP).unwrap(),
            TORNADO,
            &[tracker(0)],
            &mut replay_rng,
            &mut MotionStep::new(clock.step(), &mut replay_integration),
        );
        assert_eq!(car, replay);
        assert_eq!(random, replay_rng);
        assert_eq!(integration, replay_integration);
        write_tick(
            out,
            Tick {
                seed,
                clock,
                index: tick,
                car: &car,
                partial_time: integration.ground_contact_time,
                remaining: integration.drive_reconciliation,
                events: &events,
                phases: &phases,
            },
        );
    }
}

struct Tick<'a> {
    seed: u64,
    clock: Clock,
    index: u32,
    car: &'a CarSnapshot,
    partial_time: f32,
    remaining: Option<f32>,
    events: &'a [DriveEvent],
    phases: &'a [contact_trace::Sample],
}

#[allow(
    clippy::float_cmp,
    reason = "Exact floor projection identifies handled corners"
)]
fn write_tick(out: &mut impl Write, sample: Tick<'_>) {
    let Tick {
        seed,
        clock,
        index: tick,
        car,
        partial_time,
        remaining,
        events,
        phases,
    } = sample;
    let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
    let entry = phase("entry");
    let free = phase("free");
    let grip = phase("collision");
    let projected = phase("projected");
    let reconstructed = phase("reconstructed");
    let enabled = events
        .iter()
        .find_map(|e| match e {
            DriveEvent::Grip { enabled } => Some(*enabled),
            DriveEvent::Reconciliation { .. } => None,
        })
        .unwrap();
    let reset = events.iter().find_map(|e| match e {
        DriveEvent::Reconciliation {
            before,
            after,
            complete,
        } => Some((*before, *after, *complete)),
        DriveEvent::Grip { .. } => None,
    });
    let mask = (0..4).fold(0_u8, |mask, k| {
        mask | if projected.points[1][k] == 250.0 && grip.points[1][k] > 245.0 {
            1 << k
        } else {
            0
        }
    });
    let mut row = format!(
        "{seed},{},{},{tick},{:.9}",
        clock.name(),
        clock.hz(),
        f64::from(tick) / clock.hz()
    );
    for flag in [entry.support[0], entry.support[1], enabled] {
        write!(row, ",{}", u8::from(flag)).unwrap();
    }
    write!(
        row,
        ",{mask},{},{}",
        u8::from(car.physics.mtouch),
        u8::from(car.physics.wtouch)
    )
    .unwrap();
    for value in [
        f64::from(free.speed),
        f64::from(grip.speed),
        mean(free.forward_velocity),
        mean(grip.forward_velocity),
        mean(grip.forward_velocity) - mean(free.forward_velocity),
        mean(free.velocity),
        mean(grip.velocity),
        mean(projected.velocity),
        mean(phase("aligned").velocity),
        f64::from(car.body.y),
        f64::from(car.body.z),
        f64::from(car.physics.pxy),
        f64::from(car.physics.pzy),
        f64::from(partial_time),
    ] {
        write!(row, ",{value:.9}").unwrap();
    }
    if let Some(remaining) = remaining {
        write!(row, ",{remaining:.9}").unwrap();
    } else {
        row.push(',');
    }
    if let Some((before, after, complete)) = reset {
        write!(row, ",{before:.9},{after:.9},{}", u8::from(complete)).unwrap();
    } else {
        row.push_str(",,,");
    }
    for points in [free.points[1], projected.points[1], reconstructed.points[1]] {
        for y in points {
            write!(row, ",{y:.9}").unwrap();
        }
    }
    writeln!(out, "{row}").unwrap();
}

#[test]
#[ignore = "shared source burst, true grip/reconciliation decisions, whole ticks only; writes CSV"]
fn report_shared_rough_burst_traction() {
    let path = std::env::temp_dir().join("nfm-shared-rough-traction.csv");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(out,"seed,mode,hz,tick,seconds,entry_full,entry_any,grip_enabled,contact_mask,after_full,after_any,scalar_before_grip,scalar_after_grip,forward_before_grip,forward_after_grip,grip_forward_delta,vertical_before_grip,vertical_after_grip,vertical_after_contact,vertical_after_alignment,body_y,body_z,roll,pitch,partial_clock,handoff_remaining,reset_before,reset_after,reset_complete,free_y0,free_y1,free_y2,free_y3,projected_y0,projected_y1,projected_y2,projected_y3,rigid_y0,rigid_y1,rigid_y2,rigid_y3").unwrap();
    for seed in 0..8 {
        for clock in [
            Clock::Source,
            Clock::Baseline21,
            Clock::Experimental(21),
            Clock::Experimental(120),
            Clock::Experimental(240),
        ] {
            run(seed, clock, &mut out);
        }
    }
    println!("{}", path.display());
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "One bounded authored interval observed at the nearest complete configured tick"
)]
fn continuous_reacquisition(clock: Clock) -> (f64, f64) {
    reacquisition_case(
        clock,
        230.0,
        200.0,
        0.0,
        Input::from_bits(Input::UP).unwrap(),
    )
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Bounded diagnostic window"
)]
fn reacquisition_case(
    clock: Clock,
    requested: f32,
    forward: f32,
    heading: f32,
    input: Input,
) -> (f64, f64) {
    let mut car = initial();
    car.body.xz = heading;
    car.physics.txz = heading;
    car.physics.speed = requested;
    car.physics.scx = [-forward * crate::legacy_physics::sin(heading); 4];
    car.physics.scz = [forward * crate::legacy_physics::cos(heading); 4];
    car.physics.skid = 2;
    let mut random = PhysicsRandom::new(0);
    let mut integration = Integration::default();
    car.physics
        .scy
        .fill(MotionStep::new(clock.step(), &mut integration).gravity_source_rate(0.0, 7.0));
    let ticks = (clock.hz() / f64::from(LEGACY_UPDATES_PER_SECOND))
        .round()
        .max(1.0) as u32;
    for _ in 0..ticks {
        let events = contact_trace::capture_drive(|| {
            advance_motion(
                &mut car.physics,
                &mut car.body,
                input,
                TORNADO,
                &[tracker(0)],
                &mut random,
                &mut MotionStep::new(clock.step(), &mut integration),
            );
        });
        assert!(
            events
                .iter()
                .any(|e| matches!(e, DriveEvent::Grip { enabled: true }))
        );
        assert!(
            car.physics.mtouch && car.physics.wtouch,
            "reacquisition probe must retain full support"
        );
        assert_eq!(car.physics.pxy, 0.0);
        assert_eq!(car.physics.pzy, 0.0);
    }
    (
        f64::from(ticks) / clock.hz(),
        -mean(car.physics.scx) * f64::from(crate::legacy_physics::sin(heading))
            + mean(car.physics.scz) * f64::from(crate::legacy_physics::cos(heading)),
    )
}

#[test]
#[ignore = "isolates speed reconciliation from wheel-contact timing on continuously supported flat ground"]
fn report_continuous_support_reacquisition() {
    println!("REACQUISITION,mode,seconds,forward_wheel_speed");
    for clock in [
        Clock::Source,
        Clock::Baseline21,
        Clock::Experimental(21),
        Clock::Experimental(120),
        Clock::Experimental(240),
    ] {
        let (seconds, speed) = continuous_reacquisition(clock);
        println!("REACQUISITION,{},{seconds:.9},{speed:.9}", clock.name());
    }
}

#[test]
fn continuous_support_reacquisition_does_not_lose_most_grip_at_high_rate() {
    let (source_time, source_speed) = continuous_reacquisition(Clock::Source);
    for hz in [120, 240] {
        let (time, speed) = continuous_reacquisition(Clock::Experimental(hz));
        assert!(
            time >= source_time,
            "configured observation must include at least as much supported driving time"
        );
        // Allow one velocity unit for the source's integer target. The same
        // throttle and uninterrupted full support must not lose most of the
        // available grip merely because the first update is shorter.
        assert!(
            speed + 1.0 >= source_speed,
            "{hz} Hz: full support and throttle for {time:.6}s produced wheel speed {speed:.3}, versus source {source_speed:.3} after {source_time:.6}s; reconciliation discarded the remaining drive demand after the first short grip step"
        );
    }
}

#[test]
fn supported_reacquisition_handles_reverse_and_rotated_headings() {
    for heading in [0.0, 45.0, 90.0, 180.0, 270.0] {
        for (requested, wheel, bits) in [(230.0, 200.0, Input::UP), (-160.0, -130.0, Input::DOWN)] {
            let input = Input::from_bits(bits).unwrap();
            let (_, source) = reacquisition_case(Clock::Source, requested, wheel, heading, input);
            let quantum = f64::from(
                crate::legacy_physics::sin(heading).abs()
                    + crate::legacy_physics::cos(heading).abs(),
            );
            for hz in [60, 120, 240] {
                let (_, actual) =
                    reacquisition_case(Clock::Experimental(hz), requested, wheel, heading, input);
                assert!(
                    (actual - source).abs() <= quantum + 0.01,
                    "{hz} Hz heading={heading} requested={requested}: wheel speed {actual} versus source {source}"
                );
            }
        }
    }
}

fn handoff_definition(hz: u32) -> crate::definition::RaceDefinition {
    crate::definition::RaceDefinition::new(
        Track {
            trackers: vec![tracker(0)],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
}
fn handoff_start(definition: &crate::definition::RaceDefinition) -> Simulation {
    let mut sim = Simulation::from_definition(definition);
    let mut start = sim.snapshot();
    let c = &mut start.cars[0];
    c.body.x = 0.0;
    c.body.z = 0.0;
    c.physics.speed = 230.0;
    c.physics.scz = [200.0; 4];
    // Retain the constructor's stationary vertical rates for this mode.
    c.physics.mtouch = true;
    c.physics.wtouch = true;
    c.physics.skid = 2;
    sim.restore(&start);
    sim
}
fn pending_handoff(definition: &crate::definition::RaceDefinition) -> Simulation {
    let mut sim = handoff_start(definition);
    sim.step([Input::from_bits(Input::UP).unwrap()]);
    assert!(
        sim.snapshot().cars[0]
            .integration
            .drive_reconciliation
            .is_some()
    );
    sim
}

#[test]
fn pending_drive_handoff_is_hashed_and_restored_through_rollback() {
    for hz in [120, 240] {
        let definition = handoff_definition(hz);
        let mut reference = handoff_start(&definition);
        let mut replay = crate::rollback::SyncTest::new(handoff_start(&definition)).unwrap();
        for tick in 0..hz / 3 {
            let input = Input::from_bits(Input::UP).unwrap();
            reference.step([input]);
            replay.step([input]).unwrap();
            let checkpoint = reference.snapshot();
            assert_eq!(checkpoint, replay.snapshot());
            if tick == 0 {
                assert!(
                    checkpoint.cars[0]
                        .integration
                        .drive_reconciliation
                        .is_some()
                );
                let mut changed = checkpoint.clone();
                changed.cars[0].integration.drive_reconciliation = None;
                assert_ne!(checkpoint.digest(), changed.digest());
                changed.cars[0].integration.drive_reconciliation = checkpoint.cars[0]
                    .integration
                    .drive_reconciliation
                    .map(|remaining| remaining + 1.0);
                assert_ne!(checkpoint.digest(), changed.digest());
                let mut restored = Simulation::from_definition(&definition);
                restored.restore(&checkpoint);
                assert_eq!(restored.snapshot(), checkpoint);
            }
        }
        assert!(
            reference.snapshot().cars[0]
                .integration
                .drive_reconciliation
                .is_none()
        );
        assert!(replay.state.rollbacks > 0 && replay.state.replayed_frames > 0);
    }
}

#[test]
fn partial_contact_pauses_drive_handoff_and_airborne_or_repair_cancels_it() {
    let definition = handoff_definition(120);
    let mut sim = pending_handoff(&definition);
    let mut partial = sim.snapshot();
    let remaining = partial.cars[0].integration.drive_reconciliation;
    let c = &mut partial.cars[0];
    c.physics.mtouch = false;
    c.physics.wtouch = true;
    c.physics.pxy = 20.0;
    c.body.xy = 20.0;
    c.physics.scy = [0.0; 4];
    c.body.y = 250.0
        - (65.0 * crate::legacy_physics::sin(20.0)
            + c.body.geometry.grat as f32 * crate::legacy_physics::cos(20.0));
    sim.restore(&partial);
    sim.step([Input::NEUTRAL]);
    let after = sim.snapshot();
    assert!(after.cars[0].physics.wtouch && !after.cars[0].physics.mtouch);
    assert_eq!(
        after.cars[0].integration.drive_reconciliation, remaining,
        "unsupported traction must not consume or replenish the handoff"
    );
    let mut airborne = after;
    airborne.cars[0].body.y = -1000.0;
    airborne.cars[0].physics.mtouch = false;
    airborne.cars[0].physics.wtouch = false;
    sim.restore(&airborne);
    sim.step([Input::NEUTRAL]);
    assert!(!sim.snapshot().cars[0].physics.wtouch);
    assert!(
        sim.snapshot().cars[0]
            .integration
            .drive_reconciliation
            .is_none()
    );
    let c = &mut partial.cars[0];
    let pristine = c.body.polygons.clone();
    crate::legacy_physics::repair_vehicle(
        &mut c.physics,
        &mut c.body,
        &mut c.integration,
        &pristine,
    );
    assert!(c.integration.drive_reconciliation.is_none());
}
