//! Collision-history research controls on authored ramps.
use super::*;
use crate::legacy_physics::contact_trace;
use std::fmt::Write;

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
                    .with_contact_history(false);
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
