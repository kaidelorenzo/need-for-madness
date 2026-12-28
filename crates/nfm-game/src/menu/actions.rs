//! Menu navigation and the explicit handoff from previews to a race.
use super::{Action, LaunchPlan, Page, PreviewStatus, Selection, network, preview};
use crate::race::{LocalPlayer, RacePhase, RacePlugin};
use bevy::{ecs::system::SystemParam, prelude::*};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(SystemParam)]
pub(super) struct Control<'w> {
    launch: ResMut<'w, RacePlugin>,
    defaults: ResMut<'w, super::Defaults>,
    settings_panel: ResMut<'w, super::settings::Panel>,
    preferences: ResMut<'w, super::settings::Values>,
    configured_race: Res<'w, super::settings::ConfiguredRace>,
    settings_store: ResMut<'w, super::settings::Store>,
    player: ResMut<'w, LocalPlayer>,
    phase: ResMut<'w, NextState<RacePhase>>,
    plan: Option<Res<'w, LaunchPlan>>,
    exit: MessageWriter<'w, AppExit>,
    network: ResMut<'w, network::NetworkMenu>,
    nearby: ResMut<'w, super::nearby::Nearby>,
    campaigns: ResMut<'w, super::campaign::Campaigns>,
    library: ResMut<'w, super::library::Library>,
    discovery: Res<'w, super::discovery::Discovery>,
    paint: ResMut<'w, super::paint::Editor>,
    pool: ResMut<'w, super::opponents::Pool>,
    browser: ResMut<'w, super::browse::Browser>,
    last_lobby: ResMut<'w, super::rejoin::LastLobby>,
    clipboard: NonSendMut<'w, crate::clipboard::Clipboard>,
}
impl Control<'_> {
    fn pool_action(&mut self, action: Action, page: &mut Page) {
        match action {
            Action::OpponentPool
                if self.network.choice == network::Choice::Freeplay
                    && self.campaigns.preset.is_none()
                    && matches!(*page, Page::Tracks | Page::Cars) =>
            {
                self.network.modal_parent = *page;
                *page = Page::OpponentPool;
            }
            Action::ToggleOpponent(index) if *page == Page::OpponentPool => {
                if let Some(entry) = self.library.cars.get(index).filter(|e| e.path.is_none()) {
                    self.pool.toggle(&entry.key);
                }
            }
            Action::AllOpponents(enabled) if *page == Page::OpponentPool => {
                self.pool.select_all(&self.library, enabled);
            }
            _ => {}
        }
    }
    fn edit_nickname(&mut self, page: &mut Page) {
        self.settings_panel.open = false;
        self.network.nickname = self.player.0.nickname.clone().unwrap_or_default();
        self.network.modal_parent = *page;
        *page = Page::Nickname;
    }
    fn edit_timing(&mut self, page: &mut Page, timing: super::settings::Timing) {
        self.settings_panel.open = false;
        self.settings_panel.timing = timing.value(&self.preferences);
        self.network.modal_parent = *page;
        self.network.error = None;
        *page = Page::Timing(timing);
    }
    fn save_timing(&mut self, page: &mut Page, timing: super::settings::Timing) {
        if !self.configured_race.0 {
            timing.apply(&self.preferences, &mut self.defaults.race);
            if let nfm_config::LaunchMode::Offline { race } = &mut self.launch.launch {
                timing.apply(&self.preferences, race);
            }
        }
        self.settings_store.save(&self.preferences);
        self.network.error = None;
        self.settings_panel.show();
        *page = self.network.modal_parent;
    }
    fn rejoin(&mut self, page: &mut Page, selection: &mut Selection) -> Result<()> {
        let saved = self.last_lobby.target.as_ref().ok_or("no previous lobby")?;
        let lobby = nfm_net::lobby::Lobby::rejoin_on(
            if let Some(ip) = saved.wifi {
                nfm_net::link::Network::Wifi(nfm_net::link::Wifi::client(ip)?)
            } else {
                self.nearby.network(saved.ticket.host)?
            },
            &saved.ticket,
        )?;
        self.player.0 = saved.ticket.selection.clone();
        selection.car = self
            .library
            .local_car_index(
                self.player
                    .0
                    .car
                    .as_deref()
                    .unwrap_or(nfm_sim::catalog::CAR_NAMES[0]),
            )
            .unwrap_or(0);
        selection.paint = self.player.0.paint;
        *self.network = network::NetworkMenu::rejoining(lobby, saved, &self.library)?;
        *page = Page::Lobby;
        Ok(())
    }
    fn race_defaults(&self) -> Result<nfm_content::RaceOptions> {
        let defaults = self
            .launch
            .launch
            .selection()
            .ok_or("missing menu defaults")?;
        // Choose entropy once at Start, before seed-dependent campaign lineups
        // and content agreement. Preview, loading and peers reuse this value.
        #[cfg(feature = "performance-replay")]
        let seed = super::performance_replay::seed().unwrap_or_else(|| fastrand::u64(..));
        #[cfg(not(feature = "performance-replay"))]
        let seed = fastrand::u64(..);
        Ok(nfm_content::RaceOptions {
            seed,
            ..defaults.clone()
        })
    }

    fn cycle(&mut self, page: Page, selection: &mut Selection, next: bool) -> Result<()> {
        if page.is_navigation() {
            self.network.cycle(page, next);
            return Ok(());
        }
        if self
            .browser
            .empty(page, &self.library, &self.campaigns, self.network.choice)
        {
            return Ok(());
        }
        match page {
            Page::Tracks | Page::Cars => {
                self.browser.cycle(
                    selection,
                    page,
                    next,
                    &self.library,
                    &self.campaigns,
                    self.network.choice,
                );
                if page == Page::Cars {
                    self.network
                        .select(selection, &self.player.0, false, &self.library)?;
                }
            }
            Page::Lobby
                if self
                    .network
                    .lobby
                    .as_ref()
                    .is_some_and(nfm_net::lobby::Lobby::is_host) =>
            {
                self.browser.cycle(
                    selection,
                    page,
                    next,
                    &self.library,
                    &self.campaigns,
                    self.network.choice,
                );
                self.network.select_stage(selection.stage, &self.library)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn empty(&self, page: Page) -> bool {
        self.browser
            .empty(page, &self.library, &self.campaigns, self.network.choice)
    }
    fn selectable(&self, page: Page) -> bool {
        [page, Page::Tracks, Page::Cars].into_iter().all(|page| {
            !self
                .browser
                .empty(page, &self.library, &self.campaigns, self.network.choice)
        })
    }
    fn category(&mut self, page: Page, selection: &mut Selection) -> Result<()> {
        if page == Page::Lobby
            && !self
                .network
                .lobby
                .as_ref()
                .is_some_and(nfm_net::lobby::Lobby::is_host)
        {
            return Ok(());
        }
        self.browser.category(
            selection,
            page,
            &self.library,
            &mut self.campaigns,
            self.network.choice,
        );
        if self
            .browser
            .empty(page, &self.library, &self.campaigns, self.network.choice)
        {
            return Ok(());
        }
        match page {
            Page::Lobby => self.network.select_stage(selection.stage, &self.library)?,
            Page::Cars => self
                .network
                .select(selection, &self.player.0, false, &self.library)?,
            _ => {}
        }
        Ok(())
    }
    fn preset(&mut self, selection: &mut Selection) {
        use nfm_content::campaign::Edition;
        self.campaigns.preset = match self.campaigns.preset {
            None => Some(Edition::Nfm1),
            Some(Edition::Nfm1) => Some(Edition::Nfm2),
            Some(Edition::Nfm2) => None,
        };
        if let Some(edition) = self.campaigns.preset {
            selection.stage = edition.stage(0).unwrap() - 1;
        }
    }
    fn join_nearby(&mut self, spectating: bool) -> Result<()> {
        let game = self
            .nearby
            .selected
            .as_ref()
            .ok_or("no nearby game selected")?
            .clone();
        if !spectating && (game.info.racing || game.info.players >= game.info.capacity) {
            return Err("this game is available for spectators only".into());
        }
        match game.target {
            super::nearby::Target::Lan(addresses) => {
                self.network
                    .connect_discovered(addresses, spectating, None)?;
            }
            super::nearby::Target::Native { address, radio } => {
                let hub = self.nearby.select_radio(radio)?;
                if radio == super::nearby::NativeKind::Bluetooth {
                    self.nearby.pairing.begin(
                        &hub,
                        address.node,
                        self.preferences.keep_bluetooth_pairings,
                    )?;
                }
                self.network.connect_native(hub, address, spectating)?;
            }
            super::nearby::Target::Hotspot(address) => {
                self.nearby.connect_hotspot(
                    address,
                    spectating,
                    self.preferences.keep_bluetooth_pairings,
                )?;
            }
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            super::nearby::Target::Direct { device } => {
                self.nearby.connect_direct(
                    nfm_nearby::direct::Peer {
                        device,
                        advertisement: game.info,
                    },
                    spectating,
                )?;
            }
        }
        Ok(())
    }

    fn nearby_action(
        &mut self,
        action: Action,
        page: &mut Page,
        selection: &Selection,
    ) -> Result<()> {
        match action {
            #[cfg(target_os = "linux")]
            Action::SearchDirect if *page == Page::Nearby => {
                if self.nearby.direct.searching() {
                    self.nearby.direct.stop_search();
                } else {
                    self.nearby.direct.search()?;
                }
            }
            #[cfg(target_os = "linux")]
            Action::AdmitDirect if *page == Page::Lobby => self.nearby.direct.admit()?,
            Action::RefreshNearby if *page == Page::Nearby => self.nearby.retry(),
            Action::ChooseNearbyHost if *page == Page::Nearby => *page = Page::NearbyHost,
            Action::SelectNearby(id) if *page == Page::Nearby => {
                self.nearby.selected = Some(
                    self.nearby
                        .game(id)
                        .ok_or("nearby game disappeared")?
                        .clone(),
                );
                *page = Page::NearbyDetails;
            }
            Action::ApprovePairing(id) if *page == Page::NearbyConnecting => {
                self.nearby.pairing.approve(id);
            }
            Action::JoinNearby(spectating) if *page == Page::NearbyDetails => {
                self.join_nearby(spectating)?;
                *page = Page::NearbyConnecting;
            }
            #[cfg(target_os = "macos")]
            Action::HostApple if *page == Page::NearbyHost => {
                let hub = self.nearby.apple()?;
                self.host_public_nearby(selection, nfm_net::link::Network::Nearby(hub))?;
                *page = Page::Lobby;
            }
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            Action::HostDirect if *page == Page::NearbyHost => {
                let link = self.host_wifi(selection)?;
                self.nearby.direct.host(link);
                self.nearby.wifi_mode = Some(super::nearby::WifiMode::Direct);
                *page = Page::Lobby;
            }
            Action::HostBluetooth if *page == Page::NearbyHost => {
                let hub = self
                    .nearby
                    .host_bluetooth(self.preferences.keep_bluetooth_pairings)?;
                self.host_public_nearby(selection, nfm_net::link::Network::Nearby(hub))?;
                *page = Page::Lobby;
            }
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            Action::HostHotspot if *page == Page::NearbyHost => {
                let hub = self
                    .nearby
                    .host_bluetooth(self.preferences.keep_bluetooth_pairings)?;
                let link = self.host_wifi(selection)?;
                if let Err(error) = self.nearby.hotspot.host(hub, link) {
                    self.network.lobby = None;
                    return Err(error.into());
                }
                self.nearby.wifi_mode = Some(super::nearby::WifiMode::Hotspot);
                *page = Page::Lobby;
            }
            Action::HostNearby if *page == Page::NearbyHost => {
                self.host_public_nearby(selection, nfm_net::link::Network::Ip)?;
                *page = Page::Lobby;
            }
            _ => {}
        }
        Ok(())
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    fn host_wifi(&mut self, selection: &Selection) -> Result<nfm_net::link::Wifi> {
        let link = nfm_net::link::Wifi::pending(nfm_net::lobby::DEFAULT_PORT);
        self.host_public_nearby(selection, nfm_net::link::Network::Wifi(link.clone()))?;
        Ok(link)
    }
    fn host_public_nearby(
        &mut self,
        selection: &Selection,
        transport: nfm_net::link::Network,
    ) -> Result<()> {
        self.network.choice = network::Choice::HostCasual;
        self.network.address.clear();
        self.network.listed = true;
        self.open_lobby(selection, transport)
    }
    fn car_parent(&self) -> Page {
        if self.network.lobby.is_some() {
            Page::Lobby
        } else {
            Page::Tracks
        }
    }
    fn change_role(&mut self, selection: Selection) -> Result<()> {
        let defaults = self.race_defaults()?;
        self.network
            .toggle_spectating(selection, &self.player.0, &self.library, &defaults)
    }
    fn back(&mut self, page: &mut Page, selection: &mut Selection) {
        if matches!(*page, Page::Lobby | Page::Cars) && self.network.abandon_launch() {
            *page = Page::Lobby;
        }
        if *page == Page::Cars {
            self.network.cancel_operation();
        }
        if *page == Page::Lobby && self.network.lobby.is_some() {
            let defaults = self.race_defaults().unwrap_or_default();
            match self.network.leave(&defaults) {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    self.network.error = Some(error.to_string());
                    return;
                }
            }
        }
        *page = match *page {
            Page::Cars => self.car_parent(),
            Page::Paint => Page::Cars,
            Page::Nearby => {
                self.network.choice = network::Choice::Nearby;
                Page::Multiplayer
            }
            Page::NearbyHost => Page::Nearby,
            Page::NearbyDetails => {
                self.nearby.selected = None;
                Page::Nearby
            }
            Page::NearbyConnecting => {
                self.network.cancel_connection();
                self.nearby.cancel_connect();
                self.network.error = None;
                Page::NearbyDetails
            }
            Page::Address => {
                self.network.cancel_connection();
                self.network.address.clear();
                self.network.error = None;
                if self.nearby.selected.is_some() {
                    Page::NearbyDetails
                } else if self.network.choice == network::Choice::Server {
                    Page::Multiplayer
                } else {
                    Page::Connection
                }
            }
            Page::Lobby => {
                self.last_lobby.clear();
                if let Some(local) = &self.discovery.local {
                    self.library.discard_received(selection, local);
                }
                if self.network.choice == network::Choice::Server {
                    Page::Rooms
                } else if self.nearby.selected.is_some()
                    || (self.network.choice.hosting() && self.network.listed)
                {
                    self.nearby.selected = None;
                    self.network.choice = network::Choice::Nearby;
                    Page::Multiplayer
                } else {
                    Page::Connection
                }
            }
            Page::HostRoom | Page::RoomKey | Page::RoomDetails => Page::Rooms,
            Page::Rooms => {
                self.network.directory = None;
                Page::Address
            }
            Page::Nickname | Page::Timing(_) => {
                self.network.error = None;
                self.settings_panel.show();
                self.network.modal_parent
            }
            Page::Controls | Page::OpponentPool => self.network.modal_parent,
            Page::Tracks => Page::Singleplayer,
            Page::Singleplayer | Page::Multiplayer => Page::Home,
            Page::Connection => Page::Multiplayer,
            other => {
                self.exit.write(AppExit::Success);
                other
            }
        };
    }
    fn confirm(
        &mut self,
        page: &mut Page,
        selection: &mut Selection,
        preview_ready: bool,
        commands: &mut Commands,
    ) -> Result<()> {
        if self.campaigns.reset.is_some() {
            self.campaigns.reset_confirmed();
            self.campaigns
                .begin(self.network.choice, selection, &self.library);
            return Ok(());
        }
        match *page {
            Page::Home => {
                *page = if self.network.choice.single_player() {
                    Page::Singleplayer
                } else {
                    Page::Multiplayer
                };
            }
            Page::Multiplayer if self.network.choice == network::Choice::Nearby => {
                self.nearby.selected = None;
                self.nearby.retry();
                *page = Page::Nearby;
            }
            Page::Multiplayer if self.network.choice == network::Choice::Server => {
                self.network.address.clear();
                *page = Page::Address;
            }
            Page::Multiplayer => *page = Page::Connection,
            Page::Singleplayer | Page::Connection => {
                if self.network.choice.single_player() {
                    self.campaigns
                        .begin(self.network.choice, selection, &self.library);
                    *page = Page::Tracks;
                } else if self.network.choice.hosting() {
                    self.network.listed = false;
                    self.open_lobby(selection, nfm_net::link::Network::Ip)?;
                    *page = Page::Lobby;
                } else {
                    self.nearby.selected = None;
                    self.network.address.clear();
                    self.network.error = None;
                    *page = Page::Address;
                }
            }
            Page::Address | Page::NearbyConnecting
                if self.network.can_join() || self.network.connected_address().is_some() =>
            {
                if self.network.prepare_connection()? {
                    if self.network.choice == network::Choice::Server {
                        self.network.browse_server()?;
                        *page = Page::Rooms;
                    } else {
                        self.open_lobby(selection, nfm_net::link::Network::Ip)?;
                        *page = Page::Lobby;
                    }
                }
            }
            Page::RoomKey => self.room(Action::FindRoomKey, page, *selection)?,
            Page::Rooms if self.network.directory.is_none() => self.network.browse_server()?,
            Page::Tracks
                if preview_ready
                    && self
                        .campaigns
                        .lock_reason(self.network.choice, *selection, &self.library)
                        .is_none() =>
            {
                *page = Page::Cars;
            }
            Page::Lobby
                if self
                    .network
                    .lobby
                    .as_ref()
                    .is_some_and(|l| l.view().is_some() && !l.is_spectator()) =>
            {
                *page = Page::Cars;
            }
            Page::Cars if self.network.lobby.is_some() => {
                self.ready_or_start(selection, preview_ready)?;
            }
            Page::Nickname => self.save_nickname(page, selection)?,
            Page::Timing(timing) => {
                timing.update(&self.settings_panel.timing, &mut self.preferences)?;
                self.save_timing(page, timing);
            }
            Page::Paint => {
                self.paint
                    .parsed()
                    .ok_or("Use a six-digit RGB color, such as #E03A52")?;
                *page = Page::Cars;
            }
            Page::Cars if preview_ready => self.start_offline(page, commands, selection)?,
            _ => {}
        }
        Ok(())
    }
    fn start_offline(
        &self,
        page: &mut Page,
        commands: &mut Commands,
        selection: &Selection,
    ) -> Result<()> {
        let defaults = self.race_defaults()?;
        let request = super::offline::Request {
            choice: self.network.choice,
            selection: *selection,
            defaults,
            library: self.library.clone(),
            campaigns: self.campaigns.clone(),
            pool: self.pool.clone(),
            player: self.player.0.clone(),
        };
        if let Some(active) = self
            .campaigns
            .active(self.network.choice, *selection, &self.library)
        {
            if let Some(song) = active.music() {
                commands.insert_resource(crate::audio::StageSong(song));
            }
            commands.insert_resource(active);
        } else {
            commands.remove_resource::<super::campaign::Active>();
        }
        commands.insert_resource(crate::audio::MenuMusic {
            stage: self.library.stages[selection.stage].key.clone(),
            starting: true,
        });
        commands.insert_resource(super::offline::Preparing::start(request));
        *page = Page::Starting;
        Ok(())
    }
    fn open_lobby(
        &mut self,
        selection: &Selection,
        transport: nfm_net::link::Network,
    ) -> Result<()> {
        let defaults = self
            .launch
            .launch
            .selection()
            .ok_or("missing menu defaults")?;
        self.network.connect(
            selection,
            &self.player.0,
            defaults,
            &self.library,
            transport,
        )
    }
    fn ready_or_start(&mut self, selection: &Selection, preview_ready: bool) -> Result<()> {
        let host = self
            .network
            .lobby
            .as_ref()
            .is_some_and(nfm_net::lobby::Lobby::is_host);
        if host
            && self
                .network
                .lobby
                .as_ref()
                .and_then(nfm_net::lobby::Lobby::view)
                .is_some_and(nfm_net::lobby::View::can_start)
        {
            if !preview_ready {
                return Err("Wait for the track preview to finish loading".into());
            }
            let defaults = self.race_defaults()?;
            self.network.start(&defaults)?;
        } else if !host || !self.network.ready() {
            self.toggle_ready(selection)?;
        } else {
            return Err("Waiting for every player to be ready".into());
        }
        Ok(())
    }
    fn room(&mut self, action: Action, page: &mut Page, selection: Selection) -> Result<()> {
        match action {
            Action::Bots | Action::Laps | Action::Capacity => {
                self.network.edit_settings(action)?;
            }
            Action::HostRoom => {
                self.network.listed = false;
                *page = Page::HostRoom;
            }
            Action::CreateRoom => {
                let listed = self.network.listed;
                self.network
                    .directory
                    .as_mut()
                    .ok_or("not connected to server")?
                    .create(listed)?;
            }
            Action::Visibility if *page == Page::HostRoom => {
                self.network.listed = !self.network.listed;
            }
            Action::Visibility => {
                let lobby = self.network.lobby.as_mut().ok_or("not connected to room")?;
                let listed = !lobby.view().ok_or("missing room view")?.listed;
                lobby.set_listed(listed)?;
            }
            Action::CopyRoomKey => {
                let key = self
                    .network
                    .lobby
                    .as_ref()
                    .and_then(|l| l.view())
                    .and_then(|v| v.room_key.clone())
                    .ok_or("room key is not available")?;
                self.clipboard.set_text(key)?;
            }
            Action::EnterRoomKey => {
                self.network.private_room = None;
                self.network.room_key.clear();
                self.network.error = None;
                *page = Page::RoomKey;
            }
            Action::FindRoomKey => {
                let key = self.network.room_key.clone();
                self.network
                    .directory
                    .as_mut()
                    .ok_or("not connected to server")?
                    .find(&key, false)?;
            }
            Action::SelectRoom(id) => {
                self.network.private_room = None;
                self.network.selected_room = Some(id);
                *page = Page::RoomDetails;
            }
            Action::JoinRoom(id) | Action::SpectateRoom(id) => {
                self.network.join_room(
                    id,
                    selection,
                    &self.player.0,
                    &self.library,
                    matches!(action, Action::SpectateRoom(_)),
                )?;
                *page = Page::Lobby;
            }
            _ => {}
        }
        Ok(())
    }
    fn paint_action(
        &mut self,
        action: Action,
        page: &mut Page,
        selection: &mut Selection,
        scene: Option<&preview::Scene>,
    ) -> Result<()> {
        if let Action::Paint(channel) = action {
            if !self.empty(*page) {
                let scene = scene
                    .filter(|scene| scene.selection.car == selection.car)
                    .ok_or("Wait for the car preview before editing its colors")?;
                self.paint
                    .open(channel, selection.paint, scene.original_paint);
                *page = Page::Paint;
            }
            return Ok(());
        }
        self.paint_change(action, selection)
    }
    fn paint_change(&mut self, action: Action, selection: &mut Selection) -> Result<()> {
        match action {
            Action::PaintHex(color) => self.paint.update_channel(&mut selection.paint, Some(color)),
            Action::PaintAdjust(component, next) => {
                self.paint.adjust(&mut selection.paint, component, next);
            }
            Action::OriginalPaint => self.paint.set(&mut selection.paint, None),
            Action::ResetPaint => {
                selection.paint = None;
                self.paint.refresh(None);
            }
            _ => return Ok(()),
        }
        self.network
            .select(selection, &self.player.0, false, &self.library)
    }
    fn toggle_ready(&mut self, selection: &Selection) -> Result<()> {
        let ready = !self.network.ready();
        self.network
            .select(selection, &self.player.0, ready, &self.library)
    }
    fn save_nickname(&mut self, page: &mut Page, selection: &Selection) -> Result<()> {
        let nickname = self.network.nickname.trim();
        if !nickname.is_empty() && !nfm_sim::player::valid_nickname(nickname) {
            return Err("Nickname must be at most 24 characters".into());
        }
        self.player.0.nickname = (!nickname.is_empty()).then(|| nickname.to_owned());
        self.preferences
            .nickname
            .clone_from(&self.player.0.nickname);
        self.settings_store.save(&self.preferences);
        self.network
            .select(selection, &self.player.0, false, &self.library)?;
        self.settings_panel.show();
        *page = self.network.modal_parent;
        Ok(())
    }
    fn start_preview(page: &mut Page, commands: &mut Commands, plan: LaunchPlan) {
        commands.insert_resource(crate::audio::MenuMusic {
            stage: plan.0.stage.clone(),
            starting: true,
        });
        commands.insert_resource(plan);
        *page = Page::Starting;
    }
    fn network_start(&mut self, page: &mut Page, commands: &mut Commands) -> Result<()> {
        let launch = self
            .network
            .launch
            .as_ref()
            .ok_or("missing committed lobby")?;
        let humans = launch.view.players()?;
        let local = launch
            .view
            .members
            .iter()
            .position(|m| m.id == launch.local)
            .or_else(|| launch.is_spectator().then_some(0))
            .ok_or("missing local player")?;
        let options = self
            .network
            .launch_options
            .clone()
            .ok_or("race content is still loading")?;
        Self::start_preview(page, commands, LaunchPlan(options, humans, local));
        Ok(())
    }
    fn finish_launch(&mut self, selection: &Selection, commands: &mut Commands) -> Result<()> {
        let options = self.plan.as_ref().ok_or("missing launch plan")?.0.clone();
        self.player.0 = self.library.player(*selection, &self.player.0);
        if let Some(active) = self
            .campaigns
            .active(self.network.choice, *selection, &self.library)
        {
            commands.insert_resource(active);
        } else {
            commands.remove_resource::<super::campaign::Active>();
        }
        commands.insert_resource(crate::content::SelectionPaths::from_manifest(&options));
        if let Some(launch) = self.network.launch.take() {
            network::launch(launch, options, commands, &mut self.launch)?;
            self.network
                .retain_session(commands, &self.library, *selection);
        } else {
            self.launch.launch = nfm_config::LaunchMode::Offline { race: options };
        }
        self.phase.set_if_different(RacePhase::Preparing);
        Ok(())
    }
}
#[allow(
    clippy::too_many_lines,
    reason = "Keep menu action dispatch in one explicit transition table"
)]
pub(super) fn apply(
    mut actions: MessageReader<Action>,
    mut selection: ResMut<Selection>,
    mut page: ResMut<Page>,
    status: Res<PreviewStatus>,
    scene: Option<Res<preview::Scene>>,
    mut commands: Commands,
    mut control: Control,
) {
    for action in actions.read().copied() {
        #[cfg(target_os = "linux")]
        if let Some((id, _)) = control.nearby.guest_action(*page, &control.network) {
            match action {
                Action::GuestPairing(request, true) => control.nearby.host_pairing.approve(request),
                Action::GuestPairing(request, false) => {
                    control.nearby.host_pairing.decline(request);
                }
                Action::Back => control.nearby.host_pairing.decline(id),
                _ => {}
            }
            continue;
        }
        if control.network.operation_busy() && action != Action::Back {
            continue;
        }
        if !(control.discovery.ready
            || matches!(
                action,
                Action::Back
                    | Action::Controls
                    | Action::Nickname
                    | Action::EditTiming(_)
                    | Action::AutoPlanning
                    | Action::AdjustPlanning(_)
            )
            || action == Action::Confirm
                && matches!(*page, Page::Home | Page::Nickname | Page::Timing(_)))
        {
            continue;
        }
        if *page == Page::Starting
            && action != Action::Launch
            && !(action == Action::Back && control.plan.is_none())
        {
            continue;
        }
        if control.campaigns.reset.is_some() && !matches!(action, Action::Confirm | Action::Back) {
            continue;
        }
        // A pairing click can arrive in the frame that poll_connection fails.
        // Only Back may dismiss the terminal error for this attempt.
        if *page == Page::NearbyConnecting
            && control.network.error.is_some()
            && action != Action::Back
        {
            continue;
        }
        control.network.error = None;
        let preview_ready = matches!(*status, PreviewStatus::Ready)
            && scene.as_ref().is_some_and(|s| s.selection == *selection)
            && control.selectable(*page);
        let result = (|| -> Result<()> {
            match action {
                Action::Previous | Action::Next => {
                    let mut next = *selection;
                    let result = control.cycle(*page, &mut next, action == Action::Next);
                    selection.set_if_neq(next);
                    result?;
                }
                Action::CycleCategory
                    if matches!(*page, Page::Tracks | Page::Cars | Page::Lobby) =>
                {
                    let mut next = *selection;
                    control.category(*page, &mut next)?;
                    selection.set_if_neq(next);
                }
                Action::Back => {
                    if *page == Page::Starting {
                        commands.remove_resource::<super::offline::Preparing>();
                        commands.remove_resource::<crate::audio::MenuMusic>();
                        commands.remove_resource::<crate::audio::StageSong>();
                        *page = Page::Cars;
                        return Ok(());
                    }
                    if control.campaigns.reset.take().is_none() {
                        let was_lobby = *page == Page::Lobby;
                        control.back(&mut page, &mut selection);
                        if was_lobby
                            && *page != Page::Lobby
                            && let Some(scene) = &scene
                        {
                            commands.entity(scene.root).despawn();
                            commands.remove_resource::<preview::Scene>();
                        }
                        control.browser.align(*selection);
                    }
                }
                Action::Confirm => {
                    control.confirm(&mut page, &mut selection, preview_ready, &mut commands)?;
                }
                action if action.is_nearby_action() => {
                    control.nearby_action(action, &mut page, &selection)?;
                }
                Action::Connected
                    if matches!(*page, Page::Address | Page::NearbyConnecting)
                        && control.network.connected_address().is_some() =>
                {
                    control.confirm(&mut page, &mut selection, preview_ready, &mut commands)?;
                }
                action if action.is_pool_action() => control.pool_action(action, &mut page),
                Action::Controls => {
                    control.network.modal_parent = *page;
                    *page = Page::Controls;
                }
                Action::Nickname if control.settings_panel.open => control.edit_nickname(&mut page),
                Action::EditTiming(timing) if control.settings_panel.open => {
                    control.edit_timing(&mut page, timing);
                }
                Action::AutoPlanning
                    if *page == Page::Timing(super::settings::Timing::Planning) =>
                {
                    control.preferences.ai_planning_interval_ticks = None;
                    control.save_timing(&mut page, super::settings::Timing::Planning);
                }
                Action::AdjustPlanning(increase)
                    if *page == Page::Timing(super::settings::Timing::Planning) =>
                {
                    control.settings_panel.adjust_planning(increase)?;
                }
                action if action.is_paint_action(*page) => {
                    control.paint_action(action, &mut page, &mut selection, scene.as_deref())?;
                }
                Action::ToggleSpectating if *page == Page::Lobby => {
                    control.change_role(*selection)?;
                }
                Action::TransferHost(target) if *page == Page::Lobby => {
                    let defaults = control.race_defaults()?;
                    control.network.transfer_host(target, &defaults)?;
                }
                Action::Ready if *page == Page::Cars => control.toggle_ready(&selection)?,
                Action::ResetProgress if matches!(*page, Page::Tracks | Page::Cars) => {
                    control.campaigns.reset = control
                        .network
                        .choice
                        .is_campaign()
                        .then_some(control.network.choice);
                }
                Action::Preset
                    if *page == Page::Tracks
                        && control.network.choice == network::Choice::Freeplay =>
                {
                    control.preset(&mut selection);
                }
                action if action.is_room_action(*page) => {
                    control.room(action, &mut page, *selection)?;
                }
                Action::Rejoin if *page == Page::Lobby => {
                    control.rejoin(&mut page, &mut selection)?;
                }
                Action::NetworkStart => control.network_start(&mut page, &mut commands)?,
                Action::Launch if *page == Page::Starting => {
                    control.finish_launch(&selection, &mut commands)?;
                }
                _ => {}
            }
            Ok(())
        })();
        if let Err(error) = result {
            control.network.error = Some(error.to_string());
        }
    }
}
