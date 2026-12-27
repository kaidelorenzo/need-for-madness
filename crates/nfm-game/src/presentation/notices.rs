//! Race warnings share one stack above the optional counter and audio status.
use super::{AuxiliaryHud, network};
use crate::race::{Race, RaceUi};
use bevy::prelude::*;
use std::time::Duration;

pub(super) fn spawn(root: &mut ChildSpawnerCommands) {
    root.spawn((
        AuxiliaryHud,
        bevy::picking::Pickable::IGNORE,
        GlobalZIndex(25),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(crate::display::STATUS_HUD_CLEARANCE),
            right: px(22),
            width: px(350),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            ..default()
        },
    ))
    .with_children(|stack| {
        card(
            stack,
            crate::display::LowFps,
            "LOW FPS\nTry a smaller window or lower MSAA in Settings.",
        );
        card(
            stack,
            Backlog::default(),
            "SIMULATION FALLING BEHIND\nControls may feel delayed. Try fewer opponents next race.",
        );
        network::spawn(stack);
    });
}

pub(super) fn card(stack: &mut ChildSpawnerCommands, marker: impl Component, message: &str) {
    stack.spawn((
        marker,
        bevy::picking::Pickable::IGNORE,
        Text::new(message),
        TextFont::from_font_size(18.0),
        crate::menu::theme::text(Color::srgb(1.0, 0.82, 0.2)),
        crate::menu::theme::panel(Color::srgba(0.02, 0.025, 0.04, 0.92)),
        Node {
            display: Display::None,
            padding: UiRect::all(px(12)),
            ..default()
        },
    ));
}

pub(crate) fn show(mut node: Mut<Node>, visible: bool) {
    let display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != display {
        node.display = display;
    }
}

/// A spike starts a timer. Recovery must also persist before hiding the notice.
#[derive(Default)]
pub(super) struct Sustained {
    round: Option<u32>,
    since: Option<Duration>,
    visible: bool,
}

impl Sustained {
    pub(super) fn observe(
        &mut self,
        round: u32,
        issue: Option<bool>,
        now: Duration,
        delay: Duration,
    ) -> bool {
        if self.round != Some(round) || issue.is_none() {
            *self = Self {
                round: Some(round),
                ..Self::default()
            };
        }
        if issue == Some(!self.visible) {
            let since = *self.since.get_or_insert(now);
            let threshold = if self.visible {
                Duration::from_secs(2)
            } else {
                delay
            };
            if now.saturating_sub(since) >= threshold {
                self.visible = !self.visible;
                self.since = None;
            }
        } else {
            self.since = None;
        }
        self.visible
    }
}

#[derive(Component, Default)]
pub(super) struct Backlog(Sustained);

fn behind(queued: usize, hz: u32) -> bool {
    // One pending Step command represents one fixed tick.
    queued >= hz.div_ceil(10) as usize
}

pub(super) fn simulation(
    race: Option<Res<Race>>,
    ui: Res<RaceUi>,
    time: Res<Time<Real>>,
    mut cards: Query<(&mut Backlog, &mut Node)>,
) {
    let active = race.as_ref().filter(|race| {
        !ui.is_open() && race.error.is_none() && race.mode.ready() && !race.is_finished()
    });
    let issue = active.and_then(|race| {
        race.background_performance()
            .map(|stats| behind(stats.queued_commands, race.definition.tick_hz()))
    });
    let round = active.map_or(0, |race| race.current.race.restart.round);
    for (mut backlog, node) in &mut cards {
        let visible = backlog
            .0
            .observe(round, issue, time.elapsed(), Duration::from_millis(500));
        show(node, visible);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_share_one_stack_and_hidden_cards_take_no_space() {
        let mut app = App::new();
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(spawn);
        });
        app.update();
        let world = app.world_mut();
        let (stack, children) = world
            .query_filtered::<(&Node, &Children), With<AuxiliaryHud>>()
            .single(world)
            .unwrap();
        assert_eq!(stack.flex_direction, FlexDirection::Column);
        let [fps, backlog, network] = **children else {
            panic!("expected three race warning cards")
        };
        for card in [fps, backlog, network] {
            assert_eq!(world.get::<Node>(card).unwrap().display, Display::None);
            assert_eq!(world.get::<TextColor>(card), world.get::<TextColor>(fps));
        }
        show(world.get_mut::<Node>(fps).unwrap(), true);
        show(world.get_mut::<Node>(network).unwrap(), true);
        assert_eq!(world.get::<Node>(fps).unwrap().display, Display::Flex);
        assert_eq!(world.get::<Node>(backlog).unwrap().display, Display::None);
        assert_eq!(world.get::<Node>(network).unwrap().display, Display::Flex);
    }

    #[test]
    fn backlog_threshold_tracks_a_tenth_of_a_second() {
        for (hz, limit) in [(21, 3), (60, 6), (120, 12), (240, 24)] {
            assert!(!behind(limit - 1, hz));
            assert!(behind(limit, hz));
        }
    }

    #[test]
    fn spikes_recovery_and_restarts_do_not_leave_stale_warnings() {
        let mut state = Sustained::default();
        let mut sample = |round, issue, ms| {
            state.observe(
                round,
                issue,
                Duration::from_millis(ms),
                Duration::from_millis(500),
            )
        };
        assert!(!sample(0, Some(true), 0));
        assert!(!sample(0, Some(false), 400));
        assert!(!sample(0, Some(true), 500));
        assert!(sample(0, Some(true), 1000));
        assert!(sample(0, Some(false), 1100));
        assert!(sample(0, Some(false), 3099));
        assert!(!sample(0, Some(false), 3100));
        assert!(!sample(0, Some(true), 3200));
        assert!(!sample(1, Some(true), 3800));
        assert!(sample(1, Some(true), 4300));
        assert!(!sample(1, None, 4400));
    }
}
