//! Disposable in-race result presentation derived from authoritative snapshots.
use crate::race::{Race, RaceSettings};
use bevy::{color::Alpha, prelude::*};
use nfm_sim::{
    definition::RaceDefinition,
    race::{Outcome, PlayerId, Snapshot, Victory},
};

#[derive(Component, Default)]
pub(super) struct ResultOverlay {
    state: ResultState,
    elapsed: f32,
}

#[derive(Component)]
pub(super) struct ResultTitle;
#[derive(Component)]
pub(super) struct ResultDetail;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResultKey {
    Victory(Victory),
    Wasted(Outcome),
    Finished(usize),
    OpponentWon(PlayerId, Victory),
    Draw,
}

/// Computed presentation belongs to the lifetime of its confirmed race result.
#[derive(Default)]
enum ResultState {
    #[default]
    Racing,
    Active {
        round: u32,
        key: ResultKey,
        message: ResultMessage,
    },
    GameOver {
        round: u32,
        key: ResultKey,
        message: ResultMessage,
        standings: String,
    },
}
impl ResultState {
    fn update(
        &mut self,
        key: ResultKey,
        snapshot: &Snapshot,
        definition: &RaceDefinition,
        cars: &[String],
    ) -> bool {
        let finished = snapshot.race.outcome.is_finished();
        let round = snapshot.race.restart.round;
        let unchanged = match self {
            Self::Racing => false,
            Self::Active {
                key: previous,
                round: previous_round,
                ..
            } => *previous == key && *previous_round == round && !finished,
            Self::GameOver {
                key: previous,
                round: previous_round,
                ..
            } => *previous == key && *previous_round == round && finished,
        };
        if unchanged {
            return false;
        }
        let message = message(key, snapshot.cars.len(), definition, cars);
        *self = if finished {
            Self::GameOver {
                round,
                key,
                message,
                standings: super::standings::classification(snapshot, definition, cars),
            }
        } else {
            Self::Active {
                round,
                key,
                message,
            }
        };
        true
    }
    fn message(&self) -> Option<&ResultMessage> {
        match self {
            Self::Active { message, .. } | Self::GameOver { message, .. } => Some(message),
            Self::Racing => None,
        }
    }
}
impl ResultOverlay {
    pub(super) fn standings(&self) -> Option<(u32, &str)> {
        match &self.state {
            ResultState::GameOver {
                round, standings, ..
            } => Some((*round, standings)),
            _ => None,
        }
    }
}

type OverlayQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut ResultOverlay,
        &'static mut Node,
        &'static mut BackgroundColor,
        &'static mut UiTransform,
    ),
    (Without<ResultTitle>, Without<ResultDetail>),
>;
type TitleQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Text, &'static mut TextColor),
    (With<ResultTitle>, Without<ResultDetail>),
>;
type DetailQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Text, &'static mut TextColor),
    (With<ResultDetail>, Without<ResultTitle>),
>;

pub(super) fn prepare(commands: &mut Commands) {
    commands
        .spawn((
            ResultOverlay::default(),
            super::RacePresentation,
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                top: percent(10),
                width: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::vertical(px(18)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            UiTransform::IDENTITY,
            GlobalZIndex(20),
        ))
        .with_children(|panel| {
            panel.spawn((
                ResultTitle,
                Text::new(""),
                TextFont {
                    font_size: bevy::text::FontSize::Px(64.0),
                    ..default()
                },
                TextColor(Color::NONE),
                TextLayout::justify(Justify::Center),
                TextShadow {
                    offset: Vec2::splat(4.0),
                    color: Color::srgba(0.0, 0.0, 0.0, 0.85),
                },
            ));
            panel.spawn((
                ResultDetail,
                Text::new(""),
                TextFont {
                    font_size: bevy::text::FontSize::Px(26.0),
                    ..default()
                },
                TextColor(Color::NONE),
                TextLayout::justify(Justify::Center),
            ));
            super::standings::spawn(panel);
        });
}

pub(super) fn animate(
    race: Res<Race>,
    (roster, campaign): (
        Option<Res<RaceSettings>>,
        Option<Res<crate::menu::ActiveCampaign>>,
    ),
    time: Res<Time>,
    prompts: Res<crate::input::Prompts>,
    mut overlays: OverlayQuery,
    mut titles: TitleQuery,
    mut details: DetailQuery,
) {
    let Ok((mut overlay, mut node, mut background, mut transform)) = overlays.single_mut() else {
        return;
    };
    let Some((key, snapshot)) = current_result(&race) else {
        node.display = Display::None;
        overlay.state = ResultState::Racing;
        overlay.elapsed = 0.0;
        return;
    };
    let Ok((mut title, mut title_color)) = titles.single_mut() else {
        return;
    };
    let Ok((mut detail, mut detail_color)) = details.single_mut() else {
        return;
    };
    if overlay.state.update(
        key,
        snapshot,
        &race.definition,
        roster
            .as_ref()
            .map_or(&[], |settings| settings.options.cars.as_slice()),
    ) {
        overlay.elapsed = 0.0;
        let message = overlay
            .state
            .message()
            .expect("visible result has a message");
        title.0 = message.title.into();
    }
    let message = overlay
        .state
        .message()
        .expect("visible result has a message");
    detail.set_if_neq(Text::new(if snapshot.race.outcome.is_finished() {
        let custom = campaign
            .as_ref()
            .map(|c| {
                if matches!(snapshot.race.outcome,Outcome::Won {player,..} if player.0==0) {
                    &c.messages().win
                } else {
                    &c.messages().loss
                }
            })
            .filter(|s| !s.is_empty());
        format!(
            "{}\n{}: continue",
            custom.unwrap_or(&message.detail),
            prompts.select()
        )
    } else {
        message.detail.clone()
    }));
    overlay.elapsed += time.delta_secs().min(0.05);
    let fade = smoothstep((overlay.elapsed / 0.35).clamp(0.0, 1.0));
    let accent = overlay
        .state
        .message()
        .expect("visible result has a message")
        .accent;
    node.display = Display::Flex;
    background.0 = Color::srgba(0.015, 0.02, 0.035, 0.68 * fade);
    title_color.0 = accent.with_alpha(fade);
    detail_color.0 = Color::WHITE.with_alpha(fade * 0.95);
    let pulse = if fade < 1.0 {
        1.0 + (1.0 - fade) * 0.2
    } else {
        1.0 + (overlay.elapsed * 2.5).sin() * 0.006
    };
    transform.scale = Vec2::splat(pulse);
}

fn current_result(race: &Race) -> Option<(ResultKey, &Snapshot)> {
    if race.is_spectator() {
        let snapshot = race.official_snapshot()?;
        return match snapshot.race.outcome {
            Outcome::Won { player, by } => Some((ResultKey::OpponentWon(player, by), snapshot)),
            Outcome::Draw => Some((ResultKey::Draw, snapshot)),
            Outcome::Racing => None,
        };
    }
    let local = race.mode.player().unwrap_or(0);
    let snapshot = race.official_snapshot()?;
    let car = snapshot.cars.get(local)?;
    let rank = snapshot
        .race
        .standings
        .iter()
        .position(|id| *id == car.id)
        .map_or(1, |index| index + 1);
    result_key(
        snapshot.race.outcome,
        car.id,
        car.physics.is_destroyed(),
        car.progress.finished_at.is_some(),
        rank,
    )
    .map(|key| (key, snapshot))
}

fn result_key(
    outcome: Outcome,
    local: PlayerId,
    destroyed: bool,
    finished: bool,
    rank: usize,
) -> Option<ResultKey> {
    if let Outcome::Won { player, by } = outcome
        && player == local
    {
        return Some(ResultKey::Victory(by));
    }
    if destroyed {
        return Some(ResultKey::Wasted(outcome));
    }
    if finished {
        return Some(ResultKey::Finished(rank));
    }
    match outcome {
        Outcome::Racing => None,
        Outcome::Draw => Some(ResultKey::Draw),
        Outcome::Won { player, by } => Some(ResultKey::OpponentWon(player, by)),
    }
}

struct ResultMessage {
    title: &'static str,
    detail: String,
    accent: Color,
}

fn message(
    key: ResultKey,
    cars: usize,
    definition: &nfm_sim::definition::RaceDefinition,
    car_keys: &[String],
) -> ResultMessage {
    let (title, detail, accent) = match key {
        ResultKey::Victory(Victory::Race) => (
            "VICTORY",
            "You crossed the finish first.".into(),
            Color::srgb(1.0, 0.78, 0.12),
        ),
        ResultKey::Victory(Victory::Elimination) => (
            "YOU WASTED 'EM!",
            "You are the last car running.".into(),
            Color::srgb(1.0, 0.78, 0.12),
        ),
        ResultKey::Wasted(Outcome::Draw) => (
            "WASTED",
            "No cars survived.".into(),
            Color::srgb(1.0, 0.16, 0.08),
        ),
        ResultKey::Wasted(Outcome::Won { player, by }) => (
            "WASTED",
            winner_detail(
                super::identity::roster_label(definition, usize::from(player.0), car_keys),
                by,
            ),
            Color::srgb(1.0, 0.16, 0.08),
        ),
        ResultKey::Wasted(Outcome::Racing) => (
            "WASTED",
            "Your car has been eliminated.".into(),
            Color::srgb(1.0, 0.16, 0.08),
        ),
        ResultKey::Finished(rank) => (
            "FINISHED",
            format!("Position {rank} of {cars}"),
            Color::srgb(0.15, 0.85, 1.0),
        ),
        ResultKey::OpponentWon(player, by) => (
            "RACE OVER",
            winner_detail(
                super::identity::roster_label(definition, usize::from(player.0), car_keys),
                by,
            ),
            Color::srgb(1.0, 0.48, 0.12),
        ),
        ResultKey::Draw => (
            "NO SURVIVORS",
            "The race ends in a draw.".into(),
            Color::srgb(0.82, 0.86, 0.92),
        ),
    };
    ResultMessage {
        title,
        detail,
        accent,
    }
}

fn winner_detail(name: &str, by: Victory) -> String {
    let reason = match by {
        Victory::Race => "finished first",
        Victory::Elimination => "is the last car running",
    };
    format!("{name} {reason}.")
}

fn smoothstep(value: f32) -> f32 {
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_round_invalidates_an_identical_waste_message() {
        let definition = RaceDefinition::practice(nfm_sim::roster::PlayerCount::default());
        let mut snapshot = nfm_sim::race::Simulation::from_definition(&definition).snapshot();
        let key = ResultKey::Wasted(Outcome::Racing);
        let mut state = ResultState::default();
        assert!(state.update(key, &snapshot, &definition, &[]));
        assert!(!state.update(key, &snapshot, &definition, &[]));
        snapshot.race.restart.round += 1;
        assert!(state.update(key, &snapshot, &definition, &[]));
    }

    #[test]
    fn completed_result_owns_standings_until_the_next_round() {
        let definition = RaceDefinition::practice(nfm_sim::roster::PlayerCount::default());
        let mut snapshot = nfm_sim::race::Simulation::from_definition(&definition).snapshot();
        snapshot.race.outcome = Outcome::Won {
            player: PlayerId(0),
            by: Victory::Race,
        };
        let key = ResultKey::Victory(Victory::Race);
        let mut result = ResultOverlay::default();
        assert!(result.state.update(key, &snapshot, &definition, &[]));
        let text = result.standings().unwrap().1.as_ptr();
        snapshot.frame += 1;
        assert!(!result.state.update(key, &snapshot, &definition, &[]));
        assert_eq!(result.standings().unwrap().1.as_ptr(), text);
        snapshot.race.restart.round += 1;
        assert!(result.state.update(key, &snapshot, &definition, &[]));
        assert_eq!(result.standings().unwrap().0, 1);
        result.state = ResultState::Racing;
        assert!(result.standings().is_none());
    }

    #[test]
    fn local_victory_takes_priority_over_finish_and_damage() {
        assert_eq!(
            result_key(
                Outcome::Won {
                    player: PlayerId(0),
                    by: Victory::Race,
                },
                PlayerId(0),
                true,
                true,
                1,
            ),
            Some(ResultKey::Victory(Victory::Race))
        );
    }

    #[test]
    fn destruction_retains_the_authoritative_outcome_context() {
        let outcome = Outcome::Won {
            player: PlayerId(1),
            by: Victory::Elimination,
        };
        assert_eq!(
            result_key(outcome, PlayerId(0), true, false, 2),
            Some(ResultKey::Wasted(outcome))
        );
        assert_eq!(
            message(
                ResultKey::Wasted(outcome),
                2,
                &nfm_sim::definition::RaceDefinition::practice(
                    nfm_sim::roster::PlayerCount::new(2).unwrap()
                ),
                &[],
            )
            .detail,
            "Player 2 is the last car running."
        );
    }
}
