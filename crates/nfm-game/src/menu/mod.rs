//! Shared keyboard menu and lobby flow. Previews never advance race simulation.
#![allow(clippy::needless_pass_by_value)]
mod actions;
mod browse;
mod camera;
mod campaign;
mod discovery;
mod offline;
pub(crate) use campaign::{Active as ActiveCampaign, ContinueSingleplayer};
mod input;
mod library;
mod navigation;
pub(crate) use navigation::CAPTION_SIZE as MENU_CAPTION_SIZE;
mod nearby;
mod network;
mod opponents;
mod paint;
mod text_entry;
pub(crate) mod theme;
pub(crate) use network::{PreparedLobby, Session as LobbySession};
#[cfg(feature = "performance-replay")]
pub(crate) mod performance_replay;
mod preview;
pub(crate) use preview::RetainedStage;
mod preview_boot;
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
            preview_boot::install(app);
        }
        theme::install(app);
        settings::install(app);
        navigation::install(app);
        nearby::install(app);
        app.insert_resource(library::Library::initial(defaults.assets.as_deref()));
        app.insert_resource(campaign::Campaigns::loading());
        app.init_resource::<discovery::Discovery>();
        app.add_systems(Update, discovery::poll.before(actions::apply));
        campaign::install(app);
        app.init_resource::<opponents::Pool>()
            .init_resource::<browse::Browser>()
            .init_resource::<paint::Editor>();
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
                    (discovery::start, enter).chain().in_set(MenuSetup::Prepare),
                    network::cleanup.in_set(MenuSetup::Cleanup),
                    (network::resume_session, ui::spawn)
                        .chain()
                        .in_set(MenuSetup::Spawn),
                ),
            )
            .add_systems(
                Update,
                (
                    network::poll,
                    offline::poll,
                    actions::apply,
                    preview::preload_cars,
                    offline::preload_race,
                    browse::remember,
                    music.in_set(MusicCue),
                    preview::request,
                    preview::load,
                    preview::finish_graphics
                        .run_if(resource_exists::<crate::presentation::PreviewGraphics>),
                    preview::roster::update,
                    preview::spawn_lineup,
                    preview::animate_arrival,
                    camera::update,
                    camera::atmosphere,
                    ui::cover_preview.after(theme::apply),
                    ui::update,
                    ui::update_tips,
                    ui::update_stats,
                )
                    .chain()
                    .run_if(in_state(RacePhase::Menu)),
            )
            .add_systems(
                Update,
                network::poll_session.run_if(not(in_state(RacePhase::Menu))),
            )
            .add_systems(OnExit(RacePhase::Menu), cleanup)
            .add_systems(
                Update,
                preview::handoff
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
    fn options(self, defaults: &nfm_content::RaceOptions) -> nfm_content::RaceOptions {
        let mut options = defaults.clone();
        options.stage = (self.stage + 1).to_string();
        // Choose the lineup once at launch, outside the simulation RNG. The
        // finalized roster is ordinary race data, including for restart/replay.
        options.cars = opponents::draw_cars(
            CAR_NAMES[self.car],
            CAR_NAMES.iter().map(|key| (*key).to_owned()).collect(),
            6,
        );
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
    Nearby,
    NearbyHost,
    NearbyDetails,
    NearbyConnecting,
    Rooms,
    HostRoom,
    RoomDetails,
    RoomKey,
    Tracks,
    Address,
    Nickname,
    Timing(settings::Timing),
    Paint,
    Controls,
    OpponentPool,
    Lobby,
    Cars,
    Starting,
}
impl Page {
    fn is_nearby(self) -> bool {
        matches!(
            self,
            Self::Nearby | Self::NearbyHost | Self::NearbyDetails | Self::NearbyConnecting
        )
    }

    pub(crate) fn is_navigation(self) -> bool {
        matches!(
            self,
            Self::Home | Self::Singleplayer | Self::Multiplayer | Self::Connection
        )
    }
    pub(crate) fn accepts_text(self) -> bool {
        matches!(
            self,
            Self::Address | Self::Nickname | Self::Timing(_) | Self::RoomKey | Self::Paint
        )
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
    CycleCategory,
    Confirm,
    ChooseNearbyHost,
    RefreshNearby,
    SelectNearby(u64),
    JoinNearby(bool),
    ApprovePairing(u64),
    HostNearby,
    HostBluetooth,
    #[cfg(target_os = "linux")]
    GuestPairing(u64, bool),
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    HostHotspot,
    #[cfg(target_os = "macos")]
    HostApple,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    HostDirect,
    #[cfg(target_os = "linux")]
    SearchDirect,
    #[cfg(target_os = "linux")]
    AdmitDirect,
    Connected,
    Back,
    Launch,
    Ready,
    Bots,
    OpponentPool,
    ToggleOpponent(usize),
    AllOpponents(bool),
    Laps,
    Capacity,
    EditTiming(settings::Timing),
    AutoPlanning,
    AdjustPlanning(bool),
    Nickname,
    Controls,
    Paint(paint::Channel),
    PaintAdjust(paint::Component, bool),
    PaintHex([u8; 3]),
    OriginalPaint,
    ResetPaint,
    NetworkStart,
    HostRoom,
    CreateRoom,
    Visibility,
    EnterRoomKey,
    CopyRoomKey,
    Rejoin,
    FindRoomKey,
    SelectRoom(u64),
    JoinRoom(u64),
    SpectateRoom(u64),
    TransferHost(u64),
    ToggleSpectating,
    ResetProgress,
    Preset,
}

impl Action {
    fn is_pool_action(self) -> bool {
        matches!(
            self,
            Self::OpponentPool | Self::ToggleOpponent(_) | Self::AllOpponents(_)
        )
    }
    fn is_paint_action(self, page: Page) -> bool {
        match self {
            Self::Paint(_) | Self::ResetPaint => page == Page::Cars,
            Self::PaintAdjust(_, _) | Self::PaintHex(_) | Self::OriginalPaint => {
                page == Page::Paint
            }
            _ => false,
        }
    }
    fn is_nearby_action(self) -> bool {
        if matches!(self, Self::ApprovePairing(_)) {
            return true;
        }
        if self == Self::HostBluetooth {
            return true;
        }
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if self == Self::HostHotspot {
            return true;
        }
        #[cfg(target_os = "macos")]
        if self == Self::HostApple {
            return true;
        }
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if self == Self::HostDirect {
            return true;
        }
        #[cfg(target_os = "linux")]
        if matches!(self, Self::SearchDirect | Self::AdmitDirect) {
            return true;
        }
        matches!(
            self,
            Self::ChooseNearbyHost
                | Self::RefreshNearby
                | Self::SelectNearby(_)
                | Self::JoinNearby(_)
                | Self::HostNearby
        )
    }
    fn is_room_action(self, page: Page) -> bool {
        match self {
            Self::HostRoom | Self::EnterRoomKey | Self::SelectRoom(_) => page == Page::Rooms,
            Self::JoinRoom(_) | Self::SpectateRoom(_) => page == Page::RoomDetails,
            Self::CreateRoom => page == Page::HostRoom,
            Self::CopyRoomKey | Self::Bots | Self::Laps | Self::Capacity => page == Page::Lobby,
            Self::Visibility => matches!(page, Page::HostRoom | Page::Lobby),
            Self::FindRoomKey => page == Page::RoomKey,
            _ => false,
        }
    }
}

fn cleanup(
    mut commands: Commands,
    preview: Option<Res<preview::Scene>>,
    retained: Option<Res<RetainedStage>>,
    launch: Res<crate::race::RacePlugin>,
) {
    if let Some(retained) = retained {
        retained.discard(&mut commands);
    }
    if let Some(preview) = preview {
        if let Some(grid) = preview.grid
            && matches!(launch.launch, nfm_config::LaunchMode::Offline { .. })
        {
            commands.insert_resource(crate::presentation::GridHandoff(grid));
        } else {
            commands.entity(preview.root).insert(Visibility::Hidden);
        }
    }
    commands.remove_resource::<crate::audio::MenuTheme>();
    commands.remove_resource::<Selection>();
    commands.remove_resource::<network::NetworkMenu>();
    commands.remove_resource::<Page>();
    commands.remove_resource::<PreviewStatus>();
    commands.remove_resource::<camera::Journey>();
    commands.remove_resource::<LaunchPlan>();
    commands.remove_resource::<offline::Preparing>();
    commands.remove_resource::<preview::PreloadedCars>();
    commands.remove_resource::<preview::Pending>();
    commands.remove_resource::<preview::Building>();
    commands.remove_resource::<crate::presentation::PreviewGraphics>();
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
    let page = if matches!(
        *page,
        Page::Nickname | Page::Timing(_) | Page::Controls | Page::OpponentPool
    ) {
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
        | Page::Nearby
        | Page::NearbyHost
        | Page::NearbyConnecting
        | Page::NearbyDetails
        | Page::Rooms
        | Page::HostRoom
        | Page::RoomDetails
        | Page::RoomKey
        | Page::Address => MenuTheme::Home,
        Page::Starting
        | Page::Nickname
        | Page::Timing(_)
        | Page::Paint
        | Page::Controls
        | Page::OpponentPool => {
            return;
        }
    };
    theme.set_if_neq(desired);
}

fn enter(
    mut commands: Commands,
    defaults: Res<Defaults>,
    settings: Option<Res<crate::race::RaceSettings>>,
    player: Res<crate::race::LocalPlayer>,
    (mut library, mut browser, mut campaigns): (
        ResMut<library::Library>,
        ResMut<browse::Browser>,
        ResMut<campaign::Campaigns>,
    ),
    (mut server, discovery): (ResMut<InitialServer>, Res<discovery::Discovery>),
    continuation: campaign::Continuation,
) {
    if let Some(local) = &discovery.local {
        library.clone_from(local);
    }
    let options = settings
        .as_ref()
        .map_or(&defaults.race, |settings| &settings.options);
    if !discovery.ready {
        commands.insert_resource(discovery::DeferredSelection {
            stage: options.stage.clone(),
            car: player.0.car.clone(),
            restore_browser: settings.is_none(),
        });
    }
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
    let next_selection = continuation.select(&mut selection, &library, &mut campaigns);
    commands.remove_resource::<ContinueSingleplayer>();
    commands.remove_resource::<campaign::Active>();
    commands.insert_resource(selection);
    commands.insert_resource(crate::race::RacePlugin {
        launch: nfm_config::LaunchMode::Offline {
            race: defaults.race.clone(),
        },
        assets: defaults.assets.clone(),
    });
    if let Some(choice) = next_selection {
        let mut network = network::NetworkMenu::default();
        network.choice = choice;
        commands.insert_resource(network);
        commands.insert_resource(if choice == network::Choice::Freeplay {
            Page::Tracks
        } else {
            Page::Cars
        });
    } else if let Some(address) = server.0.take() {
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
    commands.insert_resource(match next_selection {
        Some(network::Choice::Freeplay) => crate::audio::MenuTheme::Tracks,
        Some(_) => crate::audio::MenuTheme::Cars,
        None => crate::audio::MenuTheme::default(),
    });
    commands.remove_resource::<preview::Scene>();
    commands.remove_resource::<crate::presentation::GridHandoff>();
}
