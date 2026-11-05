//! Observe the entire compression chain; no alternative contact or turn policy.
use super::*;
use contact_trace::{AlignmentSample, Sample};
mod clock;
mod third_contact;

fn squared(points: [[f32; 4]; 3], pair: [usize; 2]) -> f64 {
    points
        .into_iter()
        .map(|a| (f64::from(a[pair[1]]) - f64::from(a[pair[0]])).powi(2))
        .sum()
}
fn phase<'a>(phases: &'a [Sample], name: &str) -> &'a Sample {
    phases.iter().find(|s| s.stage == name).unwrap()
}
fn observe(
    sim: &mut Simulation,
    authored: bool,
    fixes: bool,
    scaling: bool,
) -> (Vec<Sample>, Vec<AlignmentSample>) {
    sim.world
        .get_mut::<VehiclePhysics>(sim.entities[0])
        .unwrap()
        .power = 98.0;
    let mut phases = Vec::new();
    let alignment = contact_trace::capture_alignment(|| {
        phases = contact_trace::capture(|| {
            if authored {
                sim.step_with_timing(
                    &[Input::NEUTRAL],
                    crate::legacy_physics::Step::SOURCE
                        .with_java_bug_fixes(fixes)
                        .with_experimental_scaling(scaling),
                );
            } else {
                sim.step([Input::NEUTRAL]);
            }
        });
    });
    (phases, alignment)
}

fn pairs(
    csv: &mut String,
    prefix: &str,
    geometry: crate::legacy_physics::Geometry,
    phases: &[Sample],
    angles: &[AlignmentSample],
    h: f64,
) {
    let start = phases
        .iter()
        .find(|s| s.stage == "probe_start")
        .unwrap_or_else(|| phase(phases, "entry"));
    let free = phase(phases, "free");
    let geometric = phases
        .iter()
        .find(|s| s.stage == "geometric")
        .unwrap_or(start);
    let projected = phase(phases, "projected");
    let compressed = phases
        .iter()
        .find(|s| s.stage == "compressed")
        .unwrap_or_else(|| phase(phases, "aligned"));
    let rebuilt = phase(phases, "reconstructed");
    let reflected = phase(phases, "collision")
        .velocity
        .into_iter()
        .zip(projected.velocity)
        .enumerate()
        .fold(0u8, |mask, (k, (a, b))| {
            mask | if a > 0.0 && b < 0.0 { 1 << k } else { 0 }
        });
    for (axis, pair, key) in [
        (0, [0, 2], geometry.keyz),
        (0, [1, 3], geometry.keyz),
        (1, [0, 1], geometry.keyx),
        (1, [2, 3], geometry.keyx),
    ] {
        let rest = f64::from(key[pair[0]].abs() + key[pair[1]].abs());
        let q = |points| 1.0 - squared(points, pair) / (rest * rest);
        let sample = angles.iter().find(|a| a.pair == pair);
        let field =
            |get: fn(&AlignmentSample) -> f64| sample.map_or(String::new(), |s| get(s).to_string());
        let actual = compressed.pose[1 - axis] - start.pose[1 - axis];
        let ratio = (squared(projected.points, pair) / (rest * rest)).sqrt();
        let raw_angle = ratio.min(1.0).acos().to_degrees();
        let normalized = q(geometric.points) + (q(projected.points) - q(geometric.points)) / h;
        let contact_shift = (projected.points[1][pair[1]] - free.points[1][pair[1]])
            - (projected.points[1][pair[0]] - free.points[1][pair[0]]);
        write!(
            csv,
            "{prefix},{reflected},{axis},{},{},{rest}",
            pair[0], pair[1]
        )
        .unwrap();
        for value in [
            f64::from(phase(phases, "collision").velocity[pair[0]]),
            f64::from(phase(phases, "collision").velocity[pair[1]]),
            f64::from(projected.velocity[pair[0]]),
            f64::from(projected.velocity[pair[1]]),
            f64::from(free.points[1][pair[1]] - free.points[1][pair[0]]),
            f64::from(contact_shift),
            squared(start.points, pair),
            squared(free.points, pair),
            squared(projected.points, pair),
            q(start.points),
            q(free.points),
            q(geometric.points),
            q(projected.points),
            normalized,
            raw_angle,
        ] {
            write!(csv, ",{value}").unwrap();
        }
        for value in [
            field(|a| a.free_shortening),
            field(|a| a.combined_shortening),
            field(|a| a.free),
            field(|a| a.contact),
            field(|a| a.applied),
        ] {
            write!(csv, ",{value}").unwrap();
        }
        writeln!(
            csv,
            ",{actual},{},{},{},{}",
            start.points[1][0], free.points[1][0], projected.points[1][0], rebuilt.points[1][0]
        )
        .unwrap();
    }
}

#[test]
#[ignore = "per-pair initial contact, compression and reconstruction diagnostics; not trajectory targets"]
fn report_initial_landing_compression_chain() {
    let mut csv = String::from(
        "case,mode,tick,time_ms,h,reflected,axis,i,j,rest,incoming_vi,incoming_vj,outgoing_vi,outgoing_vj,free_dy,contact_dy_delta,start_d2,free_d2,projected_d2,start_q,free_q,geometric_q,projected_q,normalized_q,raw_angle,free_shortening,combined_shortening,free_angle,contact_angle,candidate_angle,selected_axis_angle,start_y0,free_y0,projected_y0,rebuilt_y0\n",
    );
    for (name, roll, pitch, gap, spread) in [
        ("steep", 0.0, 55.0, 6.0, 0.0),
        ("combined", 20.0, 65.0, 75.0, 30.0),
        ("high-combined", 20.0, 65.0, 2000.0, 30.0),
        ("phase101", 40.0, 25.0, 101.0, 30.0),
    ] {
        for (mode, hz, authored, fixes, scaling) in [
            ("source", 21, true, false, false),
            ("authored-fixed", 21, true, true, false),
            ("authored-adapted", 21, true, true, true),
            ("21", 21, false, true, true),
            ("120", 120, false, true, true),
            ("240", 240, false, true, true),
        ] {
            let mut sim = rotation::simulation(
                hz,
                fixes,
                scaling,
                Case {
                    mesh: true,
                    roll,
                    pitch,
                    gap,
                    spread,
                    descent: 125.0,
                    buttons: 0,
                },
            );
            let rate = if authored {
                f64::from(LEGACY_UPDATES_PER_SECOND)
            } else {
                f64::from(hz)
            };
            let h = f64::from(LEGACY_UPDATES_PER_SECOND) / rate;
            for tick in 1..=hz * 2 {
                let geometry = sim.snapshot().cars[0].body.geometry;
                let (phases, alignment) = observe(&mut sim, authored, fixes, scaling);
                let prefix = format!(
                    "{name},{mode},{tick},{},{h}",
                    f64::from(tick) * 1000.0 / rate
                );
                pairs(&mut csv, &prefix, geometry, &phases, &alignment, h);
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-initial-landing-compression.csv"),
        csv,
    )
    .unwrap();
}

fn high_fall() -> Simulation {
    rotation::simulation(
        120,
        true,
        true,
        Case {
            mesh: true,
            roll: 20.0,
            pitch: 65.0,
            gap: 2000.0,
            spread: 30.0,
            descent: 125.0,
            buttons: 0,
        },
    )
}

#[test]
fn initial_capture_stretches_a_pair_but_the_reflected_channel_compresses_it_next_tick() {
    let mut sim = high_fall();
    let (phases, angles) = loop {
        let observed = observe(&mut sim, false, true, true);
        if phase(&observed.0, "projected").velocity[3] < 0.0 {
            break observed;
        }
        assert!(
            sim.snapshot().frame < 100,
            "bounded first-impact reproduction"
        );
    };
    let pair = [1, 3];
    let before = phase(&phases, "collision");
    let projected = phase(&phases, "projected");
    assert!(before.velocity[3] > 0.0 && projected.velocity[3] < 0.0);
    assert!(squared(projected.points, pair) > squared(phase(&phases, "free").points, pair));
    let first = angles.iter().find(|a| a.pair == pair).unwrap();
    assert!(first.combined_shortening < 0.0);
    let h = f64::from(LEGACY_UPDATES_PER_SECOND) / 120.0;
    assert!(
        (first.applied.abs() - h).abs() < 1e-5,
        "first capture retains the weak-turn rule"
    );
    let (next, angles) = observe(&mut sim, false, true, true);
    let response = angles.iter().find(|a| a.pair == pair).unwrap();
    assert!(response.free_shortening > 0.0);
    assert!(
        response.free.abs() > 10.0 * h,
        "reflected rates generate a strong free turn"
    );
    assert!(
        response.contact.abs() < 1e-5,
        "this pair needs no new contact correction"
    );
    assert!(
        (f64::from(phase(&next, "compressed").pose[1] - phase(&next, "probe_start").pose[1])
            - response.applied)
            .abs()
            < 1e-4,
        "strong pair survives arbitration"
    );
}

#[test]
fn late_relative_motion_stretches_pairs_instead_of_being_lost_in_angle_conversion() {
    let mut sim = high_fall();
    for _ in 0..99 {
        sim.step([Input::NEUTRAL]);
    }
    let (phases, angles) = observe(&mut sim, false, true, true);
    let start = phase(&phases, "probe_start");
    let free = phase(&phases, "free");
    let projected = phase(&phases, "projected");
    let rebuilt = phase(&phases, "reconstructed");
    assert!(projected.velocity[0] > 0.0 && projected.velocity[1..].iter().all(|v| *v < 0.0));
    assert_eq!(
        free.points, projected.points,
        "isolate free motion without projection"
    );
    for sample in angles {
        assert!(squared(free.points, sample.pair) > squared(start.points, sample.pair));
        assert!(sample.combined_shortening < 0.0);
        assert!((sample.applied.abs() - f64::from(LEGACY_UPDATES_PER_SECOND) / 120.0).abs() < 1e-5);
    }
    let virtual_descent = free.points[1][0] - start.points[1][0];
    let retained_descent = rebuilt.points[1][0] - start.points[1][0];
    assert!(
        virtual_descent > 0.0 && retained_descent < 0.0,
        "descending probe, rising retained corner"
    );
}

fn isolated_post_impact_seed() -> Snapshot {
    let mut source = rotation::simulation(
        21,
        true,
        true,
        Case {
            mesh: true,
            roll: 20.0,
            pitch: 65.0,
            gap: 2000.0,
            spread: 30.0,
            descent: 125.0,
            buttons: 0,
        },
    );
    loop {
        let (phases, _) = observe(&mut source, true, true, true);
        if phase(&phases, "projected").velocity[2..]
            .iter()
            .all(|v| *v < 0.0)
        {
            break;
        }
        assert!(source.snapshot().frame < 30);
    }
    let mut saved = source.snapshot();
    saved.cars[0].body.y -= 10_000.0;
    saved
}

#[test]
#[ignore = "same post-impact state over one authored interval, without further terrain contact"]
fn report_isolated_post_impact_compression_subdivision() {
    let saved = isolated_post_impact_seed();
    let mut summary = String::from(
        "subdivisions,pitch_turn,roll_turn,corner0_down,centroid_down,strong_pitch_steps,clamped_pitch_steps\n",
    );
    for n in [1_u32, 2, 6, 12, 24, 120] {
        let result = replay_isolated_turn(&saved, n);
        writeln!(
            summary,
            "{n},{},{},{},{},{},{}",
            result.pitch,
            result.roll,
            result.corner,
            result.centroid,
            result.strong,
            result.clamped
        )
        .unwrap();
    }
    fs::write(
        std::env::temp_dir().join("nfm-initial-compression-subdivision.csv"),
        summary,
    )
    .unwrap();
}

struct IsolatedTurn {
    pitch: f32,
    roll: f32,
    corner: f32,
    centroid: f32,
    strong: u32,
    clamped: u32,
}
fn replay_isolated_turn(saved: &Snapshot, n: u32) -> IsolatedTurn {
    let mut sim = rotation::simulation(
        120,
        true,
        true,
        Case {
            mesh: true,
            roll: 20.0,
            pitch: 65.0,
            gap: 2000.0,
            spread: 30.0,
            descent: 125.0,
            buttons: 0,
        },
    );
    sim.restore(saved);
    assert_eq!(&sim.snapshot(), saved);
    let h = 1.0 / n as f32;
    let (mut strong, mut clamped) = (0, 0);
    let mut first = None;
    let mut last = None;
    for _ in 0..n {
        let mut phases = Vec::new();
        let angles = contact_trace::capture_alignment(|| {
            phases = contact_trace::capture(|| {
                sim.step_with_timing(
                    &[Input::NEUTRAL],
                    crate::legacy_physics::Step {
                        authored_dt: h,
                        ..crate::legacy_physics::Step::SOURCE
                    }
                    .with_java_bug_fixes(true)
                    .with_experimental_scaling(true),
                );
            });
        });
        first.get_or_insert_with(|| phase(&phases, "probe_start").clone());
        assert_eq!(
            phase(&phases, "free").points,
            phase(&phases, "projected").points
        );
        let chosen = angles
            .iter()
            .filter(|a| a.axis == 0)
            .max_by(|a, b| a.applied.abs().total_cmp(&b.applied.abs()))
            .unwrap();
        strong += u32::from(chosen.applied.abs() > f64::from(h) + 1e-5);
        clamped += u32::from(chosen.combined_shortening >= 1.0);
        last = Some(phase(&phases, "reconstructed").clone());
    }
    let first = first.unwrap();
    let last = last.unwrap();
    let mean = |a: [f32; 4]| a.into_iter().sum::<f32>() / 4.0;

    IsolatedTurn {
        pitch: last.pose[1] - first.pose[1],
        roll: last.pose[0] - first.pose[0],
        corner: last.points[1][0] - first.points[1][0],
        centroid: mean(last.points[1]) - mean(first.points[1]),
        strong,
        clamped,
    }
}
