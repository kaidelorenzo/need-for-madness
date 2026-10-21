//! Local preferences and a modal keyboard/controller settings page. Race rules
//! change only in the menu; the lobby host distributes them with the next race.
#![allow(clippy::needless_pass_by_value)]
mod storage;
mod view;
use super::{Defaults, Page, network::NetworkMenu};
use crate::{
    input::ControllerInput,
    race::{Race, RacePlugin},
};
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
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Row {
    #[default]
    Fullscreen,
    Hdr,
    Music,
    Effects,
    TickRate,
}
impl Row {
    const ALL: [Self; 5] = [
        Self::Fullscreen,
        Self::Hdr,
        Self::Music,
        Self::Effects,
        Self::TickRate,
    ];
    fn cycle(self, next: bool) -> Self {
        let index = Self::ALL.iter().position(|row| *row == self).unwrap();
        Self::ALL[(index + if next { 1 } else { Self::ALL.len() - 1 }) % Self::ALL.len()]
    }
}
#[derive(Resource, Default)]
pub(crate) struct Panel {
    pub open: bool,
    selected: Row,
    just_opened: bool,
}
impl Panel {
    pub fn show(&mut self) {
        self.open = true;
        self.just_opened = true;
        self.selected = Row::default();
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
    app.init_resource::<Panel>()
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
struct Context<'w> {
    race: Option<Res<'w, Race>>,
    menu: Option<ResMut<'w, NetworkMenu>>,
    defaults: ResMut<'w, Defaults>,
    launch: ResMut<'w, RacePlugin>,
    page: Option<Res<'w, Page>>,
}
impl Context<'_> {
    fn rate_locked(&self) -> bool {
        self.race.is_some()
            || self.menu.as_ref().is_some_and(|menu| {
                menu.launch.is_some() || menu.lobby.as_ref().is_some_and(|lobby| !lobby.is_host())
            })
    }
    fn rate(&self, fallback: u32) -> u32 {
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
fn input(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<ControllerInput>,
    mut panel: ResMut<Panel>,
    mut values: ResMut<Values>,
    mut context: Context,
) {
    if panel.just_opened {
        panel.just_opened = false;
        return;
    }
    if !panel.open {
        if context
            .page
            .as_ref()
            .is_some_and(|p| !p.accepts_text() && **p != Page::Starting)
            && (keys.just_pressed(KeyCode::F4)
                || controller.just_pressed(GamepadButton::LeftTrigger))
        {
            panel.show();
            panel.just_opened = false;
        }
        return;
    }
    if keys.just_pressed(KeyCode::Escape)
        || keys.just_pressed(KeyCode::Backspace)
        || controller.just_pressed(GamepadButton::East)
        || controller.just_pressed(GamepadButton::Start)
    {
        panel.open = false;
        return;
    }
    if keys.just_pressed(KeyCode::ArrowUp) || controller.just_pressed(GamepadButton::DPadUp) {
        panel.selected = panel.selected.cycle(false);
    }
    if keys.just_pressed(KeyCode::ArrowDown) || controller.just_pressed(GamepadButton::DPadDown) {
        panel.selected = panel.selected.cycle(true);
    }
    let next = keys.just_pressed(KeyCode::ArrowRight)
        || keys.just_pressed(KeyCode::Enter)
        || controller.just_pressed(GamepadButton::DPadRight)
        || controller.just_pressed(GamepadButton::South);
    let prev =
        keys.just_pressed(KeyCode::ArrowLeft) || controller.just_pressed(GamepadButton::DPadLeft);
    if (next || prev) && !(panel.selected == Row::TickRate && context.rate_locked()) {
        let mut updated = values.clone();
        if panel.selected == Row::TickRate {
            updated.tick_hz = context.rate(values.tick_hz);
        }
        updated.adjust(panel.selected, next);
        if panel.selected != Row::TickRate || context.set_rate(updated.tick_hz).is_ok() {
            values.set_if_neq(updated);
        }
    }
}

fn close(mut panel: ResMut<Panel>) {
    panel.open = false;
    panel.just_opened = false;
}
