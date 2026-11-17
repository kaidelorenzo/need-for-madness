//! Strength and operator attribution, not a new runtime physics policy.
use super::*;
use crate::legacy_physics::{WheelRotation, contact_trace};
use std::fmt::Write;

#[test]
#[ignore = "coarse extra-turn strength sweep on authored ramps"]
fn report_stretch_strength_ramps() {
    strength_ramps("nfm-stretch-strength-ramps.csv");
}

#[test]
#[ignore = "same authored ramp sweep restricted to opposing outgoing pairs"]
fn report_opposing_stretch_ramps() {
    contact_trace::simple_stretch::with_opposing_pairs(|| {
        strength_ramps("nfm-opposing-stretch-ramps.csv");
    });
}

fn strength_ramps(output: &str) {
    use contact_trace::simple_stretch;
    let mut csv = String::from(
        "ramp,hz,speed,policy,strength,max_pitch,max_roll,overturned,max_rotation_step\n",
    );
    for ramp in [26, 28, 29] {
        for hz in [21, 60, 120, 240] {
            for speed in [100.0, 282.0] {
                let definition =
                    RaceDefinition::new(ramp_track(ramp), vec![CarDefinition::tornado()], 0)
                        .unwrap()
                        .with_tick_hz(hz)
                        .unwrap()
                        .with_wheel_rotation(WheelRotation::CompressionWithStretch);
                for (label, curve) in [
                    ("current", None),
                    ("mirror", Some(simple_stretch::Curve::Mirrored)),
                    ("reciprocal", Some(simple_stretch::Curve::Reciprocal)),
                ] {
                    for strength in simple_stretch::STRENGTHS {
                        let run = || drive(&definition, speed, 0.0, 0.0, false);
                        let result = simple_stretch::with_strength(strength, || {
                            if let Some(curve) = curve {
                                simple_stretch::with_curve(curve, run)
                            } else {
                                run()
                            }
                        });
                        writeln!(
                            csv,
                            "{ramp},{hz},{speed},{label},{strength},{},{},{},{}",
                            result.pitch, result.roll, result.overturned, result.max_rotation_step
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
    std::fs::write(std::env::temp_dir().join(output), csv).unwrap();
}

#[test]
#[ignore = "pair attribution from identical compression-trajectory states on the dirt ramp"]
fn report_stretch_strength_operator_trace() {
    use contact_trace::simple_stretch;
    let base = RaceDefinition::new(ramp_track(29), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap()
        .with_wheel_rotation(WheelRotation::Compression);
    let mut control = approach_state(&base, 100.0, 0.0, 0.0, 0.0);
    let mut trial = Simulation::from_definition(
        &base
            .clone()
            .with_wheel_rotation(WheelRotation::CompressionWithStretch),
    );
    let mut csv = String::from(
        "tick,strength,axis,i,j,free_q,combined_q,source,extra,applied,free_angle,contact_angle,geometric_angle,motion_angle,roll_step,pitch_step,free_vi,free_vj,out_vi,out_vj,free_yi,free_yj,projected_yi,projected_yj\n",
    );
    for tick in 0..360 {
        let saved = control.snapshot();
        for strength in [0.25, 1.0] {
            trial.restore(&saved);
            let mut phases = Vec::new();
            let angles = simple_stretch::with_strength(strength, || {
                contact_trace::capture_alignment(|| {
                    phases = contact_trace::capture(|| {
                        trial.step([Input::from_bits(Input::UP).unwrap()]);
                    });
                })
            });
            let after = trial.snapshot();
            let free = phases.iter().find(|p| p.stage == "free").unwrap();
            let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
            let delta = |a: f32, b: f32| (b - a + 180.0).rem_euclid(360.0) - 180.0;
            let roll = delta(saved.cars[0].physics.pxy, after.cars[0].physics.pxy);
            let pitch = delta(saved.cars[0].physics.pzy, after.cars[0].physics.pzy);
            for a in angles {
                let [i, j] = a.pair;
                writeln!(csv,"{tick},{strength},{},{i},{j},{},{},{},{},{},{},{},{},{},{roll},{pitch},{},{},{},{},{},{},{},{}",
                    a.axis,a.free_shortening,a.combined_shortening,a.applied-a.stretch,a.stretch,a.applied,
                    a.free,a.contact,a.geometric,a.motion,
                    free.velocity[i],free.velocity[j],projected.velocity[i],projected.velocity[j],
                    free.points[1][i],free.points[1][j],projected.points[1][i],projected.points[1][j]).unwrap();
            }
        }
        control.step([Input::from_bits(Input::UP).unwrap()]);
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-stretch-strength-operator.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "live opposing-quarter dirt-ramp channels, contact responses and source counterfactuals"]
fn report_opposing_dirt_live_trace() {
    use contact_trace::{patch, simple_stretch};
    let mut csv = String::from(
        "hz,speed,tick,z,roll,pitch,source_roll_step,roll_step,selected_extra_roll,selected_extra_pitch,touch,vertical_change,flat_reflections,slope_changes,before_v0,before_v1,before_v2,before_v3,free_v0,free_v1,free_v2,free_v3,out_v0,out_v1,out_v2,out_v3\n",
    );
    let mut pairs = String::from(
        "hz,speed,tick,axis,i,j,source,extra,applied,free_q,combined_q,free_vi,free_vj,out_vi,out_vj,rigid_yi,rigid_yj,free_yi,free_yj,projected_yi,projected_yj,rebuilt_yi,rebuilt_yj\n",
    );
    for hz in [21, 60, 120, 240] {
        for speed in [100.0, 282.0] {
            let definition = RaceDefinition::new(ramp_track(29), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_wheel_rotation(WheelRotation::CompressionWithStretch);
            let mut sim = approach_state(&definition, speed, 0.0, 0.0, 0.0);
            let mut source = Simulation::from_definition(
                &definition
                    .clone()
                    .with_wheel_rotation(WheelRotation::Compression),
            );
            let delta = |a: f32, b: f32| (b - a + 180.0).rem_euclid(360.0) - 180.0;
            simple_stretch::with_opposing_pairs(|| {
                simple_stretch::with_strength(0.25, || {
                    for tick in 0..hz * 6 {
                        let saved = sim.snapshot();
                        source.restore(&saved);
                        source.step([Input::from_bits(Input::UP).unwrap()]);
                        let mut phases = Vec::new();
                        let mut angles = Vec::new();
                        let mut slopes = Vec::new();
                        let contacts = patch::capture(|| {
                            slopes = contact_trace::capture_slopes(|| {
                                angles = contact_trace::capture_alignment(|| {
                                    phases = contact_trace::capture(|| {
                                        sim.step([Input::from_bits(Input::UP).unwrap()]);
                                    });
                                });
                            });
                        });
                        let after = sim.snapshot();
                        let car = &after.cars[0];
                        let find = |name| phases.iter().find(|p| p.stage == name).unwrap();
                        let start = find("probe_start");
                        let free = find("free");
                        let projected = find("projected");
                        let rebuilt = find("reconstructed");
                        let strongest = |a: f64, b: f64| if b.abs() > a.abs() { b } else { a };
                        let selected = |axis| {
                            let (applied, original) = angles
                                .iter()
                                .filter(|a| a.axis == axis)
                                .fold((0.0, 0.0), |(a, b), s| {
                                    (strongest(a, s.applied), strongest(b, s.applied - s.stretch))
                                });
                            applied - original
                        };
                        let changed = free.points.map(|a| a.map(f32::to_bits))
                            != projected.points.map(|a| a.map(f32::to_bits))
                            || free.velocity.map(f32::to_bits)
                                != projected.velocity.map(f32::to_bits);
                        let slope_changes = slopes
                            .iter()
                            .filter(|s| s.incoming.to_bits() != s.outgoing.to_bits())
                            .count();
                        let flat_reflections =
                            contacts.contacts.iter().filter(|c| c.reflected()).count();
                        let before = saved.cars[0].physics.scy;
                        writeln!(csv,"{hz},{speed},{tick},{},{},{},{},{},{},{},{},{changed},{flat_reflections},{slope_changes},{},{},{},{},{},{},{},{},{},{},{},{}",
                        car.body.z,car.physics.pxy,car.physics.pzy,delta(saved.cars[0].physics.pxy,source.snapshot().cars[0].physics.pxy),
                        delta(saved.cars[0].physics.pxy,car.physics.pxy),selected(1),selected(0),car.physics.wtouch,
                        before[0],before[1],before[2],before[3],free.velocity[0],free.velocity[1],free.velocity[2],free.velocity[3],
                        projected.velocity[0],projected.velocity[1],projected.velocity[2],projected.velocity[3]).unwrap();
                        for a in &angles {
                            if a.stretch.abs() < 1e-9 {
                                continue;
                            }
                            let [i, j] = a.pair;
                            writeln!(pairs,"{hz},{speed},{tick},{},{i},{j},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                            a.axis,a.applied-a.stretch,a.stretch,a.applied,a.free_shortening,a.combined_shortening,
                            free.velocity[i],free.velocity[j],projected.velocity[i],projected.velocity[j],
                            start.points[1][i],start.points[1][j],free.points[1][i],free.points[1][j],
                            projected.points[1][i],projected.points[1][j],rebuilt.points[1][i],rebuilt.points[1][j]).unwrap();
                        }
                        if car.body.z > 14000.0 {
                            break;
                        }
                    }
                });
            });
        }
    }
    let dir = std::env::temp_dir();
    std::fs::write(dir.join("nfm-opposing-dirt-live.csv"), csv).unwrap();
    std::fs::write(dir.join("nfm-opposing-dirt-pairs.csv"), pairs).unwrap();
}

#[test]
#[ignore = "probe reset clocks on original ramps, with body reconstruction at 120 Hz"]
fn report_probe_history_ramps() {
    let mut csv = String::from(
        "hz,ramp,speed,policy,max_pitch,max_roll,overturned,max_angle_step,max_probe_reset_cm,max_residual_cm\n",
    );
    probe_history_ramps(
        120,
        &contact_trace::probe_history::policies(),
        contact_trace::probe_history::Component::All,
        &mut csv,
    );
    std::fs::write(
        std::env::temp_dir().join("nfm-probe-history-ramps.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "nominal 20 Hz probe resets at several physics rates, on authored ramps"]
fn report_probe_history_rate_ramps() {
    use contact_trace::probe_history::Policy;
    let mut csv = String::from(
        "hz,ramp,speed,policy,max_pitch,max_roll,overturned,max_angle_step,max_probe_reset_cm,max_residual_cm\n",
    );
    for hz in [20, 60, 120, 240] {
        let interval = hz / 20;
        let policies = (0..interval)
            .map(|phase| {
                (
                    format!("phase-{phase}"),
                    Policy::Periodic { interval, phase },
                )
            })
            .collect::<Vec<_>>();
        probe_history_ramps(
            hz,
            &policies,
            contact_trace::probe_history::Component::All,
            &mut csv,
        );
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-probe-history-rate-ramps.csv"),
        csv,
    )
    .unwrap();
}

fn probe_history_ramps(
    hz: u32,
    policies: &[(String, contact_trace::probe_history::Policy)],
    component: contact_trace::probe_history::Component,
    csv: &mut String,
) {
    use contact_trace::probe_history;
    for ramp in [26, 28, 29] {
        for speed in [100.0, 282.0] {
            let definition =
                RaceDefinition::new(ramp_track(ramp), vec![CarDefinition::tornado()], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap()
                    .with_wheel_rotation(WheelRotation::Compression);
            for (label, policy) in policies {
                let (entry, history) = probe_history::with_component(*policy, component, || {
                    drive(&definition, speed, 0.0, 0.0, false)
                });
                let reset = history.iter().map(|h| h.reset).fold(0.0, f64::max);
                let residual = history.iter().map(|h| h.residual).fold(0.0, f64::max);
                writeln!(
                    csv,
                    "{hz},{ramp},{speed},{label},{},{},{},{},{reset},{residual}",
                    entry.pitch, entry.roll, entry.overturned, entry.max_rotation_step
                )
                .unwrap();
            }
        }
    }
}

#[test]
#[ignore = "retain only angular or deformational residual on the authored ramp controls"]
fn report_probe_component_ramps() {
    use contact_trace::probe_history::{self, Component};
    for component in [Component::All, Component::Rigid, Component::Deformation] {
        let mut csv = String::from(
            "hz,ramp,speed,policy,max_pitch,max_roll,overturned,max_angle_step,max_probe_reset_cm,max_residual_cm\n",
        );
        let mut policies = probe_history::policies();
        policies.push((
            "relaxed".into(),
            probe_history::Policy::Relaxed {
                elapsed: crate::race::LEGACY_UPDATES_PER_SECOND / 120.0,
            },
        ));
        probe_history_ramps(120, &policies, component, &mut csv);
        std::fs::write(
            std::env::temp_dir().join(format!("nfm-probe-components-{component:?}-ramps.csv")),
            csv,
        )
        .unwrap();
    }
}

#[test]
#[ignore = "source-step relaxation on six ramp approaches at each physics rate"]
fn report_relaxed_probe_rate_ramps() {
    use contact_trace::probe_history::{Component, Policy};
    let mut csv = String::from(
        "hz,ramp,speed,policy,max_pitch,max_roll,overturned,max_angle_step,max_probe_reset_cm,max_residual_cm\n",
    );
    for hz in [21, 60, 120, 240] {
        let policies = vec![(
            "relaxed".into(),
            Policy::Relaxed {
                elapsed: crate::race::LEGACY_UPDATES_PER_SECOND
                    / f32::from(u16::try_from(hz).unwrap()),
            },
        )];
        probe_history_ramps(hz, &policies, Component::All, &mut csv);
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-probe-relaxed-rate-ramps.csv"),
        csv,
    )
    .unwrap();
}
