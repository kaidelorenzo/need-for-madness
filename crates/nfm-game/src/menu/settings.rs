//! Local preferences and a modal keyboard/controller settings page.
//! New races use local timing preferences; connected rooms retain their agreed rules.
#![allow(clippy::needless_pass_by_value)]
mod hdr;
mod preference;
pub(super) use preference::Preference;
mod storage;
mod timing;
pub(crate) use timing::Timing;
mod view;
use bevy::prelude::*;
pub(crate) use storage::Store;

#[derive(Resource, Clone, Debug, PartialEq, Deref, DerefMut)]
pub(crate) struct Values(pub nfm_config::Settings);
/// Explicit launch files keep their simulation settings for this session.
#[derive(Resource, Default)]
pub(crate) struct ConfiguredRace(pub bool);
impl Values {
    pub fn new(settings: nfm_config::Settings) -> Self {
        Self(settings)
    }
    pub fn music_volume(&self) -> f32 {
        if self.music.enabled {
            self.music.volume
        } else {
            0.0
        }
    }
    pub fn effects_volume(&self) -> f32 {
        if self.effects.enabled {
            self.effects.volume
        } else {
            0.0
        }
    }
    fn adjust(&mut self, row: Row, next: bool, size: UVec2) {
        let step = if next { 1.0 } else { -1.0 };
        match row {
            Row::Fullscreen => self.display.fullscreen = !self.display.fullscreen,
            Row::Resolution => {
                self.display.render_divisor =
                    crate::display::resolution::cycle(size, self.display.render_divisor, next);
            }
            Row::Hdr => self.display.hdr = !self.display.hdr,
            Row::TrackLighting => {
                use nfm_config::TrackLighting::{Flat, Full, Simplified};
                self.display.track_lighting = match (self.display.track_lighting, next) {
                    (Full, true) | (Flat, false) => Simplified,
                    (Simplified, true) | (Full, false) => Flat,
                    (Flat, true) | (Simplified, false) => Full,
                };
            }
            Row::CarShadows => self.display.car_shadows = !self.display.car_shadows,
            Row::Backdrop => self.display.backdrop = !self.display.backdrop,
            Row::Fps => self.display.show_fps = !self.display.show_fps,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            Row::KeepPairings => self.keep_bluetooth_pairings = !self.keep_bluetooth_pairings,
            Row::Theme => {
                use nfm_config::ThemePreference::{Dark, Light, System};
                self.display.theme = match (self.display.theme, next) {
                    (System, true) | (Dark, false) => Light,
                    (Light, true) | (System, false) => Dark,
                    (Dark, true) | (Light, false) => System,
                };
            }
            Row::Msaa => {
                use nfm_config::MsaaSamples::{Four, Off, Two};
                self.display.msaa = match (self.display.msaa, next) {
                    (Off, true) | (Four, false) => Two,
                    (Two, true) | (Off, false) => Four,
                    (Four, true) | (Two, false) => Off,
                };
            }
            Row::Music => {
                self.music.volume =
                    ((self.music_volume() * 20.0).round() + step).clamp(0.0, 20.0) / 20.0;
                self.music.enabled = true;
            }
            Row::Effects => {
                self.effects.volume =
                    ((self.effects_volume() * 20.0).round() + step).clamp(0.0, 20.0) / 20.0;
                self.effects.enabled = true;
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Row {
    #[default]
    Fullscreen,
    Resolution,
    Hdr,
    Msaa,
    TrackLighting,
    CarShadows,
    Backdrop,
    Fps,
    Theme,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    KeepPairings,
    Music,
    Effects,
}
impl Row {
    pub(super) const ALL: &'static [Self] = &[
        Self::Fullscreen,
        Self::Resolution,
        Self::Hdr,
        Self::Msaa,
        Self::TrackLighting,
        Self::CarShadows,
        Self::Backdrop,
        Self::Fps,
        Self::Theme,
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        Self::KeepPairings,
        Self::Music,
        Self::Effects,
    ];
}
#[derive(Resource, Default)]
pub(crate) struct Panel {
    pub open: bool,
    pub(super) physical_size: UVec2,
    pub timing: String,
    pub(crate) closing: bool,
    pub(crate) warm_scene: bool,
}
impl Panel {
    pub fn show(&mut self) {
        self.open = true;
    }
}
pub(super) fn install(app: &mut App) {
    hdr::install(app);
    if !app.world().contains_resource::<Values>() {
        app.insert_resource(Values::new(nfm_config::Settings::default()));
    }
    app.add_message::<Change>()
        .init_resource::<ConfiguredRace>()
        .init_resource::<Panel>()
        .init_resource::<Store>()
        .add_systems(Startup, view::spawn)
        .add_systems(
            Update,
            (
                input
                    .after(super::actions::apply)
                    .after(crate::race::handle_controls),
                storage::poll_writes,
                view::update,
            )
                .chain(),
        )
        .add_systems(
            PostUpdate,
            (
                view::apply,
                view::details,
                view::style.run_if(resource_changed::<super::theme::Theme>),
            ),
        )
        .add_systems(
            Last,
            storage::flush_on_exit.in_set(bevy::app::OnAppExitSystems),
        )
        .add_systems(OnEnter(crate::race::RacePhase::Menu), close)
        .add_systems(OnExit(crate::race::RacePhase::Menu), close);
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
    mut store: ResMut<Store>,
    handoff: Option<Res<hdr::Transition>>,
    rendering: Option<Res<crate::presentation::RenderingSettings>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let size = windows.single().ok().map(Window::physical_size);
    if panel.physical_size != size.unwrap_or_default() {
        panel.physical_size = size.unwrap_or_default();
    }
    let matches_current = |request: &hdr::Request, values: &Values| {
        size.is_some_and(|size| request.matches_display(&values.display, size))
    };
    let pending = |values: &Values| {
        handoff.as_ref().is_some_and(|handoff| {
            handoff
                .request
                .as_ref()
                .is_some_and(|request| !request.finished() || !matches_current(request, values))
                || size.is_some_and(|size| size.min_element() > 0)
                    && rendering.as_ref().is_some_and(|r| {
                        r.hdr != values.display.hdr || r.msaa != values.display.msaa
                    })
        })
    };
    if !panel.open {
        changes.clear();
        return;
    }
    if panel.closing || handoff.as_ref().is_some_and(|handoff| handoff.active()) {
        changes.clear();
        if pending(&values) {
            panel.closing = true;
            panel.warm_scene = handoff
                .as_ref()
                .and_then(|handoff| handoff.request.as_ref())
                .is_some_and(|request| request.configured() && matches_current(request, &values));
        } else {
            close(panel);
        }
        return;
    }
    for change in changes.read() {
        let Change::Adjust(row, next) = *change else {
            if pending(&values) {
                panel.closing = true;
            } else {
                close(panel);
            }
            return;
        };
        let mut updated = values.clone();
        updated.adjust(row, next, panel.physical_size);
        if *values != updated {
            store.save(&updated);
        }
        values.set_if_neq(updated);
    }
}

fn close(mut panel: ResMut<Panel>) {
    panel.open = false;
    panel.closing = false;
    panel.warm_scene = false;
}
