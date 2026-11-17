//! Attribute motion to the initial reflections and subsequent rebound separately.
//! Observation boundaries do not introduce any runtime contact/landing rules.
use super::*;
mod continuation;
mod history;
mod patch;
mod rebuild_progress;
mod residual;
mod simple_stretch;
mod translation_gate;

#[derive(Clone, Copy)]
struct Observation {
    tick: u32,
    physical: [f64; 2],
    visual: [f64; 2],
    velocity: [f32; 4],
    center: f32,
    contact: bool,
    /// Difference between selected stretch and compression candidates at this
    /// same angular-operator input. This is not an impulse or an energy budget.
    extra: [f64; 2],
}

fn difference(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Travel {
    physical: [f64; 2],
    visual: [f64; 2],
    extra: [f64; 2],
}
impl Travel {
    fn add(&mut self, before: Observation, after: Observation) {
        for axis in 0..2 {
            self.physical[axis] += difference(before.physical[axis], after.physical[axis]).abs();
            self.visual[axis] += difference(before.visual[axis], after.visual[axis]).abs();
            self.extra[axis] += after.extra[axis].abs();
        }
    }
}

struct Summary {
    first: usize,
    last: usize,
    first_reflections: [usize; 4],
    fully_rising: Option<usize>,
    returned: Option<usize>,
    before_contact: Travel,
    before_last: Travel,
    last_step: Travel,
    after_last: Travel,
    airborne_inner: Travel,
    window: Travel,
    window_steps: usize,
}
fn summarize(samples: &[Observation], window_steps: usize) -> Summary {
    let first = samples.iter().position(|s| s.contact).unwrap();
    let first_reflections =
        std::array::from_fn(|k| samples.iter().position(|s| s.velocity[k] < 0.0).unwrap());
    let last = *first_reflections.iter().max().unwrap();
    let fully_rising = samples
        .iter()
        .position(|s| s.velocity.into_iter().all(|v| v < 0.0));
    // Continuing contact flags immediately after the last reflection are not
    // automatically a second landing. Require an unsupported sample first.
    let mut detached = false;
    let returned = ((last + 1)..samples.len()).find(|i| {
        let contact = samples[*i].contact;
        if !contact {
            detached = true;
        }
        detached && contact
    });
    let end = returned.unwrap_or(samples.len());
    let mut result = Summary {
        first,
        last,
        first_reflections,
        fully_rising,
        returned,
        before_contact: Travel::default(),
        before_last: Travel::default(),
        last_step: Travel::default(),
        after_last: Travel::default(),
        airborne_inner: Travel::default(),
        window: Travel::default(),
        window_steps: 0,
    };
    for i in 1..first {
        result.before_contact.add(samples[i - 1], samples[i]);
    }
    for i in first..end {
        assert!(
            i > 0,
            "these initially falling fixtures start before first contact"
        );
        let before = samples[i - 1];
        let after = samples[i];
        match i.cmp(&last) {
            std::cmp::Ordering::Less => result.before_last.add(before, after),
            std::cmp::Ordering::Equal => result.last_step.add(before, after),
            std::cmp::Ordering::Greater => {
                result.after_last.add(before, after);
                if !before.contact && !after.contact {
                    result.airborne_inner.add(before, after);
                }
                if i <= last + window_steps {
                    result.window.add(before, after);
                    result.window_steps += 1;
                }
            }
        }
    }
    result
}

fn selected_delta(samples: &[contact_trace::AlignmentSample]) -> [f64; 2] {
    let strongest = |a: f64, b: f64| if b.abs() > a.abs() { b } else { a };
    // Trace axes are pitch,roll; observations are roll,pitch. Preserve the
    // source's first-pair tie rule, including opposite-sign equal candidates.
    std::array::from_fn(|out| {
        let pairs: Vec<_> = samples.iter().filter(|p| p.axis == 1 - out).collect();
        // Equal-channel pairs return zero before tracing; keep their implicit
        // zero candidates in the same first-pair arbitration.
        assert!(pairs.len() <= 2);
        let actual = pairs.iter().fold(0.0, |v, p| strongest(v, p.applied));
        let source = pairs
            .iter()
            .fold(0.0, |v, p| strongest(v, p.applied - p.stretch));
        actual - source
    })
}

fn observation(state: &Snapshot, extra: [f64; 2]) -> Observation {
    let car = &state.cars[0];
    Observation {
        tick: state.frame,
        physical: [f64::from(car.physics.pxy), f64::from(car.physics.pzy)],
        visual: [f64::from(car.body.xy), f64::from(car.body.zy)],
        velocity: car.physics.scy,
        center: centroid(car),
        contact: car.physics.wtouch,
        extra,
    }
}
fn rust_samples(case: Case, mode: Mode) -> (Vec<Observation>, Vec<Snapshot>) {
    let sim =
        rotation::simulation_with_rotation(mode.hz, mode.fixes, mode.scaling, mode.rotation, case);
    collect_samples(sim, mode)
}
fn collect_samples(mut sim: Simulation, mode: Mode) -> (Vec<Observation>, Vec<Snapshot>) {
    let mut samples = vec![observation(&sim.snapshot(), [0.0; 2])];
    let mut states = vec![sim.snapshot()];
    for _ in sim.snapshot().frame..mode.frames() {
        let angles = contact_trace::capture_alignment(|| advance(&mut sim, mode));
        states.push(sim.snapshot());
        samples.push(observation(states.last().unwrap(), selected_delta(&angles)));
    }
    (samples, states)
}
fn java_samples(name: &str) -> Vec<Observation> {
    include_str!("../../../../../../tests/fixtures/landing_manifestation_timelines.csv")
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<_> = line.split(',').collect();
            if cols[0] != name {
                return None;
            }
            let number = |i: usize| cols[i].parse::<f32>().unwrap();
            Some(Observation {
                tick: cols[1].parse().unwrap(),
                physical: [f64::from(number(2)), f64::from(number(3))],
                visual: [f64::from(number(4)), f64::from(number(5))],
                velocity: std::array::from_fn(|k| number(8 + k)),
                center: number(7),
                contact: cols[12] == "1",
                extra: [0.0; 2],
            })
        })
        .collect()
}
fn window_steps(mode: Mode) -> usize {
    // Nearest whole number of ticks to two Java updates (96.36 ms).
    // Actual observed duration is reported; there is no sub-tick interpolation.
    if mode.authored {
        2
    } else {
        usize::try_from((106 * mode.hz + 550) / 1100)
            .unwrap()
            .max(1)
    }
}

#[test]
#[ignore = "separate initial-reflection rotation from post-reflection motion using independent Java timelines"]
fn report_rebound_phase_rotation() {
    let mut csv = String::from(
        "case,mode,first_ms,last_ms,all_up_ms,return_ms,phase,steps,roll,pitch,view_roll,view_pitch,extra_roll,extra_pitch,last_roll,last_pitch,last_v0,last_v1,last_v2,last_v3,approach_roll,approach_pitch\n",
    );
    let mut timeline = String::from(
        "case,mode,tick,time_ms,roll,pitch,view_roll,view_pitch,v0,v1,v2,v3,center,contact,extra_roll,extra_pitch\n",
    );
    for (name, case) in selected() {
        let mut choices = vec![("java", MODES[0], java_samples(name))];
        for base in [MODES[3], MODES[4]] {
            for enabled in [false, true] {
                let mode = Mode {
                    rotation: if enabled {
                        WheelRotation::CompressionWithStretch
                    } else {
                        WheelRotation::Compression
                    },
                    ..base
                };
                let label = match (base.hz, enabled) {
                    (21, false) => "21-compression",
                    (21, true) => "21-stretch",
                    (120, false) => "120-compression",
                    (120, true) => "120-stretch",
                    _ => unreachable!(),
                };
                choices.push((label, mode, rust_samples(case, mode).0));
            }
        }
        for base in [MODES[3], MODES[4]] {
            let (source, states) = rust_samples(case, base);
            let first = source.iter().position(|s| s.contact).unwrap();
            let start = &states[first - 1];
            assert!(start.cars[0].physics.scy.into_iter().all(|v| v > 0.0));
            let mode = Mode {
                rotation: WheelRotation::CompressionWithStretch,
                ..base
            };
            let mut sim = rotation::simulation_with_rotation(
                mode.hz,
                mode.fixes,
                mode.scaling,
                mode.rotation,
                case,
            );
            sim.restore(start);
            assert_eq!(sim.snapshot(), *start);
            let label = if mode.hz == 21 {
                "21-stretch-matched"
            } else {
                "120-stretch-matched"
            };
            choices.push((label, mode, collect_samples(sim, mode).0));
        }
        for (label, mode, samples) in choices {
            write_comparison(&mut csv, &mut timeline, name, label, mode, &samples);
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-rebound-phase-rotation.csv"),
        csv,
    )
    .unwrap();
    fs::write(
        std::env::temp_dir().join("nfm-rebound-phase-timeline.csv"),
        timeline,
    )
    .unwrap();
}

fn write_comparison(
    csv: &mut String,
    timeline: &mut String,
    name: &str,
    label: &str,
    mode: Mode,
    samples: &[Observation],
) {
    let s = summarize(samples, window_steps(mode));
    let ms = |i: usize| f64::from(samples[i].tick) / mode.rate() * 1000.0;
    let optional_ms = |i: Option<usize>| i.map_or(String::new(), |i| ms(i).to_string());
    let end = s.returned.unwrap_or(samples.len());
    let last = samples[s.last];
    let phases = [
        ("pre-contact", s.first - 1, s.before_contact),
        ("before-last", s.last - s.first, s.before_last),
        ("last-step", 1, s.last_step),
        ("after-last", end - s.last - 1, s.after_last),
        (
            "airborne-inner",
            (s.last + 1..end)
                .filter(|i| !samples[i - 1].contact && !samples[*i].contact)
                .count(),
            s.airborne_inner,
        ),
        ("two-source-updates", s.window_steps, s.window),
    ];
    for (phase, steps, t) in phases {
        writeln!(
            csv,
            "{name},{label},{},{},{},{},{phase},{steps},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            ms(s.first),
            ms(s.last),
            optional_ms(s.fully_rising),
            optional_ms(s.returned),
            t.physical[0],
            t.physical[1],
            t.visual[0],
            t.visual[1],
            t.extra[0],
            t.extra[1],
            last.physical[0],
            last.physical[1],
            last.velocity[0],
            last.velocity[1],
            last.velocity[2],
            last.velocity[3],
            samples[s.first - 1].physical[0],
            samples[s.first - 1].physical[1]
        )
        .unwrap();
    }
    println!(
        "REBOUND_PHASE case={name} mode={label} last_ms={:.2} first_reflections={:?} last_pose={:?} before={:?} last={:?} after={:?} window={:?} window_ms={:.2}",
        ms(s.last),
        s.first_reflections,
        last.physical,
        s.before_last.physical,
        s.last_step.physical,
        s.after_last.physical,
        s.window.physical,
        f64::from(u32::try_from(s.window_steps).unwrap()) / mode.rate() * 1000.0
    );
    for sample in samples {
        writeln!(
            timeline,
            "{name},{label},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            sample.tick,
            f64::from(sample.tick) / mode.rate() * 1000.0,
            sample.physical[0],
            sample.physical[1],
            sample.visual[0],
            sample.visual[1],
            sample.velocity[0],
            sample.velocity[1],
            sample.velocity[2],
            sample.velocity[3],
            sample.center,
            u8::from(sample.contact),
            sample.extra[0],
            sample.extra[1]
        )
        .unwrap();
    }
}

#[test]
fn phase_observer_does_not_confuse_first_reflections_with_simultaneous_rising() {
    let make = |tick, velocity, contact| Observation {
        tick,
        physical: [f64::from(tick) * 10.0, 0.0],
        visual: [0.0; 2],
        velocity,
        center: 0.0,
        contact,
        extra: [0.0; 2],
    };
    let samples = [
        make(0, [1.0; 4], false),
        make(1, [-1.0, 1.0, 1.0, 1.0], true),
        make(2, [1.0, -1.0, 1.0, 1.0], true),
        make(3, [1.0, -1.0, -1.0, -1.0], true),
        make(4, [1.0, -1.0, -1.0, -1.0], false),
        make(5, [1.0, -1.0, -1.0, -1.0], false),
        make(6, [-1.0; 4], true),
    ];
    let s = summarize(&samples, 2);
    assert_eq!(s.first_reflections, [1, 2, 3, 3]);
    assert_eq!(s.last, 3);
    assert_eq!(s.fully_rising, Some(6));
    assert_eq!(s.returned, Some(6));
    assert_eq!(s.before_last.physical, [20.0, 0.0]);
    assert_eq!(s.last_step.physical, [10.0, 0.0]);
    assert_eq!(s.after_last.physical, [20.0, 0.0]);
    assert_eq!(s.airborne_inner.physical, [10.0, 0.0]);
    assert_eq!(s.window.physical, [20.0, 0.0]);
}

#[test]
fn phase_observer_handles_angle_wraps_and_a_censored_return() {
    let mut samples = vec![Observation {
        tick: 0,
        physical: [179.0, 0.0],
        visual: [0.0; 2],
        velocity: [1.0; 4],
        center: 0.0,
        contact: false,
        extra: [0.0; 2],
    }];
    samples.push(Observation {
        tick: 1,
        physical: [-179.0, 0.0],
        velocity: [-1.0; 4],
        contact: true,
        ..samples[0]
    });
    samples.push(Observation {
        tick: 2,
        physical: [-177.0, 0.0],
        contact: false,
        ..samples[1]
    });
    let s = summarize(&samples, 2);
    assert_eq!(s.last_step.physical, [2.0, 0.0]);
    assert_eq!(s.after_last.physical, [2.0, 0.0]);
    assert_eq!(s.returned, None);
    assert_eq!(s.window_steps, 1);
}

#[test]
fn phase_observer_matches_the_independent_java_timelines_on_source_replay() {
    for (name, case) in selected() {
        let java = summarize(&java_samples(name), 2);
        let source = summarize(&rust_samples(case, MODES[0]).0, 2);
        assert_eq!(java.first_reflections, source.first_reflections);
        assert_eq!(java.fully_rising, source.fully_rising);
        assert_eq!(java.returned, source.returned);
        for (a, b) in [
            (java.before_contact, source.before_contact),
            (java.before_last, source.before_last),
            (java.last_step, source.last_step),
            (java.after_last, source.after_last),
            (java.window, source.window),
        ] {
            assert_eq!(a, b, "{name}");
        }
    }
}

#[test]
fn selected_operator_delta_preserves_implicit_zero_pairs_and_first_pair_ties() {
    let pair = |pair, source, applied| contact_trace::AlignmentSample {
        axis: 0,
        pair,
        free: 0.0,
        contact: 0.0,
        geometric: 0.0,
        motion: 0.0,
        stretch: applied - source,
        applied,
        free_shortening: 0.0,
        combined_shortening: 0.0,
    };
    assert_eq!(selected_delta(&[]), [0.0; 2]);
    assert_eq!(selected_delta(&[pair([0, 2], 1.0, 1.0)]), [0.0; 2]);
    assert_eq!(
        selected_delta(&[pair([0, 2], 1.0, 1.0), pair([1, 3], -1.0, -1.0)]),
        [0.0; 2]
    );
    // When the optional response changes the selected pair, its whole-axis
    // effect is not merely the added part of that pair's own candidate.
    assert_eq!(
        selected_delta(&[pair([0, 2], -1.0, -1.0), pair([1, 3], 0.5, 3.0)]),
        [0.0, 4.0]
    );
}

#[test]
fn free_angular_response_is_unchanged_by_a_uniform_vertical_boost() {
    let case = Case {
        mesh: false,
        roll: 0.0,
        pitch: 0.0,
        descent: 20.0,
        spread: 40.0,
        gap: 10000.0,
        buttons: 0,
    };
    let mode = Mode {
        rotation: WheelRotation::CompressionWithStretch,
        ..MODES[4]
    };
    let mut reference = None;
    for boost in [-100.0, 0.0, 100.0] {
        let mut sim = rotation::simulation_with_rotation(
            mode.hz,
            mode.fixes,
            mode.scaling,
            mode.rotation,
            case,
        );
        let mut start = sim.snapshot();
        for v in &mut start.cars[0].physics.scy {
            *v += boost;
        }
        sim.restore(&start);
        advance(&mut sim, mode);
        let state = sim.snapshot();
        let car = &state.cars[0];
        assert!(
            !car.physics.wtouch,
            "this property excludes surface interaction"
        );
        let angles = [car.physics.pxy, car.physics.pzy];
        let expected = *reference.get_or_insert(angles);
        for (actual, expected) in angles.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 1e-4,
                "boost={boost}: {angles:?}"
            );
        }
    }
}

fn landing_cases() -> Vec<(&'static str, Case)> {
    let mut cases = selected().to_vec();
    let base = cases[1].1;
    for (name, roll, pitch, spread) in [
        ("flat", 0.0, 0.0, 0.0),
        ("near-flat", 0.0, 5.0, 0.0),
        ("pitch55", 0.0, 55.0, 0.0),
        ("side", 65.0, 0.0, 0.0),
        ("inverted", 175.0, 0.0, 0.0),
        ("combined-uniform", 20.0, 65.0, 0.0),
    ] {
        cases.push((
            name,
            Case {
                roll,
                pitch,
                spread,
                ..base
            },
        ));
    }
    cases
}
