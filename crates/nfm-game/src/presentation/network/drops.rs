//! Recent local rejections, independent of the optional diagnostics overlay.
use crate::{
    input::Prompts,
    presentation::AuxiliaryHud,
    race::{Race, RaceUi},
};
use bevy::prelude::*;
use std::time::Duration;

const HOLD: Duration = Duration::from_secs(3);

#[derive(Component, Default)]
pub(in crate::presentation) struct Notice {
    previous: Option<(u32, u64)>,
    last_drop: Option<Duration>,
}

impl Notice {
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
    commands.spawn((
        Notice::default(),
        AuxiliaryHud,
        Text::default(),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.82, 0.2)),
        BackgroundColor(Color::srgba(0.02, 0.025, 0.04, 0.92)),
        Visibility::Hidden,
        GlobalZIndex(25),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(crate::display::STATUS_HUD_CLEARANCE),
            right: px(22),
            width: px(350),
            padding: UiRect::all(px(12)),
            ..default()
        },
    ));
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
    mut notices: Query<(&mut Notice, &mut Text, &mut Visibility)>,
) {
    let total = if race.error.is_none()
        && race.mode.ready()
        && !race.is_finished()
        && !race.is_spectator()
        && !race.local_wasted()
    {
        race.mode.diagnostics().and_then(|d| d.dropped_ticks)
    } else {
        None
    };
    for (mut notice, mut text, mut visibility) in &mut notices {
        let recent = notice.observe(race.current.race.restart.round, total, time.elapsed());
        visibility.set_if_neq(if recent && !ui.is_open() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if recent {
            let hint = prompts.action(crate::input::PromptAction::Details);
            text.set_if_neq(Text::new(format!(
                "INPUTS DROPPED\nSome controls were rejected by the server.\n{hint}: network details"
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_drops_extend_the_notice_but_cumulative_totals_do_not() {
        let mut notice = Notice::default();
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
        let mut notice = Notice::default();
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
