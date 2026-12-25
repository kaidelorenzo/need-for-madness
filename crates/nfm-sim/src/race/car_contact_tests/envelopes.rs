//! Test-only alternatives to treating Java's entire velocity bonus as tick travel.
use super::*;
use collision_trace::Envelope;

#[test]
#[ignore = "compare speed-dependent collision geometry with linear wheel sweeps"]
fn report_envelope_study() {
    let source = sweep(0, CarImpact::Original);
    let mut worst = (0..source.len()).collect::<Vec<_>>();
    let regular = sweep(120, CarImpact::Original);
    worst.sort_by_key(|&i| std::cmp::Reverse(regular[i].damage));
    worst.truncate(20);
    report("source", &source, &source, &worst);
    for hz in [120, 21, 60, 240] {
        for response in [
            CarImpact::Original,
            CarImpact::Study(Envelope::Travel),
            CarImpact::Study(Envelope::Coverage),
            CarImpact::Study(Envelope::Sweep),
            CarImpact::Study(Envelope::Closing),
            policy(false, true, false),
        ] {
            let rows = sweep(hz, response);
            let missed = rows
                .iter()
                .zip(&source)
                .filter(|(r, s)| s.rebound.is_some() && r.rebound.is_none())
                .count();
            let extra = rows
                .iter()
                .zip(&source)
                .filter(|(r, s)| s.rebound.is_none() && r.rebound.is_some())
                .count();
            let error = rows
                .iter()
                .zip(&source)
                .map(|(r, s)| (r.damage - s.damage).abs())
                .sum::<i32>()
                / 1920;
            report(
                &format!("{hz}-{response:?} missed={missed} extra={extra} mae={error}"),
                &rows,
                &source,
                &worst,
            );
        }
    }
}

pub(super) fn glancing(hz: u32, response: CarImpact) -> Vec<bool> {
    let mut hits = Vec::new();
    visit_glancing(hz, response, |mut sim| {
        hits.push((0..if hz == 0 { 21 } else { hz }).any(|_| {
            sim.world.run_system_once(collide).unwrap();
            if sim
                .world
                .get::<Progress>(sim.entities[0])
                .unwrap()
                .last_collision
                .is_some()
            {
                return true;
            }
            sim.world.run_system_once(drive).unwrap();
            false
        }));
    });
    hits
}

fn visit_glancing(hz: u32, response: CarImpact, mut visit: impl FnMut(Simulation)) {
    use super::impact_analysis::launch;
    for (a, b) in [(15, 0), (15, 13), (0, 0), (12, 14), (13, 0), (14, 15)] {
        let def = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![attacker(a), attacker(b)],
            0,
        )
        .unwrap();
        for speed in [90.0, 160.0, 240.0] {
            for offset in (280_u16..=600).step_by(20) {
                for gap in [900.0, 940.0, 980.0, 1020.0] {
                    visit(launch(
                        &def,
                        speed,
                        -80.0,
                        f32::from(offset),
                        gap,
                        impact_step(hz, response),
                    ));
                }
            }
        }
    }
}

#[test]
#[ignore = "near-miss sensitivity across starting phases, speeds and lateral offsets"]
fn report_glancing_envelopes() {
    let reference = glancing(0, CarImpact::Original);
    println!(
        "REFERENCE {} of {}",
        reference.iter().filter(|&&v| v).count(),
        reference.len()
    );
    for mode in [Envelope::Travel, Envelope::Coverage] {
        assert_eq!(reference, glancing(0, CarImpact::Study(mode)));
    }
    for hz in [120, 21, 60, 240] {
        let regular = glancing(hz, CarImpact::Original);
        for mode in [CarImpact::Outward, CarImpact::Relative] {
            assert_eq!(regular, glancing(hz, mode));
        }
        for mode in [
            CarImpact::Original,
            policy(false, true, false),
            CarImpact::Study(Envelope::Travel),
            CarImpact::Study(Envelope::Coverage),
            CarImpact::Study(Envelope::Sweep),
            CarImpact::Study(Envelope::Closing),
        ] {
            let result = glancing(hz, mode);
            let misses = result
                .iter()
                .zip(&reference)
                .filter(|(r, s)| !**r && **s)
                .count();
            let extra = result
                .iter()
                .zip(&reference)
                .filter(|(r, s)| **r && !**s)
                .count();
            println!("GLANCE {hz} {mode:?} missed={misses} extra={extra}");
        }
    }
}

#[test]
fn converting_velocity_to_seconds_gives_the_same_travel() {
    let cm_per_update = 200.0;
    let cm_per_second = cm_per_update * crate::race::LEGACY_UPDATES_PER_SECOND;
    for hz in [20_u16, 21, 60, 120, 240] {
        let h = Step::at(u32::from(hz)).authored_dt;
        assert!((cm_per_update * h - cm_per_second / f32::from(hz)).abs() < 0.0001);
    }
}

#[test]
fn scaling_the_whole_speed_term_loses_a_guaranteed_glancing_hit() {
    let v = 200.0_f32;
    let offset = 220.0_f32;
    let source = Envelope::Travel.squared_radius(v * v, 1.0, 1.0, 0.);
    assert!(offset * offset + (v / 2.0).powi(2) < source);
    let h = Step::at(120).authored_dt;
    assert!(Envelope::Travel.squared_radius(v * v, 1.0, h, 0.) < offset * offset);
    for hz in [20, 21, 60, 120, 240] {
        let h = Step::at(hz).authored_dt;
        let reach = Envelope::Coverage.squared_radius(v * v, 1.0, h, 0.) - (v * h / 2.0).powi(2);
        assert!((reach - (source - v * v / 4.0)).abs() < 0.01);
    }
}

#[test]
fn sweep_uses_closest_point_on_the_finite_segment() {
    use collision_trace::closest_squared;
    for (a, b, expected) in [
        (-5.0, 5.0, 9.0),
        (4.0, 8.0, 25.0),
        (-8.0, -4.0, 25.0),
        (4.0, 4.0, 25.0),
    ] {
        assert!((closest_squared([a, 3.0, 0.0], [b, 3.0, 0.0]) - expected).abs() < 0.001);
    }
}

#[test]
#[ignore = "compare contact eligibility and damage in offset passes"]
fn report_sharing_glancing() {
    use crate::legacy_physics::{collision_trace::Reach, contact_trace::Horizontal};
    for hz in [60, 120, 240] {
        let mut baseline = Vec::new();
        for policy in [
            CarImpact::Original,
            CarImpact::Share(Reach::HalfTrack),
            CarImpact::Share(Reach::Carry),
            CarImpact::Share(Reach::Fade),
            CarImpact::Share(Reach::Encounter),
        ] {
            let mut rows = Vec::new();
            Horizontal::Project
                .during(|| visit_glancing(hz, policy, |sim| rows.push(observe(sim, hz))));
            let hits = rows.iter().map(|r| r.rebound.is_some()).collect::<Vec<_>>();
            if baseline.is_empty() {
                baseline = hits.clone();
            }
            assert_eq!(baseline, hits);
            let mut damage = rows
                .iter()
                .filter(|r| r.rebound.is_some())
                .map(|r| r.damage)
                .collect::<Vec<_>>();
            damage.sort_unstable();
            let n = damage.len();
            println!(
                "OFFSET {hz} {policy:?} {n}/{} {} {} {}",
                rows.len(),
                damage[n / 2],
                damage[(99 * n).div_ceil(100) - 1],
                damage[n - 1]
            );
        }
    }
}

#[test]
fn directional_reach_preserves_source_and_approach() {
    // Relative speed 100, with receding component 60 and transverse 80.
    for mode in [Envelope::RadialTravel, Envelope::OpeningTravel] {
        for radial in [0., 3600., 10000.] {
            assert_eq!(
                mode.squared_radius(10000., 1., 1., radial).to_bits(),
                38000_f32.to_bits()
            );
        }
        assert_eq!(
            mode.squared_radius(10000., 1., 0.5, 0.).to_bits(),
            38000_f32.to_bits()
        );
        assert_eq!(
            mode.squared_radius(10000., 1., 0.5, 10000.).to_bits(),
            30500_f32.to_bits()
        );
    }
    assert_eq!(
        Envelope::RadialTravel
            .squared_radius(10000., 1., 0.5, 3600.)
            .to_bits(),
        35300_f32.to_bits()
    );
}
