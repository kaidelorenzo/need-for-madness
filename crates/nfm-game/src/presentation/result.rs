//! Disposable in-race result presentation derived from authoritative snapshots.
use crate::{
    input::{FixedInputIconText, InputIconFonts, PromptAction, Prompts},
    race::{Race, RaceSettings},
};
use bevy::{color::Alpha, prelude::*, text::FontSource};
use nfm_sim::{
    definition::RaceDefinition,
    race::{Outcome, PlayerId, Snapshot, Victory},
};

const TITLE_SIZE: f32 = 64.0;
const DETAIL_SIZE: f32 = 26.0;
const VICTORY: &str = "VICTORY";
const ELIMINATION_VICTORY: &str = "YOU WASTED 'EM!";
const WASTED: &str = "WASTED";
const FINISHED: &str = "FINISHED";
const RACE_OVER: &str = "RACE OVER";
const NO_SURVIVORS: &str = "NO SURVIVORS";
const ELIMINATED: &str = "Your car has been eliminated.";
const DNF_TIME: &str = "Elapsed (DNF)";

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
    (
        &'static mut Text,
        &'static mut TextColor,
        &'static mut TextShadow,
    ),
    (With<ResultTitle>, Without<ResultDetail>),
>;
type DetailQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Text, &'static mut TextColor),
    (With<ResultDetail>, Without<ResultTitle>),
>;

pub(super) fn prepare(commands: &mut ChildSpawnerCommands) {
    // Rasterize the large title glyphs before the first visible frame. The
    // live result panel begins without a title while the outcome is unknown.
    commands.spawn((
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        TextLayout::no_wrap(),
        Text::new(
            [
                VICTORY,
                ELIMINATION_VICTORY,
                FINISHED,
                RACE_OVER,
                NO_SURVIVORS,
            ]
            .join(" "),
        ),
        TextFont::from_font_size(TITLE_SIZE),
    ));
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
                TextFont::from_font_size(TITLE_SIZE),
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
                TextFont::from_font_size(DETAIL_SIZE),
                TextColor(Color::NONE),
                TextLayout::justify(Justify::Center),
            ));
            super::standings::spawn(panel);
        });
}

pub(super) fn warm_detail(
    mut commands: Commands,
    hud: Single<Entity, With<super::RaceHudLayer>>,
    prompts: Res<Prompts>,
    fonts: Option<Res<InputIconFonts>>,
) {
    // The first elimination also introduces the timing digits and the
    // current device's Continue glyph at the result font size.
    for style in prompts.styles() {
        let font = fonts
            .as_deref()
            .map_or_else(FontSource::default, |fonts| fonts.source(style));
        commands.spawn((
            ChildOf(*hud),
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            TextLayout::no_wrap(),
            Text::new(format!(
                "{ELIMINATED} {} {}",
                continue_hint(style),
                result_times("--", DNF_TIME, "0123456789"),
            )),
            TextFont {
                font,
                ..TextFont::from_font_size(DETAIL_SIZE)
            },
            FixedInputIconText,
        ));
    }
}

pub(super) fn reset(mut overlays: Query<&mut ResultOverlay>) {
    for mut overlay in &mut overlays {
        *overlay = ResultOverlay::default();
    }
}

pub(super) fn animate(
    race: Res<Race>,
    roster: Option<Res<RaceSettings>>,
    (campaign, lobby): (
        Option<Res<crate::menu::ActiveCampaign>>,
        Option<Res<crate::menu::LobbySession>>,
    ),
    (time, prompts, theme): (
        Res<Time>,
        Res<crate::input::Prompts>,
        Res<crate::menu::theme::Theme>,
    ),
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
    let Ok((mut title, mut title_color, mut shadow)) = titles.single_mut() else {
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
    let result_detail = if snapshot.race.outcome.is_finished()
        || matches!(race.mode, crate::race::Mode::Offline(_))
    {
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
        let hint = match lobby.as_deref().filter(|lobby| lobby.error().is_none()) {
            Some(lobby) if lobby.is_host() => {
                format!("{}: return to lobby", prompts.action(PromptAction::Select))
            }
            Some(_) => "Waiting for the host to return to the lobby".into(),
            None => continue_hint(*prompts),
        };
        format!("{}\n{hint}", custom.unwrap_or(&message.detail))
    } else {
        message.detail.clone()
    };
    let timing = race
        .mode
        .player()
        .and_then(|id| snapshot.cars.get(id))
        .map(|car| {
            let progress = &car.progress;
            let elapsed = progress.elapsed_ticks;
            result_times(
                &progress.best_lap_ticks.map_or_else(
                    || "--".into(),
                    |ticks| time_label(ticks, race.definition.tick_hz()),
                ),
                if progress.finished_at.is_some() {
                    "Race time"
                } else {
                    DNF_TIME
                },
                &time_label(elapsed, race.definition.tick_hz()),
            )
        });
    detail.set_if_neq(Text::new(timing.map_or_else(
        || result_detail.clone(),
        |timing| format!("{result_detail}\n{timing}"),
    )));
    let accent = message.accent;
    overlay.elapsed += time.delta_secs().min(0.05);
    let fade = smoothstep((overlay.elapsed / 0.35).clamp(0.0, 1.0));
    node.display = Display::Flex;
    let surface = theme.surface(Color::srgba(0.015, 0.02, 0.035, 0.68));
    background.0 = surface.with_alpha(surface.alpha() * fade);
    title_color.0 = theme.ink(accent).with_alpha(fade);
    shadow.color = theme.shadow(Color::BLACK.with_alpha(0.85 * fade));
    detail_color.0 = theme.ink(Color::WHITE).with_alpha(fade * 0.95);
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
            VICTORY,
            "You crossed the finish first.".into(),
            Color::srgb(1.0, 0.78, 0.12),
        ),
        ResultKey::Victory(Victory::Elimination) => (
            ELIMINATION_VICTORY,
            "You are the last car running.".into(),
            Color::srgb(1.0, 0.78, 0.12),
        ),
        ResultKey::Wasted(Outcome::Draw) => (
            WASTED,
            "No cars survived.".into(),
            Color::srgb(1.0, 0.16, 0.08),
        ),
        ResultKey::Wasted(Outcome::Won { player, by }) => (
            WASTED,
            winner_detail(
                super::identity::roster_label(definition, usize::from(player.0), car_keys),
                by,
            ),
            Color::srgb(1.0, 0.16, 0.08),
        ),
        ResultKey::Wasted(Outcome::Racing) => {
            (WASTED, ELIMINATED.into(), Color::srgb(1.0, 0.16, 0.08))
        }
        ResultKey::Finished(rank) => (
            FINISHED,
            format!("Position {rank} of {cars}"),
            Color::srgb(0.15, 0.85, 1.0),
        ),
        ResultKey::OpponentWon(player, by) => (
            RACE_OVER,
            winner_detail(
                super::identity::roster_label(definition, usize::from(player.0), car_keys),
                by,
            ),
            Color::srgb(1.0, 0.48, 0.12),
        ),
        ResultKey::Draw => (
            NO_SURVIVORS,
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

fn time_label(ticks: u32, hz: u32) -> String {
    let millis = u64::from(ticks) * 1000 / u64::from(hz);
    format!(
        "{:02}:{:02}.{:03}",
        millis / 60_000,
        millis / 1000 % 60,
        millis % 1000
    )
}

fn continue_hint(prompts: Prompts) -> String {
    format!("{}: continue", prompts.action(PromptAction::Select))
}

fn result_times(best_lap: &str, status: &str, elapsed: &str) -> String {
    format!("Best lap: {best_lap}    {status}: {elapsed}")
}

fn smoothstep(value: f32) -> f32 {
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_derived_from_ticks_without_wall_clock_drift() {
        assert_eq!(time_label(120, 120), "00:01.000");
        assert_eq!(time_label(1261, 21), "01:00.047");
    }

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
