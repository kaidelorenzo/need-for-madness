//! Disposable in-race result presentation derived from authoritative snapshots.
use crate::race::{Mode, Race};
use bevy::{color::Alpha, prelude::*};
use nfm_sim::race::{Outcome, PlayerId, Victory};

#[derive(Component, Default)]
pub(super) struct ResultOverlay {
    key: Option<ResultKey>,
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
    time: Res<Time>,
    mut overlays: OverlayQuery,
    mut titles: TitleQuery,
    mut details: DetailQuery,
) {
    let Ok((mut overlay, mut node, mut background, mut transform)) = overlays.single_mut() else {
        return;
    };
    let Some((key, count)) = current_result(&race) else {
        node.display = Display::None;
        overlay.key = None;
        overlay.elapsed = 0.0;
        return;
    };
    let Ok((mut title, mut title_color)) = titles.single_mut() else {
        return;
    };
    let Ok((mut detail, mut detail_color)) = details.single_mut() else {
        return;
    };
    if overlay.key != Some(key) {
        overlay.key = Some(key);
        overlay.elapsed = 0.0;
        let message = message(key, count, &race.definition);
        title.0 = message.title.into();
        detail.0 = message.detail;
    }
    overlay.elapsed += time.delta_secs().min(0.05);
    let fade = smoothstep((overlay.elapsed / 0.35).clamp(0.0, 1.0));
    let message = message(key, count, &race.definition);
    node.display = Display::Flex;
    background.0 = Color::srgba(0.015, 0.02, 0.035, 0.68 * fade);
    title_color.0 = message.accent.with_alpha(fade);
    detail_color.0 = Color::WHITE.with_alpha(fade * 0.95);
    let pulse = if fade < 1.0 {
        1.0 + (1.0 - fade) * 0.2
    } else {
        1.0 + (overlay.elapsed * 2.5).sin() * 0.006
    };
    transform.scale = Vec2::splat(pulse);
}

fn current_result(race: &Race) -> Option<(ResultKey, usize)> {
    let (local, snapshot) = match &race.mode {
        Mode::Offline(_) => (0, &race.current),
        Mode::Network(_) => (
            race.mode.player()?,
            race.mode.session()?.official_snapshot()?,
        ),
    };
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
    .map(|key| (key, snapshot.cars.len()))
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
) -> ResultMessage {
    let (title, detail, accent) = match key {
        ResultKey::Victory(Victory::Race) => (
            "VICTORY",
            "You crossed the finish first.".into(),
            Color::srgb(1.0, 0.78, 0.12),
        ),
        ResultKey::Victory(Victory::Elimination) => (
            "VICTORY",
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
            winner_detail(&definition.label(player), by),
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
            winner_detail(&definition.label(player), by),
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
                )
            )
            .detail,
            "Player 2 is the last car running."
        );
    }
}
