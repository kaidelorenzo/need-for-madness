//! Naturally descending native falls with adjacent initial clearances.
use super::*;

fn case(gap: f32) -> Case {
    Case {
        mesh: false,
        roll: 40.0,
        pitch: 25.0,
        descent: 60.0,
        spread: 30.0,
        buttons: 0,
        gap,
    }
}

#[test]
fn adjacent_native_falls_match_java_through_the_late_channel_and_all_solver_phases() {
    for (gap, visual, phases) in [
        (
            96.0,
            include_str!("../../../../../tests/fixtures/landing_native_phase_gap96_visual.csv"),
            None,
        ),
        (
            101.0,
            include_str!("../../../../../tests/fixtures/landing_native_phase_gap101_visual.csv"),
            Some(include_str!(
                "../../../../../tests/fixtures/landing_native_phase_gap101_steps.csv"
            )),
        ),
        (
            102.0,
            include_str!("../../../../../tests/fixtures/landing_native_phase_gap102_visual.csv"),
            Some(include_str!(
                "../../../../../tests/fixtures/landing_native_phase_gap102_steps.csv"
            )),
        ),
    ] {
        let mut sim = rotation::simulation(21, false, false, case(gap));
        for row in visual.lines().skip(1) {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            sim.step_legacy_reference([Input::NEUTRAL]);
            rotation::assert_native_row(&sim.snapshot(), row);
        }
        if let Some(phases) = phases {
            contact_trace::assert_java_phases(
                phases,
                &trace_source_fall(
                    rotation::simulation(21, false, false, case(gap)),
                    Input::NEUTRAL,
                ),
            );
        }
    }
}

fn controls() -> [(&'static str, Case); 6] {
    [
        ("phase96", case(96.0)),
        ("phase101", case(101.0)),
        ("phase102", case(102.0)),
        (
            "original-combined",
            Case {
                mesh: false,
                roll: 20.0,
                pitch: 65.0,
                descent: 125.0,
                spread: 30.0,
                buttons: 0,
                gap: 75.0,
            },
        ),
        (
            "full-high-combined",
            Case {
                mesh: true,
                roll: 20.0,
                pitch: 65.0,
                descent: 125.0,
                spread: 30.0,
                buttons: 0,
                gap: 2000.0,
            },
        ),
        (
            "steep",
            Case {
                mesh: false,
                roll: 0.0,
                pitch: 55.0,
                descent: 125.0,
                spread: 0.0,
                buttons: 0,
                gap: 6.0,
            },
        ),
    ]
}

#[test]
#[ignore = "native phase sensitivity compared with configured rates and existing Java fixes"]
fn report_native_phase_rate_ablation() {
    let mut csv = String::from(
        "case,gap,mode,first_contact_ms,first_mean_up_ms,last_first_negative_ms,second_roll,second_pitch\n",
    );
    for (name, configuration) in controls() {
        let gap = configuration.gap;
        for (mode, hz, authored, fixes, experimental) in [
            ("source", 21, true, false, false),
            ("authored-fixed", 21, true, true, false),
            ("authored-modern", 21, true, true, true),
            ("21-fixed", 21, false, true, true),
            ("120-fixed", 120, false, true, true),
            ("21-unfixed", 21, false, false, true),
            ("120-unfixed", 120, false, false, true),
        ] {
            let mut sim = rotation::simulation(hz, fixes, experimental, configuration);
            let (mut contact, mut up, mut last) = (None, None, None);
            let mut seen = 0;
            let mut second = [0.0; 2];
            for tick in 1..=hz * 2 {
                // Same held power as the independent native movement oracle.
                sim.world
                    .get_mut::<VehiclePhysics>(sim.entities[0])
                    .unwrap()
                    .power = 98.0;
                if authored {
                    sim.step_with_timing(
                        &[Input::NEUTRAL],
                        crate::legacy_physics::Step::SOURCE
                            .with_java_bug_fixes(fixes)
                            .with_experimental_scaling(experimental),
                    );
                } else {
                    sim.step([Input::NEUTRAL]);
                }
                let state = sim.snapshot();
                let p = &state.cars[0].physics;
                if p.wtouch && contact.is_none() {
                    contact = Some(tick);
                }
                if p.scy.into_iter().sum::<f32>() < 0.0 && up.is_none() {
                    up = Some(tick);
                }
                for (k, v) in p.scy.into_iter().enumerate() {
                    if v < 0.0 {
                        seen |= 1 << k;
                    }
                }
                if seen == 15 && last.is_none() {
                    last = Some(tick);
                }
                if tick == 2 {
                    second = [p.pxy, p.pzy];
                }
            }
            let rate = if authored {
                1100.0 / 53.0
            } else {
                f64::from(hz)
            };
            let time = |tick: Option<u32>| {
                tick.map_or_else(String::new, |t| (f64::from(t) * 1000.0 / rate).to_string())
            };
            writeln!(
                csv,
                "{name},{gap},{mode},{},{},{},{},{}",
                time(contact),
                time(up),
                time(last),
                second[0],
                second[1]
            )
            .unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-native-phase-ablation.csv"),
        csv,
    )
    .unwrap();
}

#[test]
fn the_existing_origin_correction_alone_can_split_a_native_grouped_impact() {
    let mut native = rotation::simulation(21, false, false, case(102.0));
    let mut fixed = rotation::simulation(21, true, false, case(102.0));
    native.step_legacy_reference([Input::NEUTRAL]);
    fixed.step_with_timing(
        &[Input::NEUTRAL],
        crate::legacy_physics::Step::SOURCE.with_java_bug_fixes(true),
    );
    let native_start = native.snapshot();
    let fixed_start = fixed.snapshot();
    assert!(!native_start.cars[0].physics.wtouch);
    assert_eq!(native_start.cars[0].physics, fixed_start.cars[0].physics);
    let old = &native_start.cars[0].body;
    let new = &fixed_start.cars[0].body;
    assert_eq!([old.xy, old.zy], [new.xy, new.zy]);
    assert!(
        old.y - new.y >= 20.0,
        "the source inverse adds downward drift at this unchanged contact-free pose"
    );
    // Transplant ONLY the corrected origin into an otherwise unmodified source
    // continuation. Do not enable its contact-direction/floor fixes on tick two.
    let mut corrected_origin = native_start.clone();
    corrected_origin.cars[0].body.x = new.x;
    corrected_origin.cars[0].body.y = new.y;
    corrected_origin.cars[0].body.z = new.z;
    let mut counterfactual = rotation::simulation(21, false, false, case(102.0));
    counterfactual.restore(&corrected_origin);
    let trace_native = contact_trace::capture(|| native.step_legacy_reference([Input::NEUTRAL]));
    let trace_corrected =
        contact_trace::capture(|| counterfactual.step_legacy_reference([Input::NEUTRAL]));
    let incoming = |trace: &[contact_trace::Sample]| {
        trace
            .iter()
            .find(|s| s.stage == "collision")
            .unwrap()
            .velocity
    };
    let outgoing = |trace: &[contact_trace::Sample]| {
        trace
            .iter()
            .find(|s| s.stage == "projected")
            .unwrap()
            .velocity
    };
    assert_eq!(incoming(&trace_native), incoming(&trace_corrected));
    let a = outgoing(&trace_native);
    let b = outgoing(&trace_corrected);
    assert!(
        a[2] < 0.0 && a[3] < 0.0,
        "native extra descent groups both rear contacts"
    );
    assert!(
        b[2] > 0.0 && b[3] < 0.0,
        "origin correction alone separates those contacts"
    );
    assert!(a.into_iter().sum::<f32>() < 0.0);
    assert!(b.into_iter().sum::<f32>() > 0.0);
}
