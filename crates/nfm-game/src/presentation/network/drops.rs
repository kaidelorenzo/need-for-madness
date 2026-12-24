//! Network warnings are independent of the optional diagnostics overlay.
use crate::{
    input::Prompts,
    presentation::notices,
    race::{Race, RaceUi},
};
use bevy::prelude::*;
use std::time::Duration;

const HOLD: Duration = Duration::from_secs(3);

#[derive(Component, Default)]
pub(in crate::presentation) struct Notice {
    latency: notices::Sustained,
    drops: Drops,
    displayed: Option<(&'static str, Prompts)>,
}

#[derive(Default)]
struct Drops {
    previous: Option<(u32, u64)>,
    last_drop: Option<Duration>,
}

impl Drops {
    fn observe(&mut self, round: u32, total: Option<u64>, now: Duration) -> bool {
        let Some(total) = total else {
            *self = Self::default();
            return false;
        };
        match self.previous {
            Some((previous_round, previous)) if previous_round == round && total >= previous => {
                if total > previous {
                    self.last_drop = Some(now);
                }
            }
            // Establish a baseline on join/restart; historical drops must not
            // look like a new connection problem. A reset counter starts fresh.
            _ => self.last_drop = None,
        }
        self.previous = Some((round, total));
        self.last_drop
            .is_some_and(|last| now.saturating_sub(last) < HOLD)
    }
}

pub(in crate::presentation) fn spawn(commands: &mut ChildSpawnerCommands) {
    notices::card(commands, Notice::default(), "");
}

pub(in crate::presentation) fn reset(mut notices: Query<&mut Notice>) {
    for mut notice in &mut notices {
        *notice = Notice::default();
    }
}

pub(in crate::presentation) fn update(
    race: Res<Race>,
    time: Res<Time<Real>>,
    prompts: Res<Prompts>,
    ui: Res<RaceUi>,
    mut notices: Query<(&mut Notice, &mut Text, &mut Node)>,
) {
    let diagnostics = if race.error.is_none()
        && race.mode.ready()
        && !race.is_finished()
        && !race.is_spectator()
        && !race.local_wasted()
    {
        race.mode.diagnostics()
    } else {
        None
    };
    let round = race.current.race.restart.round;
    let total = diagnostics.as_ref().and_then(|d| d.dropped_ticks);
    let latency = diagnostics
        .as_ref()
        .filter(|_| !ui.is_open())
        .and_then(high_ping);
    for (mut notice, mut text, node) in &mut notices {
        let recent = notice.drops.observe(round, total, time.elapsed());
        let slow = notice
            .latency
            .observe(round, latency, time.elapsed(), Duration::from_secs(3));
        let message = network_message(recent && !ui.is_open(), slow);
        notices::show(node, message.is_some());
        if let Some(message) = message
            && notice.displayed != Some((message, *prompts))
        {
            let hint = prompts.action(crate::input::PromptAction::Details);
            text.set_if_neq(Text::new(format!("{message}\n{hint}: network details")));
            notice.displayed = Some((message, *prompts));
        }
    }
}

fn high_ping(diagnostics: &nfm_net::diagnostics::Diagnostics) -> Option<bool> {
    diagnostics
        .connections
        .iter()
        .filter(|connection| !connection.interrupted)
        .filter_map(|connection| connection.ping_ms)
        .max()
        .map(|ms| ms >= 150)
}

fn network_message(recent: bool, slow: bool) -> Option<&'static str> {
    // A confirmed rejection takes priority over a general latency warning.
    if recent {
        Some("INPUTS DROPPED\nSome controls were rejected by the server.")
    } else if slow {
        Some("HIGH LATENCY\nNetwork delays may affect this race.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_uses_measured_active_connections_and_yields_to_rejections() {
        use nfm_net::diagnostics::{Connection, Diagnostics};
        let mut diagnostics = Diagnostics::default();
        assert_eq!(high_ping(&diagnostics), None);
        diagnostics.connections.push(Connection {
            player: None,
            ping_ms: None,
            interrupted: false,
        });
        assert_eq!(high_ping(&diagnostics), None);
        diagnostics.connections[0].ping_ms = Some(149);
        assert_eq!(high_ping(&diagnostics), Some(false));
        diagnostics.connections.push(Connection {
            player: Some(1),
            ping_ms: Some(150),
            interrupted: false,
        });
        assert_eq!(high_ping(&diagnostics), Some(true));
        diagnostics.connections[1].interrupted = true;
        assert_eq!(high_ping(&diagnostics), Some(false));
        assert!(
            network_message(true, true)
                .unwrap()
                .starts_with("INPUTS DROPPED")
        );
        assert!(
            network_message(false, true)
                .unwrap()
                .starts_with("HIGH LATENCY")
        );
        assert_eq!(network_message(false, false), None);
    }

    #[test]
    fn new_drops_extend_the_notice_but_cumulative_totals_do_not() {
        let mut notice = Drops::default();
        let seconds = Duration::from_secs;
        assert!(!notice.observe(0, Some(0), seconds(0)));
        assert!(notice.observe(0, Some(1), seconds(1)));
        assert!(notice.observe(0, Some(1), seconds(3)));
        assert!(notice.observe(0, Some(2), seconds(3)));
        assert!(notice.observe(0, Some(2), seconds(5)));
        assert!(!notice.observe(0, Some(2), seconds(6)));
        assert!(!notice.observe(0, Some(2), seconds(60)));
        assert!(notice.observe(0, Some(3), seconds(61)));
    }

    #[test]
    fn join_restart_and_non_authoritative_modes_do_not_show_old_drops() {
        let mut notice = Drops::default();
        let seconds = Duration::from_secs;
        assert!(!notice.observe(0, Some(10), seconds(0)));
        assert!(notice.observe(0, Some(11), seconds(1)));
        assert!(!notice.observe(1, Some(11), seconds(2)));
        assert!(notice.observe(1, Some(12), seconds(3)));
        assert!(!notice.observe(1, None, seconds(4)));
        assert!(!notice.observe(1, Some(12), seconds(5)));
        assert!(notice.observe(1, Some(13), seconds(6)));
        assert!(!notice.observe(1, Some(0), seconds(7)));
    }
}
