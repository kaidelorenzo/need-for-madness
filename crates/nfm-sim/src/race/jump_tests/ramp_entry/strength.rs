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
