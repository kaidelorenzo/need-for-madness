//! Shared keyboard menu and lobby flow. Previews never advance race simulation.
#![allow(clippy::needless_pass_by_value)]
mod actions;
mod browse;
mod camera;
mod campaign;
mod input;
mod library;
mod navigation;
mod network;
mod opponents;
pub(crate) use network::{PreparedLobby, Session as LobbySession};
mod preview;
pub(crate) mod rejoin;
pub(crate) mod settings;
#[cfg(test)]
mod tests;
mod tips;
mod ui;

use crate::race::RacePhase;
use bevy::prelude::*;
use nfm_sim::catalog::CAR_NAMES;

pub(super) struct MenuPlugin {
    pub initially_open: bool,
}

#[derive(Resource, Default)]
struct InitialServer(Option<std::net::SocketAddr>);

#[derive(Resource)]
struct Defaults {
    race: nfm_content::RaceOptions,
    assets: Option<std::path::PathBuf>,
}
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MenuSetup {
    Prepare,
    Cleanup,
    Spawn,
}

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        let launch = app.world().resource::<crate::race::RacePlugin>();
        let defaults = Defaults {
            race: launch
                .launch
                .selection()
                .cloned()
                .unwrap_or_else(|| crate::default_game_config().race),
            assets: launch.assets.clone(),
        };
        let server = if self.initially_open {
            match launch.launch {
                nfm_config::LaunchMode::ServerBrowser { server } => Some(server),
                _ => None,
            }
        } else {
            None
        };
        app.insert_resource(InitialServer(server));
        if self.initially_open {
            app.insert_state(RacePhase::Menu);
        }
        settings::install(app, defaults.race.tick_hz);
        navigation::install(app);
        app.insert_resource(library::Library::new(defaults.assets.as_deref()));
        campaign::install(app);
        app.init_resource::<browse::Browser>();
        app.init_resource::<rejoin::LastLobby>().add_systems(
            Update,
            rejoin::remember
                .after(network::poll)
                .after(actions::apply)
                .after(network::poll_session),
        );
        app.insert_resource(defaults)
            .init_resource::<crate::input::ControllerInput>()
            .configure_sets(
                OnEnter(RacePhase::Menu),
                (MenuSetup::Prepare, MenuSetup::Cleanup, MenuSetup::Spawn).chain(),
            )
            .add_message::<Action>()
            .add_systems(
                OnEnter(RacePhase::Menu),
                (
                    enter.in_set(MenuSetup::Prepare),
                    network::cleanup.in_set(MenuSetup::Cleanup),
                    (network::resume_session, ui::spawn, preview::preload_cars)
                        .chain()
                        .in_set(MenuSetup::Spawn),
                ),
            )
            .add_systems(
                Update,
                (
                    network::poll,
                    preview::preload_cars.run_if(resource_changed::<library::Library>),
                    actions::apply,
                    browse::remember,
                    music.in_set(MusicCue),
                    preview::request,
                    preview::load,
                    preview::spawn_lineup,
                    camera::update,
                    camera::atmosphere,
                    ui::update,
                    ui::update_stats,
                )
                    .chain()
                    .run_if(in_state(RacePhase::Menu)),
            )
            .add_systems(
                Update,
                network::poll_session.run_if(not(in_state(RacePhase::Menu))),
            )
            .add_systems(OnExit(RacePhase::Menu), (browse::flush, cleanup).chain())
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
    paint: Option<nfm_sim::definition::CarPaint>,
}
impl Selection {
    fn cycle_paint(&mut self) {
        let paints = [
            None,
            Some([220, 55, 45]),
            Some([45, 110, 230]),
            Some([245, 190, 40]),
            Some([55, 185, 100]),
            Some([180, 70, 210]),
            Some([235, 235, 235]),
            Some([45, 45, 50]),
        ];
        let current = paints
            .iter()
            .position(|p| *p == self.paint.and_then(|p| p.primary))
            .unwrap_or(0);
        self.paint =
            paints[(current + 1) % paints.len()].map(|primary| nfm_sim::definition::CarPaint {
                primary: Some(primary),
                secondary: None,
            });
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
        if let Some(paint) = self.paint {
            options.paint = vec![nfm_sim::definition::CarPaint::default(); 7];
            options.paint[0] = paint;
        }
        options
    }
}
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    #[default]
    Home,
    Singleplayer,
    Multiplayer,
    Connection,
    Rooms,
    HostRoom,
    RoomKey,
    Tracks,
    Address,
    Nickname,
    Controls,
    Lobby,
    Cars,
    Starting,
}
impl Page {
    pub(crate) fn is_navigation(self) -> bool {
        matches!(
            self,
            Self::Home | Self::Singleplayer | Self::Multiplayer | Self::Connection
        )
    }
    pub(crate) fn accepts_text(self) -> bool {
        matches!(self, Self::Address | Self::Nickname | Self::RoomKey)
    }
}

#[derive(Resource, Default)]
enum PreviewStatus {
    #[default]
    Loading,
    Ready,
    Failed(String),
}
#[derive(Resource)]
struct LaunchPlan(
    nfm_content::RaceOptions,
    nfm_sim::roster::PlayerCount,
    usize,
);
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Action {
    Previous,
    Next,
    PreviousCategory,
    NextCategory,
    Confirm,
    Back,
    Launch,
    Ready,
    Bots,
    Laps,
    Capacity,
    TickRate(bool),
    Nickname,
    Controls,
    Paint,
    NetworkStart,
    HostRoom,
    CreateRoom,
    Visibility,
    EnterRoomKey,
    CopyRoomKey,
    Rejoin,
    JoinRoomKey,
    SpectateRoomKey,
    JoinRoom(u64),
    SpectateRoom(u64),
    TransferHost(u64),
    ToggleSpectating,
    ResetProgress,
    Preset,
}

impl Action {
    fn is_room_action(self, page: Page) -> bool {
        match self {
            Self::HostRoom | Self::EnterRoomKey | Self::JoinRoom(_) | Self::SpectateRoom(_) => {
                page == Page::Rooms
            }
            Self::CreateRoom => page == Page::HostRoom,
            Self::CopyRoomKey | Self::Bots | Self::Laps | Self::Capacity | Self::TickRate(_) => {
                page == Page::Lobby
            }
            Self::Visibility => matches!(page, Page::HostRoom | Page::Lobby),
            Self::JoinRoomKey | Self::SpectateRoomKey => page == Page::RoomKey,
            _ => false,
        }
    }
}

fn cleanup(mut commands: Commands) {
    commands.remove_resource::<crate::audio::MenuTheme>();
    commands.remove_resource::<Selection>();
    commands.remove_resource::<network::NetworkMenu>();
    commands.remove_resource::<Page>();
    commands.remove_resource::<PreviewStatus>();
    commands.remove_resource::<camera::Journey>();
    commands.remove_resource::<LaunchPlan>();
    commands.remove_resource::<preview::PreloadedCars>();
    commands.remove_resource::<preview::Pending>();
    commands.remove_resource::<preview::Building>();
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MusicCue;

/// Keep modal screens on their parent theme; preview loading never gates music.
fn music(
    page: Res<Page>,
    network: Res<network::NetworkMenu>,
    mut theme: ResMut<crate::audio::MenuTheme>,
) {
    use crate::audio::MenuTheme;
    let page = if matches!(*page, Page::Nickname | Page::Controls) {
        network.modal_parent
    } else {
        *page
    };
    let desired = match page {
        Page::Cars => MenuTheme::Cars,
        Page::Tracks | Page::Lobby => MenuTheme::Tracks,
        Page::Home
        | Page::Singleplayer
        | Page::Multiplayer
        | Page::Connection
        | Page::Rooms
        | Page::HostRoom
        | Page::RoomKey
        | Page::Address => MenuTheme::Home,
        Page::Starting | Page::Nickname | Page::Controls => return,
    };
    theme.set_if_neq(desired);
}

fn enter(
    mut commands: Commands,
    defaults: Res<Defaults>,
    settings: Option<Res<crate::race::RaceSettings>>,
    player: Res<crate::race::LocalPlayer>,
    mut library: ResMut<library::Library>,
    mut browser: ResMut<browse::Browser>,
    mut server: ResMut<InitialServer>,
) {
    *library = library::Library::new(defaults.assets.as_deref());
    let options = settings
        .as_ref()
        .map_or(&defaults.race, |settings| &settings.options);
    let mut selection = Selection {
        stage: library
            .stages
            .iter()
            .position(|entry| entry.key == options.stage)
            .unwrap_or(0),
        car: player
            .0
            .car
            .as_ref()
            .and_then(|key| library.local_car_index(key))
            .unwrap_or(0),
        paint: player.0.paint,
    };
    if settings.is_none() {
        browser.restore(&mut selection, &library);
    }
    commands.insert_resource(selection);
    commands.insert_resource(crate::race::RacePlugin {
        launch: nfm_config::LaunchMode::Offline {
            race: defaults.race.clone(),
        },
        assets: defaults.assets.clone(),
    });
    if let Some(address) = server.0.take() {
        let mut network = network::NetworkMenu::default();
        network.choice = network::Choice::Server;
        network.address = address.to_string();
        if let Err(error) = network.browse_server() {
            network.error = Some(error.to_string());
        }
        commands.insert_resource(network);
        commands.insert_resource(Page::Rooms);
    } else {
        commands.insert_resource(Page::Home);
        commands.insert_resource(network::NetworkMenu::default());
    }
    commands.insert_resource(PreviewStatus::default());
    commands.insert_resource(camera::Journey::default());
    commands.insert_resource(crate::audio::MenuTheme::default());
    commands.remove_resource::<preview::Scene>();
}
