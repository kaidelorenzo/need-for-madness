//! Local single-player selection. Previews never become a live rollback simulation.
#![allow(clippy::needless_pass_by_value)]
mod camera;
mod preview;
#[cfg(test)]
mod tests;
mod ui;

use crate::race::{LocalPlayer, RacePhase, RacePlugin};
use bevy::{ecs::system::SystemParam, prelude::*};
use nfm_sim::catalog::CAR_NAMES;

pub(super) struct MenuPlugin;
impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::input::ControllerInput>()
            .insert_state(RacePhase::Menu)
            .init_resource::<Selection>()
            .init_resource::<Page>()
            .init_resource::<PreviewStatus>()
            .init_resource::<camera::Journey>()
            .add_message::<Action>()
            .add_systems(OnEnter(RacePhase::Menu), (ui::spawn, preview::preload_cars))
            .add_systems(
                Update,
                (
                    ui::input,
                    apply,
                    preview::request,
                    preview::load,
                    preview::spawn_lineup,
                    camera::update,
                    camera::atmosphere,
                    ui::update,
                )
                    .chain()
                    .run_if(in_state(RacePhase::Menu)),
            )
            .add_systems(OnExit(RacePhase::Menu), cleanup)
            .add_systems(
                Update,
                preview::retire
                    .after(crate::race::RaceSystems::Load)
                    .before(crate::presentation::setup)
                    .run_if(resource_added::<crate::race::Race>),
            );
    }
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Selection {
    stage: usize,
    car: usize,
}
impl Selection {
    fn cycle(&mut self, page: Page, next: bool) {
        let (index, count) = match page {
            Page::Tracks => (&mut self.stage, 32),
            Page::Cars => (&mut self.car, CAR_NAMES.len()),
            Page::Starting => return,
        };
        *index = (*index + if next { 1 } else { count - 1 }) % count;
    }
    fn options(self, defaults: &nfm_content::RaceOptions) -> nfm_content::RaceOptions {
        let mut options = defaults.clone();
        options.stage = (self.stage + 1).to_string();
        // Choose the lineup once at launch, outside the simulation RNG. The
        // finalized roster is ordinary race data, including for restart/replay.
        let mut opponents: Vec<_> = CAR_NAMES
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != self.car)
            .map(|(_, name)| (*name).to_owned())
            .collect();
        fastrand::shuffle(&mut opponents);
        options.cars = std::iter::once(CAR_NAMES[self.car].into())
            .chain(opponents.into_iter().take(6))
            .collect();
        options.bots = 6;
        options.paint.clear();
        options
    }
}
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Tracks,
    Cars,
    Starting,
}
#[derive(Resource, Default)]
enum PreviewStatus {
    #[default]
    Loading,
    Ready,
    Failed(String),
}
#[derive(Resource)]
struct LaunchPlan(nfm_content::RaceOptions);
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Previous,
    Next,
    SelectCar,
    Confirm,
    Back,
    Launch,
}
#[derive(SystemParam)]
struct LaunchControl<'w> {
    launch: ResMut<'w, RacePlugin>,
    player: ResMut<'w, LocalPlayer>,
    phase: ResMut<'w, NextState<RacePhase>>,
    plan: Option<Res<'w, LaunchPlan>>,
    exit: MessageWriter<'w, AppExit>,
}
fn apply(
    mut actions: MessageReader<Action>,
    mut selection: ResMut<Selection>,
    mut page: ResMut<Page>,
    status: Res<PreviewStatus>,
    scene: Option<Res<preview::Scene>>,
    mut commands: Commands,
    mut control: LaunchControl,
) {
    for action in actions.read() {
        if *page == Page::Starting && *action != Action::Launch {
            continue;
        }
        match action {
            Action::Previous | Action::Next => {
                selection.cycle(*page, *action == Action::Next);
            }
            Action::SelectCar => *page = Page::Cars,
            Action::Back | Action::Confirm if *page == Page::Cars => *page = Page::Tracks,
            Action::Back => {
                control.exit.write(AppExit::Success);
            }
            Action::Confirm
                if matches!(*status, PreviewStatus::Ready)
                    && scene
                        .as_ref()
                        .is_some_and(|scene| scene.selection == *selection) =>
            {
                *page = Page::Starting;
                let nfm_config::LaunchMode::Offline { race } = &control.launch.launch else {
                    unreachable!("only unconfigured single-player launches have a menu");
                };
                commands.insert_resource(LaunchPlan(selection.options(race)));
                commands.insert_resource(crate::audio::MenuMusic {
                    stage: (selection.stage + 1).to_string(),
                    starting: true,
                });
            }
            Action::Launch if *page == Page::Starting => {
                let options = control
                    .plan
                    .as_ref()
                    .expect("starting page owns a finalized launch plan")
                    .0
                    .clone();
                control.player.0.car = Some(CAR_NAMES[selection.car].into());
                commands.insert_resource(crate::content::SelectionPaths::from_manifest(&options));
                control.launch.launch = nfm_config::LaunchMode::Offline { race: options };
                control.phase.set_if_different(RacePhase::Connecting);
                break;
            }
            Action::Confirm | Action::Launch => {}
        }
    }
}
fn cleanup(mut commands: Commands) {
    commands.remove_resource::<Selection>();
    commands.remove_resource::<Page>();
    commands.remove_resource::<PreviewStatus>();
    commands.remove_resource::<camera::Journey>();
    commands.remove_resource::<LaunchPlan>();
    commands.remove_resource::<preview::PreloadedCars>();
    commands.remove_resource::<preview::Pending>();
    commands.remove_resource::<preview::Building>();
}
