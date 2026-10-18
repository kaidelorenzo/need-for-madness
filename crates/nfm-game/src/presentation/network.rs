//! Local network feedback, separate from simulation and race result state.
use bevy::prelude::*;
use nfm_net::diagnostics::Diagnostics;
use std::fmt::Write as _;

#[derive(Resource, Default)]
pub(super) struct DisplayOptions {
    pub details: bool,
}

pub(super) fn toggle(keys: Res<ButtonInput<KeyCode>>, mut options: ResMut<DisplayOptions>) {
    if keys.just_pressed(KeyCode::F3) {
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
                .map_or_else(|| "measuring…".into(), |ms| format!("{ms} ms"));
            if connection.interrupted {
                format!("{name}: interrupted")
            } else {
                format!("{name}: {ping}")
            }
        })
        .collect::<Vec<_>>()
        .join(" | ");
    let mut status = format!("RTT {pings} | Dropped ticks: {}", diagnostics.dropped_ticks);
    if diagnostics.waiting {
        status.push_str("\nWaiting for network inputs…");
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
        diagnostics.dropped_ticks = 3;
        diagnostics.waiting = true;
        let text = status(&diagnostics, true);
        assert!(text.contains("P2: 42 ms"));
        assert!(text.contains("Dropped ticks: 3"));
        assert!(status(&diagnostics, false).contains("Dropped ticks: 3"));
        assert!(text.contains("Waiting for network inputs"));
        assert!(text.contains("Confirmation lag: 150 ms"));
    }
}
