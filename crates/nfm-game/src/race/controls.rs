//! Local pause navigation. Online sessions always continue exchanging inputs.
use super::{Mode, Race, RacePhase};
use crate::input::{ControllerInput, RestartRequest};
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PausePage {
    #[default]
    Closed,
    Menu,
    Controls,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PauseChoice {
    #[default]
    Resume,
    Restart,
    Controls,
    Settings,
    Lobby,
    MainMenu,
}
impl PauseChoice {
    pub const ALL: [Self; 6] = [
        Self::Resume,
        Self::Restart,
        Self::Controls,
        Self::Settings,
        Self::Lobby,
        Self::MainMenu,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Resume => "Resume",
            Self::Restart => "Request restart",
            Self::Controls => "Controls",
            Self::Settings => "Settings",
            Self::Lobby => "Return group to lobby",
            Self::MainMenu => "Return to main menu",
        }
    }
    fn cycle(self, next: bool) -> Self {
        let index = Self::ALL.iter().position(|choice| *choice == self).unwrap();
        Self::ALL[(index + if next { 1 } else { Self::ALL.len() - 1 }) % Self::ALL.len()]
    }
}
#[derive(Resource, Default)]
pub(crate) struct RaceUi {
    pub page: PausePage,
    pub selected: PauseChoice,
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
    (keys, controller): (Res<ButtonInput<KeyCode>>, Res<ControllerInput>),
    race: Option<Res<Race>>,
    mut ui: ResMut<RaceUi>,
    mut phase: ResMut<NextState<RacePhase>>,
    mut restart: ResMut<RestartRequest>,
    mut time: ResMut<Time<Virtual>>,
    (mut lobby, mut settings): (
        Option<ResMut<crate::menu::LobbySession>>,
        Option<ResMut<crate::menu::settings::Panel>>,
    ),
) {
    if settings.as_ref().is_some_and(|s| s.open) {
        return;
    }
    let host = lobby.as_ref().is_some_and(|lobby| lobby.is_host());
    let back = keys.just_pressed(KeyCode::Escape)
        || keys.just_pressed(KeyCode::Backspace)
        || controller.just_pressed(GamepadButton::East);
    let toggle = controller.just_pressed(GamepadButton::Start);
    let Some(race) = race else {
        if back {
            phase.set(RacePhase::Menu);
        }
        return;
    };
    if toggle {
        ui.page = if ui.is_open() {
            PausePage::Closed
        } else {
            PausePage::Menu
        };
        ui.selected = PauseChoice::Resume;
    } else if back {
        ui.page = match ui.page {
            PausePage::Closed => {
                ui.selected = PauseChoice::Resume;
                PausePage::Menu
            }
            PausePage::Menu => PausePage::Closed,
            PausePage::Controls => PausePage::Menu,
        };
    } else if ui.page == PausePage::Menu {
        if keys.just_pressed(KeyCode::ArrowUp) || controller.just_pressed(GamepadButton::DPadUp) {
            ui.selected = ui.selected.cycle(false);
            if ui.selected == PauseChoice::Lobby && !host {
                ui.selected = ui.selected.cycle(false);
            }
        }
        if keys.just_pressed(KeyCode::ArrowDown) || controller.just_pressed(GamepadButton::DPadDown)
        {
            ui.selected = ui.selected.cycle(true);
            if ui.selected == PauseChoice::Lobby && !host {
                ui.selected = ui.selected.cycle(true);
            }
        }
        if keys.just_pressed(KeyCode::Enter) || controller.just_pressed(GamepadButton::South) {
            match ui.selected {
                PauseChoice::Resume => ui.page = PausePage::Closed,
                PauseChoice::Restart => {
                    if race.error.is_none() && race.mode.ready() {
                        restart.0 = Some(race.current.race.restart.round);
                        ui.page = PausePage::Closed;
                    }
                }
                PauseChoice::Controls => ui.page = PausePage::Controls,
                PauseChoice::Settings => {
                    if let Some(settings) = settings.as_deref_mut() {
                        settings.show();
                    }
                }
                PauseChoice::Lobby => {
                    if let Some(lobby) = lobby.as_deref_mut() {
                        lobby.request_return();
                    }
                }
                PauseChoice::MainMenu => phase.set(RacePhase::Menu),
            }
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
        world.init_resource::<RestartRequest>();
        world.init_resource::<NextState<RacePhase>>();
        world.insert_resource(Race {
            mode: Mode::Offline(Box::new(simulation)),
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
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
    }
    #[test]
    fn controls_are_a_subpage_and_escape_resumes_without_leaving_the_race() {
        let mut world = world();
        press(&mut world, KeyCode::Escape);
        assert!(world.resource::<Time<Virtual>>().is_paused());
        press(&mut world, KeyCode::ArrowDown);
        press(&mut world, KeyCode::ArrowDown);
        press(&mut world, KeyCode::Enter);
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
    fn restart_and_return_to_menu_are_explicit_choices() {
        let mut world = world();
        press(&mut world, KeyCode::Escape);
        press(&mut world, KeyCode::ArrowDown);
        press(&mut world, KeyCode::Enter);
        assert_eq!(world.resource::<RestartRequest>().0, Some(0));
        assert!(!world.resource::<Time<Virtual>>().is_paused());
        press(&mut world, KeyCode::Escape);
        press(&mut world, KeyCode::ArrowUp);
        press(&mut world, KeyCode::Enter);
        assert!(matches!(
            world.resource::<NextState<RacePhase>>(),
            NextState::Pending(RacePhase::Menu)
        ));
    }
}
