//! Observe the distinction between stored source rates and interpolated motion.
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
#[ignore = "side-impact phase trace: stored source rate, interpolated derivative, actual centroid motion"]
fn report_side_impact_velocity_convention() {
    let path = std::env::temp_dir().join("nfm-gravity-contact.csv");
    let mut output = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(output,"mode,hz,tick,phase,stored_mean,curve_velocity_mean,point_centroid_y,body_y,roll,full,any,vy0,vy1,vy2,vy3").unwrap();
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
                    writeln!(output,"{},{hz},{tick},{},{mean:.9},{:.9},{:.9},{:.9},{:.9},{},{},{:.9},{:.9},{:.9},{:.9}",
                        if source {"source"} else {"experimental"},p.stage,mean+3.5,
                        p.points[1].iter().sum::<f32>()/4.0,p.origin[1],p.pose[0],
                        p.support[0],p.support[1],p.velocity[0],p.velocity[1],p.velocity[2],p.velocity[3]).unwrap();
                }
            }
        }
    }
    println!("{}", path.display());
}

#[test]
fn a_downward_arrival_with_a_negative_source_rate_still_receives_restitution() {
    use crate::legacy_physics::Tracker;
    for hz in [120, 240, 20, 21, 59] {
        for surface in [250, -250] {
            for start_rate in [-3.6, -2.0, 0.0, 80.0] {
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
                let timing = Step::at(hz).with_experimental_scaling(true);
                let incident = start_rate + 7.0 * timing.scale + 3.5;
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
                    let actual = raw + 3.5;
                    assert!(
                        actual < 0.0 && (actual - expected).abs() < 0.001,
                        "{hz} Hz plane={surface} rate={start_rate}: incoming motion rate={incident}, outgoing motion rate={actual}, expected={expected}; a negative stored rate must not hide an actual downward arrival"
                    );
                }
                let next_displacement =
                    expected * timing.scale + 7.0 * timing.scale * timing.scale / 2.0;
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
                    assert!(
                        !c.physics.wtouch
                            && actual < 0.0
                            && (actual - next_displacement).abs() < 0.02,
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
            assert_eq!(initial.cars[0].physics.motion_velocity(enabled), [0.0; 3]);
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
                    assert!(c.physics.motion_velocity(enabled)[1].abs() < 0.001);
                }
            }
        }
    }
}
