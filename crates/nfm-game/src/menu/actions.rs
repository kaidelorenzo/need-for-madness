//! Menu navigation and the explicit handoff from previews to a race.
use super::{Action, LaunchPlan, Page, PreviewStatus, Selection, network, preview};
use crate::race::{LocalPlayer, RacePhase, RacePlugin};
use bevy::{ecs::system::SystemParam, prelude::*};
use nfm_sim::roster::PlayerCount;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(SystemParam)]
pub(super) struct Control<'w> {
    launch: ResMut<'w, RacePlugin>,
    player: ResMut<'w, LocalPlayer>,
    phase: ResMut<'w, NextState<RacePhase>>,
    plan: Option<Res<'w, LaunchPlan>>,
    exit: MessageWriter<'w, AppExit>,
    network: ResMut<'w, network::NetworkMenu>,
    campaigns: ResMut<'w, super::campaign::Campaigns>,
    library: Res<'w, super::library::Library>,
}
impl Control<'_> {
    fn cycle(&mut self, page: Page, selection: &mut Selection, next: bool) -> Result<()> {
        match page {
            Page::Home => self.network.cycle(next),
            Page::Tracks | Page::Cars => {
                self.campaigns
                    .cycle(self.network.choice, selection, page, next, &self.library);
                if page == Page::Cars {
                    self.network
                        .select(selection, &self.player.0, false, &self.library)?;
                }
            }
            Page::Lobby => {
                self.network.edit_settings(
                    if next { Action::Next } else { Action::Previous },
                    &self.library,
                )?;
                if let Some(view) = self
                    .network
                    .lobby
                    .as_ref()
                    .and_then(nfm_net::lobby::Lobby::view)
                {
                    let stage = view
                        .settings
                        .custom_stage
                        .as_ref()
                        .and_then(|key| {
                            self.library
                                .stages
                                .iter()
                                .position(|entry| &entry.key == key)
                        })
                        .unwrap_or_else(|| usize::from(view.settings.stage - 1));
                    if selection.stage != stage {
                        selection.stage = stage;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn car_parent(&self) -> Page {
        if self.network.lobby.is_some() {
            Page::Lobby
        } else {
            Page::Tracks
        }
    }
    fn back(&mut self, page: &mut Page) {
        *page = match *page {
            Page::Cars => self.car_parent(),
            Page::Address | Page::Lobby => {
                self.network.leave();
                Page::Home
            }
            Page::Nickname => self.network.nickname_parent,
            Page::Tracks => Page::Home,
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
        match *page {
            Page::Home => {
                if self.network.choice.single_player() {
                    self.campaigns.begin(self.network.choice, selection);
                    *page = Page::Tracks;
                } else {
                    self.network.address.clear();
                    *page = Page::Address;
                }
            }
            Page::Address => {
                let defaults = self
                    .launch
                    .launch
                    .selection()
                    .ok_or("missing menu defaults")?;
                self.network
                    .connect(selection, &self.player.0, defaults, &self.library)?;
                *page = Page::Lobby;
            }
            Page::Cars if self.network.lobby.is_some() => {
                self.ready_or_start(selection, preview_ready)?;
                *page = Page::Lobby;
            }
            Page::Nickname => self.save_nickname(page, selection)?,
            Page::Lobby => self.ready_or_start(selection, preview_ready)?,
            Page::Tracks | Page::Cars if preview_ready => {
                let defaults = self
                    .launch
                    .launch
                    .selection()
                    .ok_or("missing menu defaults")?;
                Self::start_preview(
                    page,
                    commands,
                    LaunchPlan(
                        self.campaigns
                            .options(self.network.choice, selection, defaults, &self.library)?
                            .with_players(&[self.library.player(*selection, &self.player.0)])?,
                        PlayerCount::new(1)?,
                        0,
                    ),
                );
            }
            _ => {}
        }
        Ok(())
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
            let defaults = self
                .launch
                .launch
                .selection()
                .ok_or("missing menu defaults")?;
            self.network.start(defaults)?;
        } else if !host || !self.network.ready() {
            self.toggle_ready(selection)?;
        } else {
            return Err("Waiting for every player to be ready".into());
        }
        Ok(())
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
        self.network
            .select(selection, &self.player.0, false, &self.library)?;
        *page = self.network.nickname_parent;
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
            .ok_or("missing local player")?;
        let options = nfm_content::manifest::Manifest::decode(&launch.manifest, humans)?
            .local_options(self.launch.assets.clone())?;
        Self::start_preview(page, commands, LaunchPlan(options, humans, local));
        Ok(())
    }
    fn finish_launch(&mut self, selection: &Selection, commands: &mut Commands) -> Result<()> {
        let options = self.plan.as_ref().ok_or("missing launch plan")?.0.clone();
        self.player.0 = self.library.player(*selection, &self.player.0);
        if let Some(edition) = self.network.choice.edition() {
            commands.insert_resource(super::campaign::active(edition, selection.stage + 1));
        } else {
            commands.remove_resource::<super::campaign::Active>();
        }
        commands.insert_resource(crate::content::SelectionPaths::from_manifest(&options));
        if let Some(launch) = self.network.launch.take() {
            network::launch(launch, options, commands, &mut self.launch)?;
        } else {
            self.launch.launch = nfm_config::LaunchMode::Offline { race: options };
        }
        self.phase.set_if_different(RacePhase::Connecting);
        Ok(())
    }
}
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
        if *page == Page::Starting && action != Action::Launch {
            continue;
        }
        if control.campaigns.reset.is_some() && !matches!(action, Action::Confirm | Action::Back) {
            continue;
        }
        control.network.error = None;
        let preview_ready = matches!(*status, PreviewStatus::Ready)
            && scene.as_ref().is_some_and(|s| s.selection == *selection);
        let result = (|| -> Result<()> {
            match action {
                Action::Previous | Action::Next => {
                    let mut next = *selection;
                    let result = control.cycle(*page, &mut next, action == Action::Next);
                    selection.set_if_neq(next);
                    result?;
                }
                Action::Back => {
                    if control.campaigns.reset.take().is_none() {
                        control.back(&mut page);
                    }
                }
                Action::Confirm => {
                    if control.campaigns.reset.is_some() {
                        control.campaigns.reset_confirmed();
                        control
                            .campaigns
                            .begin(control.network.choice, &mut selection);
                    } else {
                        control.confirm(&mut page, &mut selection, preview_ready, &mut commands)?;
                    }
                }
                Action::SelectCar if matches!(*page, Page::Tracks | Page::Lobby) => {
                    *page = Page::Cars;
                }
                Action::Nickname if matches!(*page, Page::Cars | Page::Lobby) => {
                    control.network.nickname =
                        control.player.0.nickname.clone().unwrap_or_default();
                    control.network.nickname_parent = *page;
                    *page = Page::Nickname;
                }
                Action::Paint if *page == Page::Cars => {
                    selection.cycle_paint();
                    control.network.select(
                        &selection,
                        &control.player.0,
                        false,
                        &control.library,
                    )?;
                }
                Action::Bots | Action::Laps | Action::Capacity if *page == Page::Lobby => {
                    control.network.edit_settings(action, &control.library)?;
                }
                Action::Ready if *page == Page::Lobby => control.toggle_ready(&selection)?,
                Action::ResetProgress if matches!(*page, Page::Tracks | Page::Cars) => {
                    control.campaigns.reset = control.network.choice.edition();
                }
                Action::Preset
                    if *page == Page::Tracks
                        && control.network.choice == network::Choice::Freeplay =>
                {
                    use nfm_content::campaign::Edition;
                    control.campaigns.preset = match control.campaigns.preset {
                        None => Some(Edition::Nfm1),
                        Some(Edition::Nfm1) => Some(Edition::Nfm2),
                        Some(Edition::Nfm2) => None,
                    };
                    if let Some(edition) = control.campaigns.preset {
                        selection.stage = edition.stage(0).unwrap() - 1;
                    }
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
