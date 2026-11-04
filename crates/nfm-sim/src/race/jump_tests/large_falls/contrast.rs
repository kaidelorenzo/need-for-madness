//! Contrast immediate and staged rebound using ordinary flat-floor contacts.
use super::*;

fn fall(hz: u32, pitch: f32, descent: f32, gap: f32) -> Simulation {
    let mut sim = isolated_fall(hz);
    let mut seed = sim.snapshot();
    let c = &mut seed.cars[0];
    c.body.y = 0.0;
    c.body.zy = pitch;
    c.physics.pzy = pitch;
    c.physics.scy.fill(descent);
    let samples = contact_trace::capture(|| {
        contact_trace::record("seed", &c.physics, &c.body, c.body.geometry.grat, None);
    });
    let lowest = samples[0].points[1]
        .into_iter()
        .fold(f32::NEG_INFINITY, f32::max);
    c.body.y = (250.0 - lowest - gap).floor();
    sim.restore(&seed);
    sim
}

#[derive(Debug)]
struct Events {
    contact: Option<u32>,
    upward: Option<u32>,
    rise: Option<u32>,
    first_mask: u8,
    maximum_settle: f32,
}

fn observe(sim: &mut Simulation, hz: u32, source: bool, held: bool) -> Events {
    let mut events = Events {
        contact: None,
        upward: None,
        rise: None,
        first_mask: 0,
        maximum_settle: 0.0,
    };
    let bits = if held {
        Input::HANDBRAKE | Input::DOWN
    } else {
        0
    };
    let mut previous_y = sim.snapshot().cars[0].body.y;
    let mut contact_y = None;
    for tick in 1..=hz / 2 {
        if source {
            sim.step_legacy_reference([Input::from_bits(bits).unwrap()]);
        } else {
            sim.step([Input::from_bits(bits).unwrap()]);
        }
        let snapshot = sim.snapshot();
        let c = &snapshot.cars[0];
        if events.contact.is_none() && c.physics.wtouch {
            events.contact = Some(tick);
            contact_y = Some(c.body.y);
            events.first_mask = c
                .physics
                .scy
                .iter()
                .enumerate()
                .fold(0, |mask, (k, v)| mask | (u8::from(*v < 0.0) << k));
        }
        if let Some(y) = contact_y {
            events.maximum_settle = events.maximum_settle.max(c.body.y - y);
            if events.upward.is_none() && c.physics.scy.iter().sum::<f32>() < 0.0 {
                events.upward = Some(tick);
            }
            if events.rise.is_none() && c.body.y < previous_y - 0.01 {
                events.rise = Some(tick);
            }
            if events.upward.is_some() && events.rise.is_some() {
                break;
            }
        }
        previous_y = c.body.y;
    }
    events
}

#[test]
fn near_flat_and_steep_landings_match_their_native_java_phases() {
    for (pitch, fixture, mask) in [
        (
            5.0,
            include_str!("../../../../tests/fixtures/landing_near_flat_contrast_steps.csv"),
            15,
        ),
        (
            55.0,
            include_str!("../../../../tests/fixtures/landing_steep_contrast_steps.csv"),
            12,
        ),
    ] {
        let trace = trace_source_fall(fall(21, pitch, 125.0, 6.0), Input::NEUTRAL);
        contact_trace::assert_java_phases(fixture, &trace);
        let first = trace
            .iter()
            .find(|s| s.stage == "projected" && s.support[1])
            .unwrap();
        let reflected = first
            .velocity
            .iter()
            .enumerate()
            .fold(0, |mask, (k, v)| mask | (u8::from(*v < 0.0) << k));
        assert_eq!(
            reflected, mask,
            "independent source cases distinguish whole-patch from staggered first impact"
        );
    }
}

#[test]
#[ignore = "paired ordinary-input landing traces, including source and visual orientation"]
fn report_paired_landing_phases() {
    for (name, pitch) in [("near-flat", 5.0), ("steep", 55.0)] {
        for (mode, hz, source) in [
            ("source", 21, true),
            ("experimental21", 21, false),
            ("experimental120", 120, false),
        ] {
            for held in [false, true] {
                let mut sim = fall(hz, pitch, 125.0, 6.0);
                let input = Input::from_bits(if held {
                    Input::HANDBRAKE | Input::DOWN
                } else {
                    0
                })
                .unwrap();
                let mut csv = format!("{},visual_roll,visual_pitch\n", contact_trace::HEADER);
                for tick in 1..=hz {
                    for sample in contact_trace::capture(|| {
                        if source {
                            sim.step_legacy_reference([input]);
                        } else {
                            sim.step([input]);
                        }
                    }) {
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
                let path =
                    std::env::temp_dir().join(format!("nfm-landing-{name}-{mode}-{held}.csv"));
                fs::write(path, csv).unwrap();
                let events = observe(&mut fall(hz, pitch, 125.0, 6.0), hz, source, held);
                println!("{name} {mode} held={held} {events:?}");
            }
        }
    }
}

#[test]
#[ignore = "bounded landing contrast sweep; records contact, velocity reversal and visible body rise separately"]
fn report_immediate_and_delayed_landings() {
    let mut csv = String::from(
        "mode,held,pitch,descent,gap,contact_ms,upward_ms,rise_ms,first_mask,settle_cm\n",
    );
    for (mode, hz, source) in [
        ("source", 21, true),
        ("experimental21", 21, false),
        ("experimental120", 120, false),
    ] {
        let clock = if source {
            f64::from(LEGACY_UPDATES_PER_SECOND)
        } else {
            f64::from(hz)
        };
        for held in [false, true] {
            for pitch in [0.0, 5.0, 15.0, 30.0, 55.0] {
                for descent in [80.0, 125.0, 220.0] {
                    for gap in [6.0, 22.0, 40.0] {
                        let events = observe(&mut fall(hz, pitch, descent, gap), hz, source, held);
                        let ms = |t: Option<u32>| {
                            t.map_or_else(String::new, |t| {
                                format!("{:.3}", f64::from(t) * 1000.0 / clock)
                            })
                        };
                        writeln!(
                            csv,
                            "{mode},{held},{pitch},{descent},{gap},{},{},{},{},{}",
                            ms(events.contact),
                            ms(events.upward),
                            ms(events.rise),
                            events.first_mask,
                            events.maximum_settle
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
    let path = std::env::temp_dir().join("nfm-landing-contrasts.csv");
    fs::write(&path, csv).unwrap();
    println!("{}", path.display());
}
