//! Short, actual-simulation landings. Alarms identify motion defects, not Java
//! endpoints or matching trajectories at different simulation frequencies.
#[path = "../../nfm-sim/tests/support/motion.rs"]
mod motion;
use ggrs::{GameStateCell, GgrsRequest, InputStatus};
use motion::MotionTrace;
use nfm_content::Catalog;
use nfm_sim::rollback::RollbackState;
use nfm_sim::{
    car::CarDefinition,
    definition::RaceDefinition,
    input::Input,
    race::{LEGACY_UPDATES_PER_SECOND, Simulation, Snapshot, Track},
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

#[allow(
    dead_code,
    reason = "The comparison matrix shares this geometry observer and uses its other helpers"
)]
#[path = "../../nfm-sim/tests/support/landing.rs"]
mod landing;
use landing::support_heights;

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
fn falling(car: &Arc<CarDefinition>, case: Landing) -> RollbackState {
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
    load(simulation, &start)
}

fn run(car: &Arc<CarDefinition>, case: Landing) -> Result<(), (&'static str, String)> {
    let mut simulation = falling(car, case);
    let start = simulation.snapshot();
    let mut trace = MotionTrace::new(case.hz);
    trace
        .observe(&start, &start.cars[0], Input::NEUTRAL)
        .unwrap();
    let mut contacted = false;
    let mut first_penetration = None;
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
        if penetration > 0.1 && first_penetration.is_none() {
            // Keep the geometry failure, but finish checking actual motion.
            // Early overlap must not conceal a later position/rotation glitch.
            first_penetration = Some(format!(
                "tick={} penetration_cm={penetration:.3}\n{trace}",
                snapshot.frame
            ));
        }
    }
    if !contacted {
        return Err(("fixture", "the drop never reached its support".into()));
    }
    if let Some(error) = first_penetration {
        return Err(("penetration", error));
    }
    Ok(())
}

fn check_neutral_landings(experimental_scaling: bool) {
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
    println!("Checked {cases} actual-simulation landings");
    assert!(
        alarms.is_empty(),
        "{cases} landing cases; counts and first reproducible case by alarm:\n{alarms:#?}"
    );
}

#[test]
fn neutral_landings_have_no_motion_or_penetration_alarms() {
    check_neutral_landings(false);
}

#[test]
fn experimental_neutral_landings_have_no_motion_or_penetration_alarms() {
    check_neutral_landings(true);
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
fn experimental_side_first_tornado_retains_floor_clearance_after_reconstruction() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for hz in RATES {
        for roll in [-30.0, 30.0, -75.0, 75.0] {
            let case = Landing {
                experimental_scaling: true,
                model: "2000tornados",
                hz,
                pitch: 0.0,
                roll,
                descent: 10.0,
                forward: 0.0,
            };
            run(&car, case).unwrap_or_else(|(kind, detail)| panic!("{case}: {kind}: {detail}"));
        }
    }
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
            let dt = f64::from(LEGACY_UPDATES_PER_SECOND / hz as f32);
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
                    // Existing overlap still needs geometric repair, even
                    // while moving away. Only a clear departing probe must
                    // avoid the speculative skin. Neither case gets an impulse.
                    let initial_height = f64::from(start.cars[0].body.y)
                        + f64::from(start.cars[0].body.geometry.grat);
                    let predicted_height =
                        initial_height + f64::from(velocity) * dt + 3.5 * dt * dt;
                    assert_eq!(
                        car_state.physics.wtouch,
                        predicted_height >= 250.0,
                        "{model} {hz} Hz: overlap repair and departing-skin release were conflated"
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
                        // The stored channel is an endpoint velocity. The
                        // declared constant-acceleration integrator subtracts
                        // half the gravity kick from endpoint-times-duration.
                        let expected_movement = next * dt - 3.5 * dt * dt;
                        assert!(
                            movement < 0.0 && (movement - expected_movement).abs() < 0.02,
                            "{model} {hz} Hz: actual outward motion {movement}, expected {expected_movement}"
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

#[test]
#[ignore = "bounded side-first contact trace; geometry, pose and wheel response"]
fn report_side_first_contact_reconstruction() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for hz in [20, 120, 240] {
        let case = Landing {
            experimental_scaling: true,
            model: "2000tornados",
            hz,
            pitch: 0.0,
            roll: -30.0,
            descent: 10.0,
            forward: 0.0,
        };
        let mut sim = falling(&car, case);
        let mut contact_frames = 0;
        for _ in 0..hz {
            let before = sim.snapshot();
            advance(&mut sim);
            let after = sim.snapshot();
            let a = &before.cars[0];
            let b = &after.cars[0];
            if b.physics.wtouch || contact_frames > 0 {
                println!(
                    "SIDE hz={hz} tick={} y={:.4}->{:.4} pitch={:.4}->{:.4} roll={:.4}->{:.4} support={}/{} heights={:?}->{:?} vy={:?}->{:?}",
                    after.frame,
                    a.body.y,
                    b.body.y,
                    a.physics.pzy,
                    b.physics.pzy,
                    a.physics.pxy,
                    b.physics.pxy,
                    b.physics.wtouch,
                    b.physics.mtouch,
                    support_heights(a, car.spec().flipy),
                    support_heights(b, car.spec().flipy),
                    a.physics.scy,
                    b.physics.scy
                );
                contact_frames += 1;
                if contact_frames == 5 {
                    break;
                }
            }
        }
    }
}

#[test]
fn experimental_partial_raised_support_does_not_become_an_infinite_floor() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for hz in RATES {
        let mut track = flat_track();
        track.trackers.push(nfm_sim::legacy_physics::Tracker {
            x: 80,
            y: -250,
            z: 0,
            radx: 20,
            rady: 1000,
            radz: 1000,
            xy: 0,
            zy: 0,
            skid: 0,
            damage: 1,
            notwall: false,
        });
        let definition = RaceDefinition::new(track, vec![car.clone()], 0)
            .unwrap()
            .with_experimental_scaling(true)
            .with_tick_hz(hz)
            .unwrap();
        let simulation = Simulation::from_definition(&definition);
        let mut start = simulation.snapshot();
        let vehicle = &mut start.cars[0];
        vehicle.body.x = 0.0;
        vehicle.body.z = 0.0;
        vehicle.body.y = -350.0;
        vehicle.body.xy = -30.0;
        vehicle.physics.pxy = -30.0;
        vehicle.physics.scy = [40.0; 4];
        vehicle.physics.mtouch = false;
        vehicle.physics.wtouch = false;
        let mut sim = load(simulation, &start);
        let mut before_impact = sim.snapshot();
        let impact = (0..hz)
            .find_map(|_| {
                before_impact = sim.snapshot();
                advance(&mut sim);
                let snapshot = sim.snapshot();
                snapshot.cars[0].physics.wtouch.then_some(snapshot)
            })
            .expect("raised patch must receive the higher side of the falling car");
        let vehicle = &impact.cars[0];
        let heights = support_heights(vehicle, car.spec().flipy);
        // Only the +x probes strike this finite patch. Reconstruction preserves
        // their corrected centroid, not an exact rigid-corner constraint. The
        // phase-level test checks projection and impulses before reconstruction.
        let before = &before_impact.cars[0];
        let h = f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(hz);
        let initial = support_heights(before, car.spec().flipy);
        let predicted = std::array::from_fn::<_, 4, _>(|k| {
            if k == 1 || k == 3 {
                -250.0
            } else {
                initial[k] + (f64::from(before.physics.scy[k]) + 3.5 * h) * h
            }
        });
        let mean = |values: [f64; 4]| values.into_iter().sum::<f64>() / 4.0;
        assert!(
            (mean(heights) - mean(predicted)).abs() < 0.002,
            "{hz} Hz: partial patch moved the corrected centroid: {heights:?} vs {predicted:?}"
        );
        assert!(
            heights[0] > -249.9 && heights[2] > -249.9,
            "{hz} Hz: {heights:?}"
        );
        assert!(vehicle.physics.scy[1] < 0.0 && vehicle.physics.scy[3] < 0.0);
        assert!(vehicle.physics.scy[0] > 0.0 && vehicle.physics.scy[2] > 0.0);
        assert!(!vehicle.physics.mtouch);
    }
}

#[test]
fn experimental_side_landing_retains_outward_momentum_and_rising_centroid() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for hz in RATES {
        let case = Landing {
            experimental_scaling: true,
            model: "2000tornados",
            hz,
            pitch: 0.0,
            roll: -30.0,
            descent: 100.0,
            forward: 0.0,
        };
        let mut sim = falling(&car, case);
        let mut impacted = false;
        let mut rising_while_outward = false;
        let mut released = false;
        for _ in 0..hz {
            let before = sim.snapshot();
            advance(&mut sim);
            let after = sim.snapshot();
            let vehicle = &after.cars[0];
            if !impacted && vehicle.physics.wtouch {
                assert!(vehicle.physics.scy.iter().any(|v| *v < 0.0));
                // The first, partial side impact must retain a tilted pose;
                // position correction must not replace it with flat alignment.
                assert!(!vehicle.physics.mtouch);
                assert!(vehicle.physics.pxy.to_radians().sin().abs() > 0.1);
                impacted = true;
            }
            if impacted && !vehicle.physics.wtouch {
                released |= vehicle.body.y < before.cars[0].body.y;
            }
            if impacted {
                let centroid = |vehicle| {
                    support_heights(vehicle, car.spec().flipy)
                        .into_iter()
                        .sum::<f64>()
                        / 4.0
                };
                rising_while_outward |= centroid(vehicle) < centroid(&before.cars[0])
                    && vehicle.physics.scy.into_iter().sum::<f32>() < 0.0;
            }
        }
        assert!(
            impacted && rising_while_outward,
            "{hz} Hz side landing has no physical rise with outward momentum"
        );
        // A staggered rebound can keep one side in contact. Record complete
        // release separately; it is not a prerequisite for physical ascent.
        println!(
            "SIDE_REBOUND hz={hz} rising_while_outward={rising_while_outward} fully_released={released}"
        );
    }
}

#[test]
fn experimental_side_landing_projection_replays_through_ggrs() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for hz in [20, 21, 120, 240] {
        let case = Landing {
            experimental_scaling: true,
            model: "2000tornados",
            hz,
            pitch: 0.0,
            roll: -30.0,
            descent: 10.0,
            forward: 0.0,
        };
        let mut sim = falling(&car, case);
        let cell = GameStateCell::default();
        sim.apply(vec![GgrsRequest::SaveGameState {
            cell: cell.clone(),
            frame: 0,
        }])
        .unwrap();
        let expected: Vec<_> = (0..hz)
            .map(|_| {
                advance(&mut sim);
                sim.snapshot()
            })
            .collect();
        sim.apply(vec![GgrsRequest::LoadGameState { cell, frame: 0 }])
            .unwrap();
        for snapshot in expected {
            advance(&mut sim);
            assert_eq!(sim.snapshot(), snapshot, "{hz} Hz side-contact rollback");
        }
    }
}
