//! Compare 120 Hz Garden driving changes through the first checkpoint.
use super::*;
use nfm_sim::{legacy_physics::WallContact, race::Snapshot};

const HZ: u32 = 120;
const DRIVER: usize = 6;

#[derive(Clone, Copy, Debug)]
enum Traffic {
    Stock,
    Staggered,
    Isolated,
}

impl Traffic {
    fn arrange(self, snapshot: &mut Snapshot) {
        for car in &mut snapshot.cars[1..DRIVER] {
            match self {
                Self::Stock => {}
                Self::Staggered => {
                    car.body.z += if car.id.0.is_multiple_of(2) {
                        800.0
                    } else {
                        -450.0
                    };
                }
                Self::Isolated => car.body.x = 100_000.0 + f32::from(car.id.0) * 10_000.0,
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Tuning {
    Default,
    RunUpCap,
    LandingExitCap,
    GroundHorizon(u16),
}

impl Tuning {
    fn profile(self) -> Profile {
        let mut profile = racing_ramp_profile(false);
        let drive = profile.controllers.iter_mut().find_map(|controller| {
            if let Controller::Drive(drive) = controller {
                Some(drive)
            } else {
                None
            }
        });
        let drive = drive.expect("racer drive profile");
        match self {
            Self::RunUpCap | Self::LandingExitCap => {
                drive.cruise_speed = 150;
                drive.corner_speed = 150;
            }
            Self::GroundHorizon(horizon) => drive.prediction.as_mut().unwrap().horizon_ms = horizon,
            Self::Default => {}
        }
        profile
    }

    fn cap_active(self, car: &CarSnapshot, launched: bool) -> bool {
        let supported = car.physics.wtouch || car.physics.mtouch;
        supported
            && match self {
                Self::RunUpCap => !launched && (7500.0..11800.0).contains(&car.body.z),
                Self::LandingExitCap => launched && (14000.0..19500.0).contains(&car.body.z),
                _ => false,
            }
    }
}

fn episode(traffic: Traffic, power: f32, seed: u64, tuning: Tuning) {
    let baseline = garden_definition(HZ, seed, DRIVER, Tuning::Default.profile());
    let adjusted = garden_definition(HZ, seed, DRIVER, tuning.profile());
    let mut start = garden_start(&baseline, DRIVER, power, 70).snapshot();
    traffic.arrange(&mut start);
    let initial_damage = start.cars[DRIVER].physics.hitmag;
    let mut cap_active = false;
    let mut sim = crate::traffic::restored(
        if matches!(tuning, Tuning::GroundHorizon(_)) {
            &adjusted
        } else {
            &baseline
        },
        start,
    );
    let mut launch = None;
    let mut support = None;
    let mut wall = None::<(u32, WallContact)>;
    let mut past_wall = None;
    let mut peak_damage = initial_damage;
    for tick in 1..=HZ * 30 {
        crate::traffic::advance(&mut sim);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[DRIVER];
        let capped = tuning.cap_active(car, launch.is_some());
        if capped != cap_active {
            // Swap compatible profiles only in this study. Keep complete
            // motion, progress and controller state through each boundary.
            sim = crate::traffic::restored(
                if capped { &adjusted } else { &baseline },
                snapshot.clone(),
            );
            cap_active = capped;
        }
        let grounded = car.physics.wtouch || car.physics.mtouch;
        if car.body.z >= 9500.0 && !grounded {
            launch.get_or_insert((
                tick,
                nfm_sim::world::velocity(car.physics.motion_velocity()),
            ));
        }
        if launch.is_some() && grounded {
            support.get_or_insert((tick, car.world_pose().position));
        }
        if let Some(contact) = car.wall_contact() {
            wall.get_or_insert((tick, contact));
        }
        if car.body.z >= 19030.0 {
            past_wall.get_or_insert((tick, car.world_pose().position));
        }
        peak_damage = peak_damage.max(car.physics.hitmag);
        let collected = car.progress.next_checkpoint > 0;
        let wasted = car.progress.eliminated_at.is_some();
        if collected || wasted || tick == HZ * 30 {
            println!(
                "GARDEN_TUNING traffic={traffic:?} power_start={power} seed={seed} tuning={tuning:?} launch={launch:?} support={support:?} wall={wall:?} pass={past_wall:?} end_tick={tick} collected={collected} wasted={wasted} peak_added_damage={} power={:.1}",
                peak_damage - initial_damage,
                car.physics.power,
            );
            break;
        }
    }
}

#[test]
#[ignore = "compare 120 Hz run-up speed and steering horizon across Garden traffic and power"]
fn report_garden_ai_tuning() {
    for traffic in [Traffic::Stock, Traffic::Staggered, Traffic::Isolated] {
        for power in [40.0, 55.0] {
            for tuning in [
                Tuning::Default,
                Tuning::RunUpCap,
                Tuning::GroundHorizon(600),
                Tuning::GroundHorizon(750),
                Tuning::GroundHorizon(900),
            ] {
                episode(traffic, power, 0, tuning);
            }
        }
    }
    episode(Traffic::Stock, 40.0, 0, Tuning::LandingExitCap);
    episode(Traffic::Stock, 40.0, 7, Tuning::RunUpCap);
}

#[test]
fn garden_racer_chooses_an_angled_power_jump_or_a_clean_overflight() {
    let bypass_definition = garden_definition(HZ, 0, DRIVER, racing_ramp_profile(false));
    let normal_definition = garden_definition(HZ, 0, DRIVER, Profile::advanced_racer());
    for (definition, power, damage, bypass) in [
        (&bypass_definition, 40.0, 70, true),
        (&bypass_definition, 55.0, 70, false),
        (&normal_definition, 98.0, 0, false),
    ] {
        let mut sim = garden_start(definition, DRIVER, power, damage);
        let start = sim.snapshot();
        let initial_damage = start.cars[DRIVER].physics.hitmag;
        let mut save = None;
        let mut crossed = false;
        let mut launched = false;
        let mut takeoff_side = None;
        let mut awarded = false;
        let mut previous_power = power;
        let mut finish = None;
        for _ in 0..HZ * 15 {
            crate::traffic::advance(&mut sim);
            let state = sim.snapshot();
            let car = &state.cars[DRIVER];
            assert!(
                !car.touching_wall() && car.progress.eliminated_at.is_none(),
                "wall or elimination at frame {} from {power} power",
                state.frame,
            );
            let supported = car.physics.wtouch || car.physics.mtouch;
            if !launched && car.body.z > 11_500.0 && !supported {
                launched = true;
                if bypass {
                    takeoff_side = Some(coast_past_garden_wall(&sim, car.id));
                }
            }
            awarded |= launched && car.physics.power > previous_power;
            previous_power = car.physics.power;
            if bypass && save.is_none() && car.body.z > 7000.0 {
                save = Some(state.clone());
            }
            if !crossed && car.body.z >= 19_030.0 {
                let [x, height, _] = car.world_pose().position;
                if bypass {
                    assert!(
                        x.abs() > 800.0 && takeoff_side == Some(x.signum()),
                        "bypass x={x} height={height} supported={supported} awarded={awarded}"
                    );
                } else {
                    assert!(!supported && x.abs() < 700.0 && height > 590.0);
                }
                crossed = true;
            }
            if car.progress.next_checkpoint > 0 {
                assert!(crossed && awarded);
                assert_eq!(car.physics.hitmag, initial_damage);
                finish = Some(state);
                break;
            }
        }
        let finish = finish.expect("collect the first Garden checkpoint");
        if bypass {
            let mut replay = crate::traffic::restored(definition, save.expect("save the run-up"));
            while replay.frame() < finish.frame {
                crate::traffic::advance(&mut replay);
            }
            assert_eq!(replay.snapshot(), finish);
        }
    }
}

#[test]
fn garden_crab_rechecks_the_straight_jump_before_the_crest() {
    const CRAB: usize = 3;
    let definition = garden_definition(HZ, 0, CRAB, Profile::advanced_racer());
    let mut sim = garden_start(&definition, CRAB, 98.0, 0);
    let mut saved = None;
    let mut takeoff_side = None;
    let mut crossed = false;
    let mut awarded = false;
    let mut previous_power = 98.0;
    let finish = (0..HZ * 15)
        .find_map(|_| {
            crate::traffic::advance(&mut sim);
            let state = sim.snapshot();
            let car = &state.cars[CRAB];
            assert!(!car.touching_wall() && car.progress.eliminated_at.is_none());
            assert_eq!(car.physics.hitmag, 0, "damage at tick {}", state.frame);
            if saved.is_none() && car.body.z > 4_500.0 {
                saved = Some(state.clone());
            }
            if takeoff_side.is_none()
                && car.body.z > 11_500.0
                && !car.physics.wtouch
                && !car.physics.mtouch
            {
                takeoff_side = Some(coast_past_garden_wall(&sim, car.id));
            }
            if !crossed && car.body.z >= 19_030.0 {
                assert!(car.body.x.abs() > 800.0 && takeoff_side == Some(car.body.x.signum()));
                crossed = true;
            }
            awarded |= takeoff_side.is_some() && car.physics.power > previous_power;
            previous_power = car.physics.power;
            (car.progress.next_checkpoint > 0).then_some(state)
        })
        .expect("collect the first Garden checkpoint");
    assert!(crossed && awarded);
    let mut replay =
        crate::traffic::restored(&definition, saved.expect("save the straight run-up"));
    while replay.frame() < finish.frame {
        crate::traffic::advance(&mut replay);
    }
    assert_eq!(replay.snapshot(), finish);
}

fn coast_past_garden_wall(
    sim: &nfm_sim::rollback::RollbackState,
    driver: nfm_sim::race::PlayerId,
) -> f32 {
    let mut motion = sim.simulation().forecast(driver).unwrap();
    for _ in 0..HZ * 4 {
        motion.step(Input::NEUTRAL);
        assert!(!motion.wall_contact(), "takeoff must coast past the wall");
        if motion.body().z >= 19_030.0 {
            let x = motion.body().x;
            assert!(x.abs() > 800.0, "takeoff coast crosses the wall at x={x}");
            return x.signum();
        }
    }
    panic!("takeoff coast did not reach the wall plane");
}
