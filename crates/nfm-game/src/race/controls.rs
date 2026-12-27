//! Local pause navigation. Online sessions always continue exchanging inputs.
use super::{Mode, Race, RacePhase};
use crate::input::{ControllerInput, RestartRequest};
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum PausePage {
    #[default]
    Closed,
    Menu,
    Controls,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum PauseChoice {
    #[default]
    Resume,
    Restart,
    Controls,
    Lobby,
    MainMenu,
}
impl PauseChoice {
    pub const ALL: [Self; 5] = [
        Self::Resume,
        Self::Restart,
        Self::Controls,
        Self::Lobby,
        Self::MainMenu,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Resume => "Resume",
            Self::Restart => "Request restart",
            Self::Controls => "Controls",
            Self::Lobby => "Return group to lobby",
            Self::MainMenu => "Return to main menu",
        }
    }
}
#[derive(Message, Clone, Copy)]
pub(crate) enum PauseAction {
    Choose(PauseChoice),
    Back,
}
#[derive(Resource, Default)]
pub(crate) struct RaceUi {
    pub page: PausePage,
}
impl RaceUi {
    pub fn is_open(&self) -> bool {
        self.page != PausePage::Closed
    }
    pub fn pauses(&self, race: &Race) -> bool {
        self.is_open() && matches!(race.mode, Mode::Offline(_))
    }
}

pub(crate) fn update(
    (keys, controller, presentation): (
        Res<ButtonInput<KeyCode>>,
        Res<ControllerInput>,
        Option<Res<crate::presentation::PendingPresentation>>,
    ),
    race: Option<Res<Race>>,
    mut ui: ResMut<RaceUi>,
    (mut commands, mut phase): (Commands, ResMut<NextState<RacePhase>>),
    (mut restart, mut actions): (ResMut<RestartRequest>, MessageReader<PauseAction>),
    mut time: ResMut<Time<Virtual>>,
    (mut lobby, settings): (
        Option<ResMut<crate::menu::LobbySession>>,
        Option<ResMut<crate::menu::settings::Panel>>,
    ),
) {
    if settings.as_ref().is_some_and(|s| s.open) {
        return;
    }
    let host = lobby.as_ref().is_some_and(|lobby| lobby.is_host());
    let starting = race.is_none() || presentation.is_some_and(|presentation| !presentation.ready());
    let back = keys.just_pressed(KeyCode::Escape)
        || keys.just_pressed(KeyCode::Backspace)
        || ((starting || ui.is_open())
            && controller.just_pressed_action(crate::input::PromptAction::Back));
    let toggle = controller.just_pressed_action(crate::input::PromptAction::Pause);
    let Some(race) = race.filter(|_| !starting) else {
        if back {
            phase.set(RacePhase::Menu);
        }
        return;
    };
    let local_done =
        matches!(race.mode, Mode::Offline(_))
            && race.current.cars.first().is_some_and(|car| {
                car.physics.is_destroyed() || car.progress.finished_at.is_some()
            });
    if (race.is_finished() || local_done)
        && !ui.is_open()
        && (keys.just_pressed(KeyCode::Enter)
            || controller.just_pressed_action(crate::input::PromptAction::Select))
    {
        time.unpause();
        if let Some(lobby) = lobby.as_deref_mut().filter(|lobby| lobby.error().is_none()) {
            lobby.request_return();
            return;
        }
        if matches!(race.mode, Mode::Offline(_)) {
            commands.insert_resource(crate::menu::ContinueSingleplayer);
        }
        phase.set(RacePhase::Menu);
        return;
    }
    if toggle {
        ui.page = if ui.is_open() {
            PausePage::Closed
        } else {
            PausePage::Menu
        };
    } else if back {
        ui.page = match ui.page {
            PausePage::Menu => PausePage::Closed,
            PausePage::Closed | PausePage::Controls => PausePage::Menu,
        };
    }
    for action in actions.read() {
        match *action {
            PauseAction::Back => {
                ui.page = if ui.page == PausePage::Controls {
                    PausePage::Menu
                } else {
                    PausePage::Closed
                }
            }
            PauseAction::Choose(choice) if ui.page == PausePage::Menu => match choice {
                PauseChoice::Resume => ui.page = PausePage::Closed,
                PauseChoice::Restart => {
                    if race.error.is_none() && race.mode.ready() && !race.is_spectator() {
                        restart.0 = Some(race.current.race.restart.round);
                        ui.page = PausePage::Closed;
                    }
                }
                PauseChoice::Controls => ui.page = PausePage::Controls,
                PauseChoice::Lobby if host => {
                    if let Some(lobby) = lobby.as_deref_mut() {
                        lobby.request_return();
                    }
                }
                PauseChoice::MainMenu => phase.set(RacePhase::Menu),
                PauseChoice::Lobby => {}
            },
            PauseAction::Choose(_) => {}
        }
    }
    if ui.pauses(&race) {
        time.pause();
    } else {
        time.unpause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::StartSequence;
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
    fn world() -> World {
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut world = World::new();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<ControllerInput>();
        world.init_resource::<Time<Virtual>>();
        world.init_resource::<RaceUi>();
        world.init_resource::<Messages<PauseAction>>();
        world.init_resource::<RestartRequest>();
        world.init_resource::<NextState<RacePhase>>();
        world.insert_resource(Race {
            mode: Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: StartSequence::Running,
        });
        world
    }
    fn press(world: &mut World, key: KeyCode) {
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        world.run_system_once(update).unwrap();
        world.resource_mut::<Messages<PauseAction>>().clear();
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
    }
    fn choose(world: &mut World, choice: PauseChoice) {
        world.write_message(PauseAction::Choose(choice));
        world.run_system_once(update).unwrap();
        world.resource_mut::<Messages<PauseAction>>().clear();
    }
    #[test]
    fn controls_are_a_subpage_and_escape_resumes_without_leaving_the_race() {
        let mut world = world();
        press(&mut world, KeyCode::Escape);
        assert!(world.resource::<Time<Virtual>>().is_paused());
        choose(&mut world, PauseChoice::Controls);
        assert_eq!(world.resource::<RaceUi>().page, PausePage::Controls);
        press(&mut world, KeyCode::Escape);
        assert_eq!(world.resource::<RaceUi>().page, PausePage::Menu);
        press(&mut world, KeyCode::Escape);
        assert!(!world.resource::<RaceUi>().is_open());
        assert!(!world.resource::<Time<Virtual>>().is_paused());
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Unchanged
        ));
    }
    #[test]
    fn enter_returns_to_the_menu_only_after_the_race_finishes() {
        let mut world = world();
        press(&mut world, KeyCode::Enter);
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Unchanged
        ));
        world.resource_mut::<Race>().current.race.outcome = nfm_sim::race::Outcome::Won {
            player: nfm_sim::race::PlayerId(0),
            by: nfm_sim::race::Victory::Race,
        };
        press(&mut world, KeyCode::Enter);
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Pending(RacePhase::Menu)
        ));
        assert!(!world.resource::<RaceUi>().is_open());
        assert!(world.contains_resource::<crate::menu::ContinueSingleplayer>());
    }

    #[test]
    fn offline_confirm_continues_after_local_elimination_before_race_end() {
        let mut world = world();
        world.resource_mut::<Race>().current.cars[0].physics.dest = true;
        press(&mut world, KeyCode::Enter);
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Pending(RacePhase::Menu)
        ));
        assert!(world.contains_resource::<crate::menu::ContinueSingleplayer>());
    }

    #[test]
    fn restart_and_return_to_menu_are_explicit_choices() {
        let mut world = world();
        press(&mut world, KeyCode::Escape);
        choose(&mut world, PauseChoice::Restart);
        assert_eq!(world.resource::<RestartRequest>().0, Some(0));
        assert!(!world.resource::<Time<Virtual>>().is_paused());
        press(&mut world, KeyCode::Escape);
        choose(&mut world, PauseChoice::MainMenu);
        assert!(!world.contains_resource::<crate::menu::ContinueSingleplayer>());
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Pending(RacePhase::Menu)
        ));
    }
}
