//! Local preferences and a modal keyboard/controller settings page. Race rules
//! change only in the menu; the lobby host distributes them with the next race.
#![allow(clippy::needless_pass_by_value)]
mod storage;
mod view;
use super::{Defaults, network::NetworkMenu};
use crate::race::{Race, RacePlugin};
use bevy::{ecs::system::SystemParam, prelude::*};
pub(crate) use storage::Store;

#[derive(Resource, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Values {
    pub fullscreen: bool,
    pub hdr: bool,
    pub music_volume: f32,
    pub effects_volume: f32,
    pub tick_hz: u32,
}
impl Values {
    pub fn new(
        display: &nfm_config::Display,
        music: &nfm_config::Music,
        effects: &nfm_config::Effects,
        tick_hz: u32,
    ) -> Self {
        Self {
            fullscreen: display.fullscreen,
            hdr: display.hdr,
            music_volume: if music.enabled { music.volume } else { 0.0 },
            effects_volume: if effects.enabled { effects.volume } else { 0.0 },
            tick_hz,
        }
    }
    fn valid(&self) -> bool {
        [self.music_volume, self.effects_volume]
            .into_iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
            && (20..=240).contains(&self.tick_hz)
    }
    fn adjust(&mut self, row: Row, next: bool) {
        let step = if next { 1.0 } else { -1.0 };
        match row {
            Row::Fullscreen => self.fullscreen = !self.fullscreen,
            Row::Hdr => self.hdr = !self.hdr,
            Row::Music => {
                self.music_volume =
                    ((self.music_volume * 20.0).round() + step).clamp(0.0, 20.0) / 20.0;
            }
            Row::Effects => {
                self.effects_volume =
                    ((self.effects_volume * 20.0).round() + step).clamp(0.0, 20.0) / 20.0;
            }
            Row::TickRate => {
                self.tick_hz = self
                    .tick_hz
                    .saturating_add_signed(if next { 1 } else { -1 })
                    .clamp(20, 240);
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Row {
    #[default]
    Fullscreen,
    Hdr,
    Music,
    Effects,
    TickRate,
}
impl Row {
    pub(super) const ALL: [Self; 5] = [
        Self::Fullscreen,
        Self::Hdr,
        Self::Music,
        Self::Effects,
        Self::TickRate,
    ];
}
#[derive(Resource, Default)]
pub(crate) struct Panel {
    pub open: bool,
}
impl Panel {
    pub fn show(&mut self) {
        self.open = true;
    }
}
pub(super) fn install(app: &mut App, tick_hz: u32) {
    if !app.world().contains_resource::<Values>() {
        app.insert_resource(Values::new(
            &nfm_config::Display::default(),
            &nfm_config::Music::default(),
            &nfm_config::Effects::default(),
            tick_hz,
        ));
    }
    let snapshot = app.world().resource::<Values>().clone();
    if !app.world().contains_resource::<Store>() {
        app.insert_resource(Store::memory(snapshot));
    }
    app.add_message::<Change>()
        .init_resource::<Panel>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (
                input
                    .after(super::actions::apply)
                    .after(crate::race::handle_controls),
                view::update,
                storage::save,
            )
                .chain(),
        )
        .add_systems(PostUpdate, view::apply)
        .add_systems(OnEnter(crate::race::RacePhase::Menu), close)
        .add_systems(OnExit(crate::race::RacePhase::Menu), close);
}
#[derive(SystemParam)]
pub(super) struct Context<'w> {
    race: Option<Res<'w, Race>>,
    menu: Option<ResMut<'w, NetworkMenu>>,
    defaults: ResMut<'w, Defaults>,
    launch: ResMut<'w, RacePlugin>,
}
impl Context<'_> {
    pub(super) fn rate_locked(&self) -> bool {
        self.race.is_some()
            || self.menu.as_ref().is_some_and(|menu| {
                menu.launch.is_some() || menu.lobby.as_ref().is_some_and(|lobby| !lobby.is_host())
            })
    }
    pub(super) fn rate(&self, fallback: u32) -> u32 {
        if let Some(race) = &self.race {
            return race.definition.tick_hz();
        }
        self.menu
            .as_ref()
            .and_then(|m| m.lobby.as_ref())
            .and_then(|l| l.view())
            .map_or(fallback, |v| v.settings.tick_hz)
    }
    fn set_rate(&mut self, rate: u32) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(lobby) = self.menu.as_deref_mut().and_then(|m| m.lobby.as_mut()) {
            let mut settings = lobby.view().ok_or("still connecting")?.settings.clone();
            settings.tick_hz = rate;
            lobby.settings(settings)?;
        }
        self.defaults.race.tick_hz = rate;
        if let nfm_config::LaunchMode::Offline { race } = &mut self.launch.launch {
            race.tick_hz = rate;
        }
        Ok(())
    }
}
#[derive(Message, Clone, Copy)]
pub(super) enum Change {
    Adjust(Row, bool),
    Back,
}
pub(super) fn input(
    mut changes: MessageReader<Change>,
    mut panel: ResMut<Panel>,
    mut values: ResMut<Values>,
    mut context: Context,
) {
    if !panel.open {
        changes.clear();
        return;
    }
    for change in changes.read() {
        let Change::Adjust(row, next) = *change else {
            panel.open = false;
            return;
        };
        if row == Row::TickRate && context.rate_locked() {
            continue;
        }
        let mut updated = values.clone();
        if row == Row::TickRate {
            updated.tick_hz = context.rate(values.tick_hz);
        }
        updated.adjust(row, next);
        if row != Row::TickRate || context.set_rate(updated.tick_hz).is_ok() {
            values.set_if_neq(updated);
        }
    }
}

fn close(mut panel: ResMut<Panel>) {
    panel.open = false;
}
