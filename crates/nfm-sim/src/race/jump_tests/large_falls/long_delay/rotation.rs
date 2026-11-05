//! Joint body/contact timelines; thresholds describe episodes, not parity limits.
use super::*;
use contact_trace::{AlignmentSample, Sample};

const CASES: [(&str, f32, f32, f32, f32, &str); 4] = [
    (
        "near-flat",
        0.0,
        5.0,
        0.0,
        6.0,
        include_str!("../../../../../tests/fixtures/landing_near_flat_contrast_visual.csv"),
    ),
    (
        "steep",
        0.0,
        55.0,
        0.0,
        6.0,
        include_str!("../../../../../tests/fixtures/landing_steep_contrast_visual.csv"),
    ),
    (
        "uniform",
        20.0,
        65.0,
        0.0,
        75.0,
        include_str!("../../../../../tests/fixtures/landing_uniform_combined_visual.csv"),
    ),
    (
        "uneven",
        20.0,
        65.0,
        30.0,
        75.0,
        include_str!("../../../../../tests/fixtures/landing_long_rebound_visual.csv"),
    ),
];

pub(super) fn simulation(hz: u32, fixes: bool, experimental: bool, case: Case) -> Simulation {
    simulation_with_rotation(
        hz,
        fixes,
        experimental,
        crate::legacy_physics::LandingRotation::Compression,
        case,
    )
}
pub(super) fn simulation_with_rotation(
    hz: u32,
    fixes: bool,
    experimental: bool,
    landing_rotation: crate::legacy_physics::LandingRotation,
    case: Case,
) -> Simulation {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
    .with_java_bug_fixes(fixes)
    .with_experimental_scaling(experimental)
    .with_landing_rotation(landing_rotation);
    let mut sim = Simulation::from_definition(&definition);
    sim.restore(&seed(&sim.snapshot(), case));
    sim
}

pub(super) fn report() {
    for (name, roll, pitch, spread, gap, _) in CASES {
        for (mode, hz, source, fixes, experimental) in [
            ("source", 21, true, false, false),
            ("experimental21", 21, false, true, true),
            ("experimental60", 60, false, true, true),
            ("experimental120", 120, false, true, true),
            ("experimental240", 240, false, true, true),
            ("experimental21-unfixed", 21, false, false, true),
            ("experimental120-unfixed", 120, false, false, true),
            ("base120", 120, false, true, false),
        ] {
            let case = Case {
                mesh: false,
                roll,
                pitch,
                descent: 125.0,
                spread,
                buttons: 0,
                gap,
            };
            let mut sim = simulation(hz, fixes, experimental, case);
            let rate = if source { 1100.0 / 53.0 } else { f64::from(hz) };
            let mut csv = format!("{},visual_roll,visual_pitch\n", contact_trace::HEADER);
            let mut timeline = String::from(
                "tick,time_ms,roll,pitch,visual_roll,visual_pitch,height,vy0,vy1,vy2,vy3,contact,full,reflected_mask,compression_pitch,compression_roll,snap_pitch,snap_roll",
            );
            for axis in ["pitch", "roll"] {
                write!(timeline,",{axis}_pair_i,{axis}_pair_j,{axis}_free,{axis}_contact,{axis}_applied,{axis}_free_shortening,{axis}_combined_shortening").unwrap();
            }
            timeline.push('\n');
            write_row(&mut timeline, 0, rate, &sim.snapshot().cars[0], &[], &[]);
            for tick in 1..=hz * 2 {
                let mut phases = Vec::new();
                let alignment = contact_trace::capture_alignment(|| {
                    phases = contact_trace::capture(|| {
                        if source {
                            sim.world
                                .get_mut::<VehiclePhysics>(sim.entities[0])
                                .unwrap()
                                .power = 98.0;
                            sim.step_legacy_reference([Input::NEUTRAL]);
                        } else {
                            sim.step([Input::NEUTRAL]);
                        }
                        let state = sim.snapshot();
                        let c = &state.cars[0];
                        contact_trace::record(
                            "final",
                            &c.physics,
                            &c.body,
                            c.body.geometry.grat,
                            None,
                        );
                    });
                });
                write_row(
                    &mut timeline,
                    tick,
                    rate,
                    &sim.snapshot().cars[0],
                    &phases,
                    &alignment,
                );
                for sample in phases {
                    writeln!(
                        csv,
                        "{},{},{}",
                        sample.row(usize::try_from(tick).unwrap()),
                        sample.visual[0],
                        sample.visual[1]
                    )
                    .unwrap();
                }
            }
            fs::write(
                std::env::temp_dir().join(format!("nfm-long-rebound-{name}-{mode}.csv")),
                csv,
            )
            .unwrap();
            fs::write(
                std::env::temp_dir().join(format!("nfm-rotation-{name}-{mode}.csv")),
                timeline,
            )
            .unwrap();
        }
    }
}

fn write_row(
    csv: &mut String,
    tick: u32,
    rate: f64,
    car: &CarSnapshot,
    phases: &[Sample],
    alignment: &[AlignmentSample],
) {
    let phase = |stage| phases.iter().find(|s| s.stage == stage);
    let compression = phase("compressed").or_else(|| phase("aligned"));
    let projected = phase("projected");
    let before = phase("collision");
    let reflected = before.zip(projected).map_or(0, |(a, b)| {
        a.velocity
            .iter()
            .zip(b.velocity)
            .enumerate()
            .fold(0_u8, |mask, (k, (a, b))| {
                mask | (u8::from(*a > 0.0 && b < 0.0) << k)
            })
    });
    let mut row = vec![
        tick.to_string(),
        (f64::from(tick) * 1000.0 / rate).to_string(),
    ];
    row.extend(
        [
            car.physics.pxy,
            car.physics.pzy,
            car.body.xy,
            car.body.zy,
            250.0 - car.body.y,
        ]
        .into_iter()
        .chain(car.physics.scy)
        .map(|v| v.to_string()),
    );
    row.extend(
        [
            u8::from(car.physics.wtouch),
            u8::from(car.physics.mtouch),
            reflected,
        ]
        .map(|v| v.to_string()),
    );
    for axis in [1, 0] {
        row.push(
            compression
                .zip(projected)
                .map_or(0.0, |(a, b)| a.pose[axis] - b.pose[axis])
                .to_string(),
        );
    }
    for axis in [1, 0] {
        row.push(
            compression
                .map_or(0.0, |s| {
                    [car.physics.pxy, car.physics.pzy][axis] - s.pose[axis]
                })
                .to_string(),
        );
    }
    for axis in [0, 1] {
        let chosen = alignment.iter().filter(|a| a.axis == axis).fold(
            None,
            |best: Option<&AlignmentSample>, a| {
                if best.is_none_or(|b| a.applied.abs() > b.applied.abs()) {
                    Some(a)
                } else {
                    best
                }
            },
        );
        if let Some(a) = chosen {
            row.extend(a.pair.map(|k| k.to_string()));
            row.extend(
                [
                    a.free,
                    a.contact,
                    a.applied,
                    a.free_shortening,
                    a.combined_shortening,
                ]
                .map(|v| v.to_string()),
            );
        } else {
            row.extend([const { String::new() }; 7]);
        }
    }
    writeln!(csv, "{}", row.join(",")).unwrap();
}

#[test]
fn prompt_and_staggered_body_contact_timelines_match_native_java() {
    for (_, roll, pitch, spread, gap, fixture) in CASES {
        let case = Case {
            mesh: false,
            roll,
            pitch,
            descent: 125.0,
            spread,
            buttons: 0,
            gap,
        };
        let sim = simulation(21, false, false, case);
        assert_eq!(fixture.lines().count(), 22);
        assert_native_timeline(sim, fixture);
    }
}

fn assert_native_timeline(mut sim: Simulation, fixture: &str) -> Snapshot {
    for row in fixture.lines().skip(1) {
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .power = 98.0;
        sim.step_legacy_reference([Input::NEUTRAL]);
        let state = sim.snapshot();
        assert_native_row(&state, row);
    }
    sim.snapshot()
}

pub(super) fn assert_native_row(state: &Snapshot, row: &str) {
    let c = &state.cars[0];
    let expected = row
        .split(',')
        .skip(1)
        .map(|v| v.parse::<f32>().unwrap())
        .collect::<Vec<_>>();
    let actual = [c.physics.pxy, c.physics.pzy, c.body.xy, c.body.zy, c.body.y]
        .into_iter()
        .chain(c.physics.scy)
        .chain([
            f32::from(u8::from(c.physics.wtouch)),
            f32::from(u8::from(c.physics.mtouch)),
        ])
        .collect::<Vec<_>>();
    assert_eq!(expected.len(), actual.len());
    for (a, b) in actual.into_iter().zip(expected) {
        assert!((a - b).abs() < 0.002, "{row}: expected={b} actual={a}");
    }
}

#[test]
fn near_flat_four_wheel_snap_is_distinct_from_compression_rotation() {
    for source in [false, true] {
        let mut sim = simulation(
            if source { 21 } else { 120 },
            !source,
            !source,
            Case {
                mesh: false,
                roll: 0.0,
                pitch: 5.0,
                descent: 125.0,
                spread: 0.0,
                buttons: 0,
                gap: 6.0,
            },
        );
        let phases = contact_trace::capture(|| {
            if source {
                sim.step_legacy_reference([Input::NEUTRAL]);
            } else {
                sim.step([Input::NEUTRAL]);
            }
        });
        let compressed = phases
            .iter()
            .find(|s| s.stage == "compressed" || s.stage == "aligned")
            .unwrap();
        let projected = phases.iter().find(|s| s.stage == "projected").unwrap();
        let final_state = sim.snapshot();
        assert!(projected.velocity.iter().all(|v| *v < 0.0));
        assert_eq!(
            compressed.pose,
            [0.0, 5.0],
            "equal reflected rates suppress the pair response"
        );
        assert_eq!(
            [
                final_state.cars[0].physics.pxy,
                final_state.cars[0].physics.pzy
            ],
            [0.0, 0.0],
            "source four-contact snap runs after compression"
        );
        assert_eq!(
            [final_state.cars[0].body.xy, final_state.cars[0].body.zy],
            [0.0, 0.0],
            "the source snap resets the model too; it is not follower convergence"
        );
    }
}

#[test]
fn tiny_post_contact_rate_difference_reproduces_native_minimum_turn_drift() {
    for (spread, expected_pitch, fixture) in [
        (
            0.0,
            5.0,
            include_str!("../../../../../tests/fixtures/split_contact_equal_rotation.csv"),
        ),
        (
            0.011_413_574,
            13.0,
            include_str!("../../../../../tests/fixtures/split_contact_weak_rotation.csv"),
        ),
    ] {
        let case = Case {
            mesh: false,
            roll: 0.0,
            pitch: 5.0,
            descent: -28.176_224,
            spread,
            buttons: 0,
            gap: 20_000.0,
        };
        assert_eq!(fixture.lines().count(), 9);
        let final_state = assert_native_timeline(simulation(21, false, false, case), fixture);
        assert_eq!(final_state.cars[0].physics.pzy, expected_pitch);
        assert!(!final_state.cars[0].physics.wtouch);
    }
}
