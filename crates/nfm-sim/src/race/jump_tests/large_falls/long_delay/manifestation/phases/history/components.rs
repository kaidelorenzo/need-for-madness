//! Residual-mode interventions and source-step relaxation controls.
use super::*;

#[test]
#[ignore = "separate representable angular residual from nonrigid probe deformation"]
fn report_probe_history_components() {
    use probe_history::Component;
    let mode = MODES[4];
    let mut csv = String::from(
        "component,case,policy,first_contact_ms,last_initial_ms,mean_channel_rises,peak_rise_cm,initial_roll_travel,initial_pitch_travel,max_angle_step,max_probe_reset_cm,max_residual_cm,max_applied_cm\n",
    );
    for component in [Component::All, Component::Rigid, Component::Deformation] {
        unsupported_flight(
            component,
            &format!("nfm-probe-components-{component:?}-flight.csv"),
        );
        for (name, case) in landing_cases() {
            for pending in [false, true] {
                if pending && name != "combined75" && name != "high2000" {
                    continue;
                }
                let label = if pending {
                    format!("{name}-pending")
                } else {
                    name.to_owned()
                };
                let initial = if pending {
                    super::residual::saved_cancellation(case, mode).0
                } else {
                    rotation::simulation(mode.hz, mode.fixes, mode.scaling, case).snapshot()
                };
                for (policy_name, policy) in component_policies(mode.hz) {
                    let mut sim = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
                    sim.restore(&initial);
                    let ((samples, _), history) =
                        probe_history::with_component(policy, component, || {
                            collect_samples(sim, mode)
                        });
                    write!(
                        csv,
                        "{component:?},{}",
                        measure(&label, &policy_name, &samples, &history, mode.hz, pending)
                    )
                    .unwrap();
                }
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-probe-history-components.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "same-state, contact-free probe deficit per authored time across actual tick rates"]
fn report_probe_component_loss_rates() {
    use probe_history::{Component, project_component};
    let mut csv = String::from(
        "case,hz,pending,free_travel_rate,mean_travel_rate,rigid_travel_rate,rigid_residual_rate,nonrigid_residual_rate,roll_rate,pitch_rate\n",
    );
    for (name, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let (mut initial, k) = super::residual::saved_cancellation(case, MODES[4]);
        initial.cars[0].body.y -= 4096.0;
        for hz in [20, 21, 60, 120, 240] {
            let mode = Mode { hz, ..MODES[4] };
            let mut sim = rotation::simulation(hz, mode.fixes, mode.scaling, case);
            sim.restore(&initial);
            let phases = contact_trace::capture(|| advance(&mut sim, mode));
            let phase = |name| phases.iter().find(|s| s.stage == name).unwrap();
            let start = phase("probe_start");
            let free = phase("free");
            let projected = phase("projected");
            let rebuilt = phase("reconstructed");
            assert_eq!(
                free.points, projected.points,
                "no projection in translated control"
            );
            assert_eq!(free.velocity, projected.velocity);
            let residual = std::array::from_fn(|a| {
                let values = std::array::from_fn(|k| free.points[a][k] - rebuilt.points[a][k]);
                let mean = mean(values);
                values.map(|v| v - mean)
            });
            let rigid = project_component(rebuilt.points, residual, Component::Rigid);
            let deformation = project_component(rebuilt.points, residual, Component::Deformation);
            let h = f64::from(crate::race::LEGACY_UPDATES_PER_SECOND) / f64::from(hz);
            let rate = |v: f32| f64::from(v) / h;
            let travel = std::array::from_fn(|k| free.points[1][k] - start.points[1][k]);
            writeln!(
                csv,
                "{name},{hz},{k},{},{},{},{},{},{},{}",
                rate(travel[k]),
                rate(mean(travel)),
                rate(rebuilt.points[1][k] - start.points[1][k]),
                rate(rigid[1][k]),
                rate(deformation[1][k]),
                difference(start.pose[0].into(), rebuilt.pose[0].into()) / h,
                difference(start.pose[1].into(), rebuilt.pose[1].into()) / h
            )
            .unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-probe-component-loss-rates.csv"),
        csv,
    )
    .unwrap();
}

pub(super) fn component_policies(hz: u32) -> Vec<(String, Policy)> {
    let mut policies = probe_history::policies();
    policies.push((
        "relaxed".into(),
        Policy::Relaxed {
            elapsed: crate::race::LEGACY_UPDATES_PER_SECOND / f32::from(u16::try_from(hz).unwrap()),
        },
    ));
    policies
}

#[test]
#[ignore = "source-step relaxation as an alternative to a separate probe reset clock"]
fn report_relaxed_probe_history_rates() {
    use probe_history::Component;
    let mut csv = String::from(
        "hz,component,case,policy,first_contact_ms,last_initial_ms,mean_channel_rises,peak_rise_cm,initial_roll_travel,initial_pitch_travel,max_angle_step,max_probe_reset_cm,max_residual_cm,max_applied_cm\n",
    );
    for hz in [21, 60, 120, 240] {
        let mode = Mode { hz, ..MODES[4] };
        for component in [Component::All, Component::Rigid, Component::Deformation] {
            let policy = component_policies(hz).pop().unwrap().1;
            for (name, case) in selected() {
                let sim = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
                let ((samples, _), history) =
                    probe_history::with_component(policy, component, || collect_samples(sim, mode));
                write!(
                    csv,
                    "{hz},{component:?},{}",
                    measure(name, "relaxed", &samples, &history, hz, false)
                )
                .unwrap();
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-probe-relaxed-rates.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "free angular geometry consistency for source-step probe relaxation"]
fn report_probe_history_angle_landings() {
    use probe_history::Transport;
    let mut csv = String::from(
        "hz,case,policy,first_contact_ms,last_initial_ms,mean_channel_rises,peak_rise_cm,initial_roll_travel,initial_pitch_travel,max_angle_step,max_probe_reset_cm,max_residual_cm,max_applied_cm\n",
    );
    for hz in [21, 60, 120, 240] {
        let mode = Mode { hz, ..MODES[4] };
        let policy = component_policies(hz).pop().unwrap().1;
        for (name, case) in selected() {
            let sim = rotation::simulation(hz, mode.fixes, mode.scaling, case);
            let ((samples, _), history) =
                probe_history::with_probe_angles(policy, Transport::World, || {
                    collect_samples(sim, mode)
                });
            write!(
                csv,
                "{hz},{}",
                measure(name, "probe-angles", &samples, &history, hz, false)
            )
            .unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-probe-history-angle-landings.csv"),
        csv,
    )
    .unwrap();
}
