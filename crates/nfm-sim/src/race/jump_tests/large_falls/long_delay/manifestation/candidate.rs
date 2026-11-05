//! Qualify the optional mixed-pair geometric turn against unchanged compression.
use super::*;

#[test]
#[ignore = "candidate observations and motion alarms, not prescribed bounce outcomes"]
fn report_mixed_pair_turn_candidate() {
    let mut csv = String::from(
        "case,mode,candidate,contact,first_up,last_up,last_first_negative,reversals,first_mean,last_mean,peak_rise,end_roll,end_pitch,view_roll,view_pitch,max_roll_step,max_pitch_step\n",
    );
    for (name, case) in selected() {
        for mode in [MODES[0], MODES[3], MODES[4]] {
            for enabled in [false, true] {
                let mode = Mode {
                    rotation: if enabled {
                        LandingRotation::CompressionWithMotion
                    } else {
                        LandingRotation::Compression
                    },
                    ..mode
                };
                let mut previous: Option<(f32, f32)> = None;
                let mut max_roll = 0_f32;
                let mut max_pitch = 0_f32;
                let mut replay = || {
                    run_observed(case, mode, |_, car, _| {
                        if let Some((roll, pitch)) = previous {
                            max_roll = max_roll.max(
                                ((car.physics.pxy - roll + 180.0).rem_euclid(360.0) - 180.0).abs(),
                            );
                            max_pitch = max_pitch.max(
                                ((car.physics.pzy - pitch + 180.0).rem_euclid(360.0) - 180.0).abs(),
                            );
                        }
                        previous = Some((car.physics.pxy, car.physics.pzy));
                    })
                };
                let stats = replay();
                write!(csv, "{name},{},{enabled}", mode.name).unwrap();
                for v in stats.values() {
                    write!(csv, ",{v}").unwrap();
                }
                writeln!(csv, ",{max_roll},{max_pitch}").unwrap();
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-mixed-pair-turn-candidate.csv"),
        csv,
    )
    .unwrap();
}

mod motion {
    use crate as nfm_sim;
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/support/motion.rs"
    ));
}

#[test]
#[ignore = "full matched phase grid and shared motion alarms for the intentional candidate"]
fn report_mixed_pair_candidate_grid() {
    let mut csv = String::from(
        "roll,pitch,descent,spread,gap,mode,candidate,contact,first_up,last_up,last_first_negative,reversals,first_mean,last_mean,peak_rise,end_roll,end_pitch,view_roll,view_pitch,motion_alarm,max_roll_step,max_pitch_step\n",
    );
    for line in JAVA.lines().skip(1) {
        let (case, _) = row(line);
        for mode in [MODES[3], MODES[4]] {
            for enabled in [false, true] {
                let mode = Mode {
                    rotation: if enabled {
                        LandingRotation::CompressionWithMotion
                    } else {
                        LandingRotation::Compression
                    },
                    ..mode
                };
                let mut trace = motion::MotionTrace::new(mode.hz);
                let mut alarm = false;
                let mut previous: Option<(f32, f32)> = None;
                let (mut max_roll, mut max_pitch) = (0_f32, 0_f32);
                let mut replay = || {
                    run_snapshots(case, mode, |snapshot, _| {
                        let car = &snapshot.cars[0];
                        alarm |= trace.observe(snapshot, car, Input::NEUTRAL).is_err();
                        if let Some((roll, pitch)) = previous {
                            max_roll = max_roll.max(
                                ((car.physics.pxy - roll + 180.0).rem_euclid(360.0) - 180.0).abs(),
                            );
                            max_pitch = max_pitch.max(
                                ((car.physics.pzy - pitch + 180.0).rem_euclid(360.0) - 180.0).abs(),
                            );
                        }
                        previous = Some((car.physics.pxy, car.physics.pzy));
                    })
                };
                let stats = replay();
                write!(
                    csv,
                    "{},{},{},{},{},{},{enabled}",
                    case.roll, case.pitch, case.descent, case.spread, case.gap, mode.name
                )
                .unwrap();
                for v in stats.values() {
                    write!(csv, ",{v}").unwrap();
                }
                writeln!(csv, ",{alarm},{max_roll},{max_pitch}").unwrap();
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-mixed-pair-candidate-grid.csv"),
        csv,
    )
    .unwrap();
}

fn with_motion(mode: Mode) -> Mode {
    Mode {
        rotation: LandingRotation::CompressionWithMotion,
        ..mode
    }
}

#[test]
fn recorded_fast_landings_finish_the_initial_response_without_the_late_second_reversal() {
    for (name, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let baseline = run(case, MODES[4]);
        assert!(
            baseline.reversals > 1,
            "{name} must reproduce the split response"
        );
        let mode = with_motion(MODES[4]);
        let mut trace = motion::MotionTrace::new(mode.hz);
        let improved = run_snapshots(case, mode, |snapshot, _| {
            trace
                .observe(snapshot, &snapshot.cars[0], Input::NEUTRAL)
                .unwrap();
        });
        assert_eq!(improved.reversals, 1);
        assert!(improved.last_first_negative < baseline.last_first_negative);
        assert!(
            improved.peak_rise > 0.0,
            "resolving the delay must retain a real rise"
        );
        let mut sim = rotation::simulation_with_rotation(
            mode.hz,
            mode.fixes,
            mode.scaling,
            mode.rotation,
            case,
        );
        let mut impacts = 0;
        for _ in 0..mode.frames() {
            let phases = contact_trace::capture(|| advance(&mut sim, mode));
            let phase = |name| phases.iter().find(|s| s.stage == name).unwrap();
            let incoming = phase("collision");
            let projected = phase("projected");
            for k in 0..4 {
                if incoming.velocity[k] > 0.0 && projected.velocity[k] < 0.0 {
                    impacts += 1;
                    assert!(
                        incoming.points[1][k] > 245.0,
                        "only real source-band contact may reflect a channel"
                    );
                }
            }
            assert_eq!(
                projected.velocity,
                phase("reconstructed").velocity,
                "rotation/rebuild cannot add a hidden impulse"
            );
            contact_trace::assert_floor_repair(&phases);
        }
        assert!(impacts >= 4);
    }
}

#[test]
fn symmetric_flat_landings_retain_every_state_bit_at_low_and_high_rates() {
    for hz in [21, 120, 240] {
        for descent in [30.0, 125.0, 220.0] {
            for gap in [1.0, 75.0, 2000.0] {
                let case = Case {
                    mesh: false,
                    roll: 0.0,
                    pitch: 0.0,
                    descent,
                    spread: 0.0,
                    gap,
                    buttons: 0,
                };
                let mode = Mode { hz, ..MODES[4] };
                let collect = |mode| {
                    let mut digests = Vec::new();
                    run_snapshots(case, mode, |snapshot, _| digests.push(snapshot.digest()));
                    digests
                };
                assert_eq!(
                    collect(mode),
                    collect(with_motion(mode)),
                    "symmetric descent stays on the source response"
                );
            }
        }
    }
}

#[test]
#[ignore = "sideways/inverted and stronger falls qualify the optional response beyond one reproduction"]
fn report_mixed_pair_pose_matrix() {
    let mut csv = String::from(
        "roll,pitch,descent,gap,mode,candidate,reversals,last_first_negative,peak_rise,motion_alarm\n",
    );
    for (roll, pitch) in [
        (0.0, 0.0),
        (0.0, 55.0),
        (20.0, 65.0),
        (40.0, 25.0),
        (75.0, 0.0),
        (90.0, 20.0),
        (120.0, 30.0),
        (180.0, 0.0),
        (170.0, 80.0),
        (-30.0, 30.0),
    ] {
        for descent in [60.0, 125.0, 220.0] {
            for gap in [75.0, 2000.0] {
                let case = Case {
                    mesh: false,
                    roll,
                    pitch,
                    descent,
                    spread: 30.0,
                    gap,
                    buttons: 0,
                };
                for mode in [MODES[3], MODES[4]] {
                    for enabled in [false, true] {
                        let mode = if enabled { with_motion(mode) } else { mode };
                        let mut trace = motion::MotionTrace::new(mode.hz);
                        let mut alarm = false;
                        let stats = run_snapshots(case, mode, |snapshot, _| {
                            alarm |= trace
                                .observe(snapshot, &snapshot.cars[0], Input::NEUTRAL)
                                .is_err();
                        });
                        writeln!(
                            csv,
                            "{roll},{pitch},{descent},{gap},{},{enabled},{},{},{},{alarm}",
                            mode.name, stats.reversals, stats.last_first_negative, stats.peak_rise
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-mixed-pair-pose-matrix.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "physical trajectories for playtesting the optional motion rotation against compression"]
fn report_motion_landing_trajectories() {
    let mut csv = String::from(
        "case,mode,rotation,tick,time_ms,roll,pitch,view_roll,view_pitch,origin_y,centroid_y,v0,v1,v2,v3,contact,full\n",
    );
    for (name, case) in selected() {
        for mode in [MODES[3], MODES[4]] {
            for choice in [
                LandingRotation::Compression,
                LandingRotation::CompressionWithMotion,
            ] {
                let mode = Mode {
                    rotation: choice,
                    ..mode
                };
                run_snapshots(case, mode, |snapshot, center| {
                    write!(
                        csv,
                        "{name},{},{choice:?},{},{}",
                        mode.name,
                        snapshot.frame,
                        f64::from(snapshot.frame) * 1000.0 / mode.rate()
                    )
                    .unwrap();
                    for v in timeline_values(&snapshot.cars[0], center) {
                        write!(csv, ",{v}").unwrap();
                    }
                    writeln!(csv).unwrap();
                });
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-motion-landing-trajectories.csv"),
        csv,
    )
    .unwrap();
}

#[test]
fn restoring_an_unfinished_response_replays_every_state_bit() {
    for hz in [21, 120, 240] {
        let case = selected()
            .into_iter()
            .find(|(name, _)| *name == "high2000")
            .unwrap()
            .1;
        let mode = with_motion(Mode { hz, ..MODES[4] });
        let mut simulation =
            rotation::simulation_with_rotation(hz, mode.fixes, mode.scaling, mode.rotation, case);
        let mut checkpoint = None;
        let mut following = Vec::new();
        for _ in 0..mode.frames() {
            advance(&mut simulation, mode);
            let state = simulation.snapshot();
            if checkpoint.is_some() {
                following.push(state);
            } else if state.cars[0].integration.landing_pending != 0 {
                checkpoint = Some(state);
            }
        }
        let checkpoint = checkpoint.expect("must restore during a genuinely unfinished landing");
        simulation.restore(&checkpoint);
        for expected in following {
            advance(&mut simulation, mode);
            assert_eq!(simulation.snapshot(), expected);
        }
    }
}

#[test]
fn completed_response_leaves_later_free_flight_on_the_source_rotation_path() {
    let case = selected()
        .into_iter()
        .find(|(name, _)| *name == "high2000")
        .unwrap()
        .1;
    let mode = with_motion(MODES[4]);
    let mut sim =
        rotation::simulation_with_rotation(mode.hz, mode.fixes, mode.scaling, mode.rotation, case);
    let mut began = false;
    let checkpoint = loop {
        advance(&mut sim, mode);
        let snapshot = sim.snapshot();
        began |= snapshot.cars[0].integration.landing_pending != 0;
        if began
            && snapshot.cars[0].integration.landing_pending == 0
            && !snapshot.cars[0].physics.wtouch
        {
            break snapshot;
        }
        assert!(
            snapshot.frame < 150,
            "landing response must actually complete"
        );
    };
    let source_mode = Mode {
        rotation: LandingRotation::Compression,
        ..mode
    };
    let mut source = rotation::simulation_with_rotation(
        mode.hz,
        mode.fixes,
        mode.scaling,
        source_mode.rotation,
        case,
    );
    source.restore(&checkpoint);
    for _ in 0..30 {
        advance(&mut sim, mode);
        advance(&mut source, source_mode);
        assert!(!sim.snapshot().cars[0].physics.wtouch);
        assert_eq!(sim.snapshot(), source.snapshot());
    }
}
