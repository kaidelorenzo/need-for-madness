//! Contact consumes the same physical velocity used by free flight.
use super::*;
use std::io::Write;

fn side_landing(hz: u32) -> Simulation {
    let car = Arc::new(
        CarDefinition::from_rad(
            include_str!("../../../../../assets/models/2000tornados.rad"),
            TORNADO,
        )
        .unwrap(),
    );
    let mut track = Track::default();
    track.trackers.clear();
    let definition = crate::definition::RaceDefinition::new(track, vec![car], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut state = sim.snapshot();
    let c = &mut state.cars[0];
    c.body.x = 0.0;
    c.body.z = 0.0;
    c.body.xy = -30.0;
    c.physics.pxy = -30.0;
    c.physics.scy = [100.0; 4];
    c.physics.mtouch = false;
    c.physics.wtouch = false;
    let lowest = c
        .body
        .geometry
        .keyx
        .into_iter()
        .map(|x| {
            x as f32 * crate::legacy_physics::sin(-30.0)
                + c.body.geometry.grat as f32 * crate::legacy_physics::cos(-30.0)
        })
        .fold(f32::NEG_INFINITY, f32::max);
    c.body.y = 250.0 - 20.0 - lowest;
    sim.restore(&state);
    sim
}

#[test]
#[ignore = "side-impact phase trace: physical velocity, geometry and actual centroid motion"]
fn report_side_impact_motion() {
    let path = std::env::temp_dir().join("nfm-gravity-contact.csv");
    let mut output = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(
        output,
        "mode,hz,tick,phase,mean_velocity,point_centroid_y,body_y,roll,full,any,vy0,vy1,vy2,vy3"
    )
    .unwrap();
    for hz in [21, 59, 120, 240] {
        for source in [false, true] {
            if source && hz != 21 {
                continue;
            }
            let mut sim = side_landing(hz);
            for tick in 1..=12 {
                let phases = contact_trace::capture(|| {
                    if source {
                        sim.step_legacy_reference([Input::NEUTRAL]);
                    } else {
                        sim.step([Input::NEUTRAL]);
                    }
                });
                for p in phases {
                    let mean = p.velocity.iter().sum::<f32>() / 4.0;
                    writeln!(output,"{},{hz},{tick},{},{mean:.9},{:.9},{:.9},{:.9},{},{},{:.9},{:.9},{:.9},{:.9}",
                        if source {"source"} else {"experimental"},p.stage,
                        p.points[1].iter().sum::<f32>()/4.0,p.origin[1],p.pose[0],
                        p.support[0],p.support[1],p.velocity[0],p.velocity[1],p.velocity[2],p.velocity[3]).unwrap();
                }
            }
        }
    }
    println!("{}", path.display());
}

#[test]
fn horizontal_impacts_preserve_restitution_and_predict_departure() {
    use crate::legacy_physics::Tracker;
    for hz in [120, 240, 20, 21, 59] {
        for surface in [250, -250] {
            for start_rate in [0.0, 6.0, 80.0] {
                let mut c = airborne([start_rate; 4]);
                c.body.y = surface as f32 - c.body.geometry.grat as f32;
                let tracker = Tracker {
                    x: 0,
                    y: surface,
                    z: 0,
                    radx: 1000,
                    rady: 100,
                    radz: 1000,
                    xy: 0,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                };
                let timing = Step::at(hz)
                    .with_experimental_scaling(true)
                    .with_java_bug_fixes(true);
                let incident = start_rate + 7.0 * timing.authored_dt;
                assert!(incident > 0.0);
                let mut integration = Integration::default();
                let mut random = PhysicsRandom::new(0);
                advance_motion(
                    &mut c.physics,
                    &mut c.body,
                    Input::NEUTRAL,
                    TORNADO,
                    std::slice::from_ref(&tracker),
                    &mut random,
                    &mut MotionStep::new(timing, &mut integration),
                );
                assert!(
                    c.physics.wtouch,
                    "{hz} Hz plane={surface} rate={start_rate}: downward trajectory must reach support"
                );
                let expected = -(TORNADO.bounce.max(1.1) - 1.0) * incident;
                for raw in c.physics.scy {
                    let actual = raw;
                    assert!(
                        actual < 0.0 && (actual - expected).abs() < 0.001,
                        "{hz} Hz plane={surface} rate={start_rate}: incoming motion rate={incident}, outgoing motion rate={actual}, expected={expected}"
                    );
                }
                let next_displacement = expected * timing.authored_dt
                    + 7.0 * timing.authored_dt * timing.authored_dt / 2.0;
                if next_displacement < 0.0 {
                    let before = c.body.y;
                    advance_motion(
                        &mut c.physics,
                        &mut c.body,
                        Input::NEUTRAL,
                        TORNADO,
                        std::slice::from_ref(&tracker),
                        &mut random,
                        &mut MotionStep::new(timing, &mut integration),
                    );
                    let actual = c.body.y - before;
                    let recaptured = next_displacement > -5.0;
                    let expected_travel = if recaptured { 0.0 } else { next_displacement };
                    assert!(
                        c.physics.wtouch == recaptured && (actual - expected_travel).abs() < 0.02,
                        "{hz} Hz plane={surface} rate={start_rate}: outward rebound moved {actual}, expected {next_displacement}"
                    );
                }
            }
        }
    }
}

#[test]
fn fresh_grid_starts_at_physical_rest_and_keeps_support_in_both_modes() {
    for enabled in [false, true] {
        for hz in [20, 21, 59, 120, 240] {
            let definition = crate::definition::RaceDefinition::new(
                Track::default(),
                vec![CarDefinition::tornado()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_experimental_scaling(enabled);
            let mut sim = Simulation::from_definition(&definition);
            let initial = sim.snapshot();
            assert_eq!(initial.cars[0].physics.motion_velocity(), [0.0; 3]);
            let mut restored = Simulation::from_definition(&definition);
            restored.restore(&initial);
            for tick in 0..hz {
                sim.step([Input::NEUTRAL]);
                restored.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                assert_eq!(state, restored.snapshot());
                let c = &state.cars[0];
                assert!(
                    c.physics.wtouch && (c.body.y - initial.cars[0].body.y).abs() < 0.001,
                    "{hz} Hz experimental={enabled} tick {tick}: stationary grid lost support"
                );
                if tick == 0 {
                    assert_eq!(sim.ai_observations()[0].velocity, [0.0; 3]);
                }
                if tick > 0 {
                    assert!(c.physics.motion_velocity()[1].abs() < 0.001);
                }
            }
        }
    }
}

#[test]
fn upward_flight_is_not_attracted_back_to_horizontal_support() {
    use crate::legacy_physics::Tracker;
    for hz in [20, 21, 59, 120, 240] {
        for surface in [250, -250] {
            for velocity in [-20.0, -80.0] {
                let mut c = airborne([velocity; 4]);
                c.body.y = surface as f32 - c.body.geometry.grat as f32;
                let start = c.body.y;
                let timing = Step::at(hz)
                    .with_experimental_scaling(true)
                    .with_java_bug_fixes(true);
                let tracker = Tracker {
                    x: 0,
                    y: surface,
                    z: 0,
                    radx: 1000,
                    rady: 100,
                    radz: 1000,
                    xy: 0,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                };
                advance_motion(
                    &mut c.physics,
                    &mut c.body,
                    Input::NEUTRAL,
                    TORNADO,
                    &[tracker],
                    &mut PhysicsRandom::new(0),
                    &mut MotionStep::new(timing, &mut Integration::default()),
                );
                let travel =
                    velocity * timing.authored_dt + 3.5 * timing.authored_dt * timing.authored_dt;
                let recaptured = travel > -5.0;
                assert_eq!(c.physics.wtouch, recaptured);
                assert!((c.body.y - start - if recaptured { 0.0 } else { travel }).abs() < 0.02);
                assert!(
                    c.physics
                        .scy
                        .iter()
                        .all(|v| (*v - (velocity + 7.0 * timing.authored_dt)).abs() < 0.001)
                );
            }
        }
    }
}

#[test]
fn a_level_drop_completes_flight_rebound_and_settling_with_replay_from_each_phase() {
    for hz in [20, 21, 59, 120, 240] {
        for velocity in [0.0, 80.0, 200.0] {
            let definition = crate::definition::RaceDefinition::new(
                Track::default(),
                vec![CarDefinition::tornado()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_experimental_scaling(true);
            let mut sim = Simulation::from_definition(&definition);
            let mut start = sim.snapshot();
            let c = &mut start.cars[0];
            c.body.y -= 150.0;
            c.physics.scy = [velocity; 4];
            c.physics.mtouch = false;
            c.physics.wtouch = false;
            sim.restore(&start);
            let h = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
            let mut checkpoints = vec![start];
            let (mut impacted, mut departed, mut apex) = (false, false, false);
            for _ in 0..hz * 3 {
                let before = sim.snapshot();
                sim.step([Input::NEUTRAL]);
                let after = sim.snapshot();
                let a = &before.cars[0];
                let b = &after.cars[0];
                if !b.physics.wtouch {
                    let expected_velocity = a.physics.scy[0] + 7.0 * h;
                    let expected_travel = a.physics.scy[0] * h + 3.5 * h * h;
                    assert!(
                        b.physics
                            .scy
                            .iter()
                            .all(|v| (*v - expected_velocity).abs() < 0.001),
                        "{hz} Hz initial={velocity}: free flight gained a non-gravity kick"
                    );
                    assert!(
                        (b.body.y - a.body.y - expected_travel).abs() < 0.02,
                        "{hz} Hz initial={velocity}: free travel disagrees with velocity"
                    );
                }
                if !impacted && b.physics.wtouch {
                    let incident = a.physics.scy[0] + 7.0 * h;
                    let outgoing = -(TORNADO.bounce - 1.0) * incident;
                    assert!(b.physics.scy.iter().all(|v| (*v - outgoing).abs() < 0.001));
                    impacted = true;
                    checkpoints.push(after.clone());
                }
                if impacted && !departed && !b.physics.wtouch && b.body.y < a.body.y {
                    departed = true;
                    checkpoints.push(after.clone());
                }
                if departed
                    && !apex
                    && !b.physics.wtouch
                    && a.physics.scy[0] < 0.0
                    && b.physics.scy[0] >= 0.0
                {
                    apex = true;
                    checkpoints.push(after.clone());
                }
            }
            let end = sim.snapshot();
            let c = &end.cars[0];
            assert!(
                impacted && (!departed || apex),
                "{hz} Hz initial={velocity}: missing drop phase"
            );
            assert!(c.physics.wtouch && c.physics.mtouch && (c.body.y - 206.0).abs() < 0.01);
            assert!(c.physics.scy.iter().all(|v| v.abs() < 0.001));
            checkpoints.push(end.clone());
            for checkpoint in checkpoints {
                let mut replay = Simulation::from_definition(&definition);
                replay.restore(&checkpoint);
                for _ in checkpoint.frame..end.frame {
                    replay.step([Input::NEUTRAL]);
                }
                assert_eq!(
                    replay.snapshot(),
                    end,
                    "{hz} Hz initial={velocity}: phase replay diverged"
                );
            }
        }
    }
}
