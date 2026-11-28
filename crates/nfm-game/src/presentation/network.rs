//! Local network feedback, separate from simulation and race result state.
mod drops;
use bevy::prelude::*;
pub(super) use drops::{reset as reset_notice, spawn, update};
use nfm_net::diagnostics::Diagnostics;
use std::fmt::Write as _;

#[derive(Resource, Default)]
pub(super) struct DisplayOptions {
    pub details: bool,
}

pub(super) fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<crate::input::ControllerInput>,
    ui: Res<crate::race::RaceUi>,
    mut options: ResMut<DisplayOptions>,
) {
    if keys.just_pressed(KeyCode::F3)
        || (!ui.is_open() && controller.just_pressed_action(crate::input::PromptAction::Details))
    {
        options.details = !options.details;
    }
}

pub(super) fn status(diagnostics: &Diagnostics, details: bool) -> String {
    let pings = diagnostics
        .connections
        .iter()
        .map(|connection| {
            let name = connection.player.map_or_else(
                || "Server".into(),
                |player| format!("P{}", u16::from(player) + 1),
            );
            let ping = connection
                .ping_ms
                .map_or_else(|| "measuring...".into(), |ms| format!("{ms} ms"));
            if connection.interrupted {
                format!("{name}: interrupted")
            } else {
                format!("{name}: {ping}")
            }
        })
        .collect::<Vec<_>>()
        .join(" | ");
    let mut status = format!("RTT {pings}");
    if let Some(dropped) = diagnostics.dropped_ticks {
        let _ = write!(status, " | Dropped ticks: {dropped}");
    }
    if diagnostics.waiting {
        status.push_str("\nWaiting for network inputs...");
    }
    if details {
        let _ = write!(
            status,
            "\nConfirmation lag: {} ms | Rollbacks: {} | Replayed ticks: {}",
            diagnostics.confirmation_lag_ms, diagnostics.rollbacks, diagnostics.replayed_frames
        );
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_net::diagnostics::Connection;
    #[test]
    fn feedback_distinguishes_warmup_ping_confirmation_and_stalls() {
        let mut diagnostics = Diagnostics {
            connections: vec![Connection {
                player: Some(1),
                ping_ms: None,
                interrupted: false,
            }],
            confirmation_lag_ms: 150,
            ..Default::default()
        };
        assert!(status(&diagnostics, false).contains("P2: measuring"));
        diagnostics.connections[0].ping_ms = Some(42);
        diagnostics.waiting = true;
        let text = status(&diagnostics, true);
        assert!(text.contains("P2: 42 ms"));
        assert!(!text.contains("Dropped ticks"));
        assert!(!status(&diagnostics, false).contains("Dropped ticks"));
        assert!(text.contains("Waiting for network inputs"));
        assert!(text.contains("Confirmation lag: 150 ms"));
    }
    #[test]
    fn authoritative_dropped_ticks_remain_visible_even_at_zero() {
        let mut diagnostics = Diagnostics {
            dropped_ticks: Some(0),
            ..Default::default()
        };
        for details in [false, true] {
            assert!(status(&diagnostics, details).contains("Dropped ticks: 0"));
        }
        diagnostics.dropped_ticks = Some(3);
        assert!(status(&diagnostics, false).contains("Dropped ticks: 3"));
    }
}
