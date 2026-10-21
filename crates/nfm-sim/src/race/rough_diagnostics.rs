//! Optional causal probes of the real movement solver. Interventions are test-only
//! exclusions, never proposed runtime rules or cross-rate acceptance thresholds.
mod cycle;
mod skin;
use super::*;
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
                            &[],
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
            let mut integration = Integration {
                rough_cooldown: 1000.0,
                ..Default::default()
            };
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
                    &[tracker(3)],
                    &[],
                    &mut rng,
                    &mut MotionStep::new(
                        Step {
                            scale: dt * LEGACY_UPDATES_PER_SECOND,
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
}
impl Feedback {
    fn sample(&mut self, c: &CarSnapshot, hz: u32) {
        let [vx, _, vz] = c.physics.wheel_velocity_sum().map(|v| f64::from(v / 4.0));
        self.speed += f64::from(c.physics.speed.abs()) / f64::from(hz);
        self.wheel_speed += vx.hypot(vz) / f64::from(hz);
        self.power += f64::from(c.physics.power) / f64::from(hz);
        self.height += f64::from((206.0 - c.body.y).max(0.0)).powi(2) / f64::from(hz);
    }
}
fn feedback(skid: u8, hz: u32, reset_enabled: bool, power_decay: bool) -> Feedback {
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
                .unwrap();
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
            let mut clock_probe = simulation
                .world
                .get::<IntegrationState>(entity)
                .unwrap()
                .0
                .clone();
            totals.bursts += MotionStep::new(Step::at(hz), &mut clock_probe).rough_bursts(eligible);
            simulation.step([Input::from_bits(Input::UP).unwrap()]);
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
        "ROUGH_FEEDBACK,skid,hz,reset_enabled,power_decay,mean_speed,mean_power,rms_height,reset_candidates,net_candidate_speed_loss,bursts,full_support_fraction,timer_grip_fraction,mean_horizontal_wheel_speed,travel_z_cm,partial_support_fraction"
    );
    for skid in [3, 4] {
        for hz in [20, 21, 59, 120, 144, 240] {
            for reset_enabled in [true, false] {
                for power_decay in [true, false] {
                    let m = feedback(skid, hz, reset_enabled, power_decay);
                    println!(
                        "ROUGH_FEEDBACK,{skid},{hz},{reset_enabled},{power_decay},{:.4},{:.4},{:.4},{},{:.4},{},{:.6},{:.6},{:.4},{:.4},{:.6}",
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
                        f64::from(m.partial_ticks) / f64::from(hz * 40)
                    );
                }
            }
        }
    }
}
