//! Optional causal probes of the real movement solver. Interventions are test-only
//! exclusions, never proposed runtime rules or cross-rate acceptance thresholds.
mod cycle;
mod scheduled;
mod skin;
mod traction;
use super::*;
use crate::legacy_physics::contact_trace::{self, DriveEvent};
use crate::legacy_physics::{
    Integration, MotionStep, PhysicsRandom, Step, TORNADO, advance_motion,
};

#[derive(Clone, Copy, Debug)]
enum Intervention {
    None,
    NoReconciliation,
    ConstantSpeed,
}
fn tracker(skid: u8) -> Tracker {
    Tracker {
        source_object: None,
        x: 0,
        y: 250,
        z: 0,
        radx: 100_000,
        rady: 0,
        radz: 100_000,
        xy: 0,
        zy: 0,
        skid,
        damage: 1,
        notwall: false,
    }
}
fn initial() -> CarSnapshot {
    let mut c = CarSnapshot::on_grid(
        &Track::default(),
        &CarDefinition::tornado(),
        PlayerId(0),
        PlayerCount::new(1).unwrap(),
    );
    c.body.x = 0.0;
    c.body.z = 0.0;
    c.physics.speed = 200.0;
    c.physics.scz = [200.0; 4];
    c.physics.mtouch = true;
    c.physics.wtouch = true;
    c
}
#[test]
#[ignore = "rough-road causal exclusions; alters initial state/reset behavior only inside this diagnostic"]
fn report_rough_road_mechanisms() {
    println!(
        "ROUGH_CAUSE,skid,hz,intervention,mean_speed,rms_height,reconciliation_candidates,full_support_fraction"
    );
    for skid in [3, 4] {
        for hz in [20, 21, 59, 120, 144, 240] {
            for intervention in [
                Intervention::None,
                Intervention::NoReconciliation,
                Intervention::ConstantSpeed,
            ] {
                let mut speed = 0.0_f64;
                let mut height = 0.0_f64;
                let mut resets = 0;
                let mut full = 0;
                for seed in 0..8 {
                    let mut c = initial();
                    let mut integration = Integration::default();
                    let mut rng = PhysicsRandom::new(seed);
                    for _ in 0..hz * 5 {
                        resets += u32::from(c.physics.mtouch && c.physics.skid == 2);
                        full += u32::from(c.physics.mtouch);
                        match intervention {
                            Intervention::None => {}
                            Intervention::NoReconciliation => {
                                if c.physics.mtouch && c.physics.skid == 2 {
                                    c.physics.skid = 0;
                                }
                            }
                            Intervention::ConstantSpeed => c.physics.speed = 200.0,
                        }
                        advance_motion(
                            &mut c.physics,
                            &mut c.body,
                            Input::from_bits(Input::UP).unwrap(),
                            TORNADO,
                            &[tracker(skid)],
                            &mut rng,
                            &mut MotionStep::new(Step::at(hz), &mut integration),
                        );
                        speed += f64::from(c.physics.speed.abs()) / f64::from(hz);
                        height += f64::from((206.0 - c.body.y).max(0.0)).powi(2) / f64::from(hz);
                    }
                }
                let support = f64::from(full) / f64::from(hz * 40);
                println!(
                    "ROUGH_CAUSE,{skid},{hz},{intervention:?},{:.4},{:.4},{resets},{support:.4}",
                    speed / 40.0,
                    (height / 40.0).sqrt()
                );
            }
        }
    }
}
#[test]
#[ignore = "short equal-state wheel-velocity perturbation trace; no subsequent random rough bursts"]
fn report_single_rough_kick() {
    println!(
        "KICK,case,hz,seconds,y,z,roll,pitch,speed,forward,vertical,full_support,wheel_support,reset_candidate"
    );
    for (name, kick) in [
        ("one", [-40.0, 0.0, 0.0, 0.0]),
        ("diagonal", [-40.0, 0.0, 0.0, -40.0]),
        ("all", [-40.0; 4]),
        ("all_airborne", [-40.0; 4]),
    ] {
        for hz in [20, 21, 59, 120, 144, 240] {
            let mut c = initial();
            c.physics.scy = kick;
            if name == "all_airborne" {
                c.physics.mtouch = false;
                c.physics.wtouch = false;
            }
            let mut integration = Integration::default();
            let mut rng = PhysicsRandom::new(0);
            let mut elapsed = 0.0_f32;
            // Exactly two source intervals: no final-sample time mismatch.
            let end = 2.0 / LEGACY_UPDATES_PER_SECOND;
            while elapsed < end {
                let dt = (1.0 / hz as f32).min(end - elapsed);
                let reset = c.physics.mtouch && c.physics.skid == 2;
                advance_motion(
                    &mut c.physics,
                    &mut c.body,
                    Input::from_bits(Input::UP).unwrap(),
                    TORNADO,
                    &[tracker(0)],
                    &mut rng,
                    &mut MotionStep::new(
                        Step {
                            authored_dt: dt * LEGACY_UPDATES_PER_SECOND,
                            ..Step::SOURCE
                        },
                        &mut integration,
                    ),
                );
                elapsed += dt;
                println!(
                    "KICK,{name},{hz},{elapsed:.8},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5},{},{},{reset}",
                    c.body.y,
                    c.body.z,
                    c.physics.pxy,
                    c.physics.pzy,
                    c.physics.speed,
                    c.physics.scz.iter().sum::<f32>() / 4.0,
                    c.physics.scy.iter().sum::<f32>() / 4.0,
                    c.physics.mtouch,
                    c.physics.wtouch
                );
            }
        }
    }
}

#[derive(Default)]
struct Feedback {
    speed: f64,
    wheel_speed: f64,
    power: f64,
    height: f64,
    travel: f64,
    candidates: u32,
    loss: f64,
    bursts: u32,
    support_ticks: u32,
    timer_grip_ticks: u32,
    partial_ticks: u32,
    applied_grip_ticks: u32,
    reconciliations: u32,
    reconciliation_loss: f64,
}
impl Feedback {
    fn observe_drive(&mut self, events: &[DriveEvent]) {
        for event in events {
            match *event {
                DriveEvent::Grip { enabled, .. } => self.applied_grip_ticks += u32::from(enabled),
                DriveEvent::Reconciliation {
                    before,
                    after,
                    complete,
                } => {
                    self.reconciliations += u32::from(complete);
                    self.reconciliation_loss += f64::from(before - after);
                }
            }
        }
    }
    fn sample(&mut self, c: &CarSnapshot, hz: u32) {
        let [vx, _, vz] = c.physics.wheel_velocity_sum().map(|v| f64::from(v / 4.0));
        self.speed += f64::from(c.physics.speed.abs()) / f64::from(hz);
        self.wheel_speed += vx.hypot(vz) / f64::from(hz);
        self.power += f64::from(c.physics.power) / f64::from(hz);
        self.height += f64::from((206.0 - c.body.y).max(0.0)).powi(2) / f64::from(hz);
    }
}
fn feedback(
    skid: u8,
    hz: u32,
    reset_enabled: bool,
    power_decay: bool,
    scheduled: bool,
) -> Feedback {
    let mut totals = Feedback::default();
    for seed in 0..8 {
        let mut track = Track {
            trackers: vec![tracker(skid)],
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
                .with_scheduled_roughness(scheduled);
        let mut simulation = Simulation::from_definition(&definition);
        let entity = simulation.entities[0];
        let starting_z = simulation.world.get::<VehicleBody>(entity).unwrap().z;
        for tick in 0..hz * 5 {
            let (reconcile, previous_speed, eligible, previous_pitch, previous_forward) = {
                let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
                if !power_decay {
                    physics.power = 98.0;
                }
                let reconcile = physics.mtouch && physics.skid == 2;
                totals.support_ticks += u32::from(physics.mtouch);
                totals.partial_ticks += u32::from(physics.wtouch && !physics.mtouch);
                totals.timer_grip_ticks += u32::from(physics.mtouch && physics.cntouch == 10);
                totals.candidates += u32::from(reconcile);
                if reconcile && !reset_enabled {
                    physics.skid = 0;
                }
                (
                    reconcile,
                    physics.speed,
                    physics.mtouch,
                    physics.pzy,
                    physics.scz.iter().sum::<f32>() / 4.0,
                )
            };
            totals.bursts += u32::from(eligible);
            let events = contact_trace::capture_drive(|| {
                simulation.step([Input::from_bits(Input::UP).unwrap()]);
            });
            totals.observe_drive(&events);
            let snapshot = simulation.snapshot();
            let c = &snapshot.cars[0];
            if reconcile
                && skid == 3
                && seed == 0
                && matches!(hz, 20 | 120)
                && reset_enabled
                && power_decay
            {
                println!(
                    "ROUGH_RESET,{hz},{:.6},{previous_speed:.6},{previous_pitch:.6},{previous_forward:.6},{:.6},{:.6}",
                    f64::from(tick) / f64::from(hz),
                    c.physics.speed,
                    c.physics.scz.iter().sum::<f32>() / 4.0
                );
            }
            if reconcile {
                totals.loss += f64::from(previous_speed - c.physics.speed);
            }
            totals.sample(c, hz);
        }
        totals.travel +=
            f64::from(simulation.world.get::<VehicleBody>(entity).unwrap().z - starting_z);
    }
    totals
}
#[test]
#[ignore = "full-simulation exclusions of speed reconciliation/power decay; not proposed behavior"]
fn report_rough_road_feedback() {
    println!(
        "ROUGH_FEEDBACK,skid,hz,reset_enabled,power_decay,mean_speed,mean_power,rms_height,reset_candidates,net_candidate_speed_loss,bursts,full_support_fraction,timer_grip_fraction,mean_horizontal_wheel_speed,travel_z_cm,partial_support_fraction,applied_grip_fraction,actual_reconciliations,actual_reconciliation_loss"
    );
    for skid in [3, 4] {
        for hz in [20, 21, 59, 120, 144, 240] {
            for reset_enabled in [true, false] {
                for power_decay in [true, false] {
                    let m = feedback(skid, hz, reset_enabled, power_decay, false);
                    println!(
                        "ROUGH_FEEDBACK,{skid},{hz},{reset_enabled},{power_decay},{:.4},{:.4},{:.4},{},{:.4},{},{:.6},{:.6},{:.4},{:.4},{:.6},{:.6},{},{:.6}",
                        m.speed / 40.0,
                        m.power / 40.0,
                        (m.height / 40.0).sqrt(),
                        m.candidates,
                        m.loss,
                        m.bursts,
                        f64::from(m.support_ticks) / f64::from(hz * 40),
                        f64::from(m.timer_grip_ticks) / f64::from(hz * 40),
                        m.wheel_speed / 40.0,
                        m.travel / 8.0,
                        f64::from(m.partial_ticks) / f64::from(hz * 40),
                        f64::from(m.applied_grip_ticks) / f64::from(hz * 40),
                        m.reconciliations,
                        m.reconciliation_loss
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "diagnostic: capsized recovery on an authored bumpy-road model"]
fn report_rough_ground_recovery() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    let object = crate::catalog::OBJECT_NAMES
        .iter()
        .position(|name| *name == "bumproad")
        .unwrap()
        + 10;
    let road = Track::parse_stage(&format!("set({object},0,0,0)\nchk(40,0,200000,0)"), |id| {
        let source = std::fs::read_to_string(
            root.join(format!("{}.rad", crate::catalog::OBJECT_NAMES[id - 10])),
        )
        .unwrap();
        Ok(Arc::new(
            crate::model::Model::parse_object(&source).unwrap(),
        ))
    })
    .unwrap();
    for hz in [21, 120] {
        for roll in [30.0, 60.0, 90.0, 135.0, 180.0] {
            for speed in [0.0, 50.0, 150.0] {
                let definition = crate::definition::RaceDefinition::new(
                    road.clone(),
                    vec![CarDefinition::tornado()],
                    0,
                )
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
                let mut sim = Simulation::from_definition(&definition);
                sim.world
                    .get_mut::<VehicleBody>(sim.entities[0])
                    .unwrap()
                    .xy = roll;
                {
                    let mut physics = sim
                        .world
                        .get_mut::<VehiclePhysics>(sim.entities[0])
                        .unwrap();
                    physics.pxy = roll;
                    physics.speed = speed;
                    physics.scz = [speed; 4];
                }
                let mut support = 0;
                let mut maximum = 0.0_f32;
                let mut settled = None;
                for tick in 0..hz * 5 {
                    sim.step([Input::NEUTRAL]);
                    let s = sim.snapshot();
                    support += u32::from(s.cars[0].physics.mtouch);
                    maximum = maximum.max(s.cars[0].integration.capsized_time);
                    if settled.is_none() && s.cars[0].physics.mtouch && !s.cars[0].physics.capsized
                    {
                        settled = Some(tick as f32 / hz as f32);
                    }
                }
                let s = sim.snapshot();
                println!(
                    "RECOVERY hz={hz} roll={roll} speed={speed} final_roll={:.2} pitch={:.2} support={support}/{} timer_max={maximum:.2} settled={settled:?} body_y={} scy={:?} wtouch={} capsized={}",
                    s.cars[0].physics.pxy,
                    s.cars[0].physics.pzy,
                    hz * 5,
                    s.cars[0].body.y,
                    s.cars[0].physics.scy,
                    s.cars[0].physics.wtouch,
                    s.cars[0].physics.capsized
                );
            }
        }
    }
}

#[test]
#[ignore = "A/B observation of scheduled whole roughness bursts; no endpoint targets"]
fn report_scheduled_roughness_comparison() {
    println!(
        "ROUGH_SCHEDULE,grade,hz,scheduled,mean_scalar_speed,mean_wheel_speed,rms_body_lift_cm,grip_fraction,completed_handoffs"
    );
    for grade in [3, 4] {
        for hz in [20, 21, 60, 120, 240] {
            for scheduled in [false, true] {
                let m = feedback(grade, hz, true, true, scheduled);
                println!(
                    "ROUGH_SCHEDULE,{grade},{hz},{scheduled},{:.6},{:.6},{:.6},{:.6},{}",
                    m.speed / 40.0,
                    m.wheel_speed / 40.0,
                    (m.height / 40.0).sqrt(),
                    f64::from(m.applied_grip_ticks) / f64::from(hz * 40),
                    m.reconciliations
                );
            }
        }
    }
}
