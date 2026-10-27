//! Short, actual-simulation landings. Alarms identify motion defects, not Java
//! endpoints or matching trajectories at different simulation frequencies.
#[path = "support/motion.rs"]
mod motion;
use ggrs::{GameStateCell, GgrsRequest, InputStatus};
use motion::MotionTrace;
use nfm_content::Catalog;
use nfm_sim::rollback::RollbackState;
use nfm_sim::{
    car::CarDefinition,
    definition::RaceDefinition,
    input::Input,
    race::{CarSnapshot, LEGACY_UPDATES_PER_SECOND, Simulation, Snapshot, Track},
};
use std::{collections::BTreeMap, sync::Arc};

const MODELS: [&str; 4] = ["2000tornados", "lescrab", "nimi", "masheen"];
const RATES: [u32; 7] = [20, 21, 59, 60, 120, 144, 240];

fn load(simulation: Simulation, start: &Snapshot) -> RollbackState {
    let cell = GameStateCell::default();
    cell.save(
        i32::try_from(start.frame).unwrap(),
        Some(start.clone()),
        Some(u128::from(start.digest())),
    );
    let mut state = RollbackState::new(simulation);
    state
        .apply(vec![GgrsRequest::LoadGameState {
            cell,
            frame: i32::try_from(start.frame).unwrap(),
        }])
        .unwrap();
    state
}
fn advance(state: &mut RollbackState) {
    state
        .apply(vec![GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, InputStatus::Confirmed)],
        }])
        .unwrap();
}
fn flat_track() -> Track {
    let mut track = Track::default();
    track.trackers.clear();
    for checkpoint in &mut track.checkpoints {
        checkpoint.z += 1_000_000;
    }
    track
}

#[derive(Clone, Copy, Debug)]
struct Landing {
    experimental_scaling: bool,
    model: &'static str,
    hz: u32,
    pitch: f32,
    roll: f32,
    descent: f32,
    forward: f32,
}

// Independent f64 geometry observation. Inspect physical support probes, not
// the lagging body/render orientation. The active roof offset follows the
// source solver's capsized flag, including damage squash.
fn support_heights(car: &CarSnapshot, roof: i32) -> [f64; 4] {
    let (sr, cr) = f64::from(car.physics.pxy).to_radians().sin_cos();
    let (sp, cp) = f64::from(car.physics.pzy).to_radians().sin_cos();
    let height = if car.physics.capsized {
        roof + car.physics.squash
    } else {
        car.body.geometry.grat
    };
    std::array::from_fn(|k| {
        f64::from(car.body.y)
            + (f64::from(car.body.geometry.keyx[k]) * sr + f64::from(height) * cr) * cp
            - f64::from(car.body.geometry.keyz[k]) * sp
    })
}

impl std::fmt::Display for Landing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "car={} hz={} pitch={} roll={} descent={} forward={} seed=0 experimental_scaling={}",
            self.model,
            self.hz,
            self.pitch,
            self.roll,
            self.descent,
            self.forward,
            self.experimental_scaling
        )
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Place a bounded fixture from the independent f64 observer into the solver's f32 pose"
)]
fn run(car: &Arc<CarDefinition>, case: Landing) -> Result<(), (&'static str, String)> {
    let definition = RaceDefinition::new(flat_track(), vec![car.clone()], 0)
        .unwrap()
        .with_experimental_scaling(case.experimental_scaling)
        .with_tick_hz(case.hz)
        .unwrap();
    let simulation = Simulation::from_definition(&definition);
    let mut start = simulation.snapshot();
    let vehicle = &mut start.cars[0];
    vehicle.body.x = 0.0;
    vehicle.body.z = 0.0;
    vehicle.body.y = 0.0;
    vehicle.body.zy = case.pitch;
    vehicle.body.xy = case.roll;
    vehicle.physics.pzy = case.pitch;
    vehicle.physics.pxy = case.roll;
    vehicle.physics.capsized = case.pitch.to_radians().cos() * case.roll.to_radians().cos() < 0.0;
    vehicle.physics.scy = [case.descent; 4];
    vehicle.physics.scz = [case.forward; 4];
    vehicle.physics.speed = case.forward;
    vehicle.physics.mtouch = false;
    vehicle.physics.wtouch = false;
    let lowest = support_heights(vehicle, car.spec().flipy)
        .into_iter()
        .fold(f64::NEG_INFINITY, f64::max);
    // Twenty centimeters above first contact, not a long fall that obscures the
    // configured impact speed with many seconds of additional gravity.
    vehicle.body.y = (250.0 - 20.0 - lowest) as f32;
    // Install a controlled fixture through the public rollback boundary. The
    // simulation's internal ECS state remains private; every following request
    // still executes its ordinary race schedule.
    let mut simulation = load(simulation, &start);
    let mut trace = MotionTrace::new(case.hz);
    trace
        .observe(&start, &start.cars[0], Input::NEUTRAL)
        .unwrap();
    let mut contacted = false;
    for _ in 0..case.hz * 2 {
        advance(&mut simulation);
        let snapshot = simulation.snapshot();
        let vehicle = &snapshot.cars[0];
        trace
            .observe(&snapshot, vehicle, Input::NEUTRAL)
            .map_err(|e| ("motion", e))?;
        contacted |= vehicle.physics.wtouch;
        let penetration = support_heights(vehicle, car.spec().flipy)
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max)
            - 250.0;
        // Sub-millimeter allowance covers f32 pose/trig interpolation against
        // this independent f64 observer; model-space units are centimeters.
        if penetration > 0.1 {
            return Err((
                "penetration",
                format!(
                    "tick={} penetration_cm={penetration:.3}\n{trace}",
                    snapshot.frame
                ),
            ));
        }
    }
    if !contacted {
        return Err(("fixture", "the drop never reached its support".into()));
    }
    Ok(())
}

#[test]
fn neutral_landings_have_no_motion_or_penetration_alarms() {
    let catalog = Catalog::embedded();
    let mut alarms = BTreeMap::<_, (usize, String, String)>::new();
    let mut cases = 0;
    for model in MODELS {
        let car = catalog.car(model).unwrap();
        for hz in RATES {
            let poses = [0.0, -30.0, 30.0, -60.0, 60.0]
                .into_iter()
                .flat_map(|pitch| [0.0, -30.0, 30.0, -75.0, 75.0].map(move |roll| (pitch, roll)))
                .chain([
                    (0.0, 90.0),
                    (90.0, 0.0),
                    (0.0, 180.0),
                    (0.0, 135.0),
                    (20.0, 180.0),
                    (65.0, 75.0),
                ]);
            for (pitch, roll) in poses {
                for descent in [10.0, 40.0, 100.0] {
                    for forward in [0.0, 180.0] {
                        for experimental_scaling in [false, true] {
                            let case = Landing {
                                experimental_scaling,
                                model,
                                hz,
                                pitch,
                                roll,
                                descent,
                                forward,
                            };
                            cases += 1;
                            if let Err((kind, detail)) = run(&car, case) {
                                let entry = alarms.entry((experimental_scaling, kind)).or_insert((
                                    0,
                                    case.to_string(),
                                    detail,
                                ));
                                entry.0 += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    println!("Checked {cases} actual-simulation landings");
    assert!(
        alarms.is_empty(),
        "{cases} landing cases; counts and first reproducible case by alarm:\n{alarms:#?}"
    );
}

// Saved inputs from the first sweep; no expected Java endpoints are recorded.
#[test]
fn side_first_tornado_stays_above_ground_after_contact() {
    let case = Landing {
        experimental_scaling: false,
        model: "2000tornados",
        hz: 20,
        pitch: 0.0,
        roll: -30.0,
        descent: 10.0,
        forward: 0.0,
    };
    run(&Catalog::embedded().car(case.model).unwrap(), case).unwrap();
}

#[test]
fn timed_nimi_self_righting_is_not_labeled_a_contact_snap() {
    let case = Landing {
        experimental_scaling: false,
        model: "nimi",
        hz: 240,
        pitch: 0.0,
        roll: 90.0,
        descent: 10.0,
        forward: 0.0,
    };
    run(&Catalog::embedded().car(case.model).unwrap(), case).unwrap();
}

#[test]
#[expect(
    clippy::cast_precision_loss,
    reason = "The four built-in model heights fit exactly in f32"
)]
fn outgoing_rebounds_are_not_absorbed_for_different_car_geometry_and_grip() {
    let catalog = Catalog::embedded();
    for model in MODELS {
        let car = catalog.car(model).unwrap();
        for hz in RATES {
            let dt = f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(hz);
            for velocity in [-2.0_f32, -6.0, -12.0] {
                let expected = f64::from(velocity) + 7.0 * dt;
                if expected >= 0.0 {
                    continue;
                }
                for overlap in [0.1, 2.0, 5.0] {
                    let definition = RaceDefinition::new(flat_track(), vec![car.clone()], 0)
                        .unwrap()
                        .with_tick_hz(hz)
                        .unwrap();
                    let simulation = Simulation::from_definition(&definition);
                    let mut start = simulation.snapshot();
                    let vehicle = &mut start.cars[0];
                    vehicle.body.y = 250.0 - vehicle.body.geometry.grat as f32 + overlap;
                    vehicle.physics.scy = [velocity; 4];
                    vehicle.physics.mtouch = true;
                    vehicle.physics.wtouch = true;
                    let mut state = load(simulation, &start);
                    advance(&mut state);
                    let after = state.snapshot();
                    let car_state = &after.cars[0];
                    assert!(
                        !car_state.physics.wtouch,
                        "{model} {hz} Hz acquired support during outward motion"
                    );
                    assert!(
                        car_state
                            .physics
                            .scy
                            .into_iter()
                            .all(|v| (f64::from(v) - expected).abs() < 0.0001),
                        "{model} {hz} Hz absorbed rebound: {:?}",
                        car_state.physics.scy
                    );
                    let next = expected + 7.0 * dt;
                    if next < 0.0 {
                        advance(&mut state);
                        let after_probe = state.snapshot();
                        let center = |snapshot: &Snapshot| {
                            support_heights(&snapshot.cars[0], car.spec().flipy)
                                .into_iter()
                                .sum::<f64>()
                                / 4.0
                        };
                        let movement = center(&after_probe) - center(&after);
                        assert!(
                            movement < 0.0 && (movement - next * dt).abs() < 0.02,
                            "{model} {hz} Hz: actual outward motion {movement}, expected {}",
                            next * dt
                        );
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "diagnostic of the known contact-velocity/rigid-pose mismatch; not a parity target"]
#[expect(
    clippy::cast_precision_loss,
    reason = "The built-in model heights and fixture offset fit exactly in f32"
)]
fn report_corner_rebound_motion() {
    let catalog = Catalog::embedded();
    let mut contradictions = 0;
    let mut cases = 0;
    for model in MODELS {
        let car = catalog.car(model).unwrap();
        let geometry = car.geometry();
        for hz in [21, 120, 240] {
            for corner in 0..4 {
                let mut track = flat_track();
                track.trackers.push(nfm_sim::legacy_physics::Tracker {
                    x: geometry.keyx[corner],
                    y: -250,
                    z: geometry.keyz[corner],
                    radx: 10,
                    rady: 100,
                    radz: 10,
                    xy: 0,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                });
                let definition = RaceDefinition::new(track, vec![car.clone()], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                let simulation = Simulation::from_definition(&definition);
                let mut start = simulation.snapshot();
                let vehicle = &mut start.cars[0];
                vehicle.body.x = 0.0;
                vehicle.body.z = 0.0;
                vehicle.body.y = (-250 - geometry.grat - 6) as f32;
                vehicle.physics.scy = [40.0; 4];
                vehicle.physics.mtouch = false;
                vehicle.physics.wtouch = false;
                let mut impact = load(simulation, &start);
                let mut landed = false;
                for _ in 0..hz {
                    advance(&mut impact);
                    if impact.snapshot().cars[0].physics.wtouch {
                        landed = true;
                        break;
                    }
                }
                assert!(
                    landed,
                    "{model} {hz} Hz corner {corner} fixture missed its patch"
                );
                let rebound = impact.snapshot();
                let before = support_heights(&rebound.cars[0], car.spec().flipy)[corner];
                let free_definition = RaceDefinition::new(flat_track(), vec![car.clone()], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                let mut free = load(Simulation::from_definition(&free_definition), &rebound);
                advance(&mut free);
                let after = free.snapshot();
                let motion = support_heights(&after.cars[0], car.spec().flipy)[corner] - before;
                let stored_before = rebound.cars[0].physics.scy[corner];
                let stored_after = after.cars[0].physics.scy[corner];
                let contradictory = stored_before < 0.0 && stored_after < 0.0 && motion > 0.0;
                contradictions += usize::from(contradictory);
                cases += 1;
                println!(
                    "CORNER_PROBE car={model} hz={hz} corner={corner} stored={stored_before:.3}->{stored_after:.3} actual_dy={motion:.3} contradictory={contradictory}"
                );
            }
        }
    }
    println!("CORNER_SUMMARY contradictions={contradictions}/{cases}");
}
