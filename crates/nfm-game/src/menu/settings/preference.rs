//! Shared descriptions for the Settings list and the focused setting's default.
use super::{Row, Timing, Values};
use crate::menu::{Action, navigation::Intent};
use bevy::math::UVec2;

#[derive(Clone, Copy)]
pub(in crate::menu) enum Preference {
    Nickname,
    Timing(Timing),
    Row(Row),
}

impl Preference {
    pub(in crate::menu) fn from_intent(intent: Intent) -> Option<Self> {
        match intent {
            Intent::Menu(Action::Nickname) => Some(Self::Nickname),
            Intent::Menu(Action::EditTiming(timing)) => Some(Self::Timing(timing)),
            Intent::Setting(row, _) => Some(Self::Row(row)),
            _ => None,
        }
    }

    pub(in crate::menu) fn label(self, values: &Values, size: UVec2) -> String {
        match self {
            Self::Nickname => "Edit nickname".into(),
            Self::Timing(timing) => timing.label(values),
            Self::Row(row) => match row {
                Row::Fullscreen => format!("Fullscreen: {}", on_off(values.display.fullscreen)),
                Row::Resolution => {
                    crate::display::resolution::label(size, values.display.render_divisor)
                }
                Row::Hdr => format!("HDR: {}", on_off(values.display.hdr)),
                Row::TrackLighting => format!(
                    "Track lighting: {}",
                    match values.display.track_lighting {
                        nfm_config::TrackLighting::Flat => "Flat",
                        nfm_config::TrackLighting::Simplified => "Simplified",
                        nfm_config::TrackLighting::Full => "Full",
                    }
                ),
                Row::CarShadows => format!("Car shadows: {}", on_off(values.display.car_shadows)),
                Row::Backdrop => format!("Sky scenery: {}", on_off(values.display.backdrop)),
                Row::Msaa => format!(
                    "MSAA: {}",
                    match values.display.msaa {
                        nfm_config::MsaaSamples::Off => "Off",
                        nfm_config::MsaaSamples::Two => "2x",
                        nfm_config::MsaaSamples::Four => "4x",
                    }
                ),
                Row::Fps => format!("FPS counter: {}", on_off(values.display.show_fps)),
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                Row::KeepPairings => format!(
                    "Keep Bluetooth pairings: {}",
                    on_off(values.keep_bluetooth_pairings)
                ),
                Row::Theme => format!(
                    "Theme: {}",
                    match values.display.theme {
                        nfm_config::ThemePreference::System => "System",
                        nfm_config::ThemePreference::Light => "Light",
                        nfm_config::ThemePreference::Dark => "Dark",
                    }
                ),
                Row::Music => format!("Music volume: {:.0}%", values.music_volume() * 100.0),
                Row::Effects => format!("Effects volume: {:.0}%", values.effects_volume() * 100.0),
            },
        }
    }

    pub(in crate::menu) fn modified(self, values: &Values, defaults: &Values) -> bool {
        match self {
            Self::Nickname => values.nickname != defaults.nickname,
            Self::Timing(Timing::Physics) => values.tick_hz != defaults.tick_hz,
            Self::Timing(Timing::Planning) => {
                values.ai_planning_interval_ticks != defaults.ai_planning_interval_ticks
            }
            Self::Row(row) => match row {
                Row::Fullscreen => values.display.fullscreen != defaults.display.fullscreen,
                Row::Resolution => values.display.render_divisor != defaults.display.render_divisor,
                Row::Hdr => values.display.hdr != defaults.display.hdr,
                Row::TrackLighting => {
                    values.display.track_lighting != defaults.display.track_lighting
                }
                Row::CarShadows => values.display.car_shadows != defaults.display.car_shadows,
                Row::Backdrop => values.display.backdrop != defaults.display.backdrop,
                Row::Msaa => values.display.msaa != defaults.display.msaa,
                Row::Fps => values.display.show_fps != defaults.display.show_fps,
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                Row::KeepPairings => {
                    values.keep_bluetooth_pairings != defaults.keep_bluetooth_pairings
                }
                Row::Theme => values.display.theme != defaults.display.theme,
                Row::Music => {
                    (values.music_volume() - defaults.music_volume()).abs() > f32::EPSILON
                }
                Row::Effects => {
                    (values.effects_volume() - defaults.effects_volume()).abs() > f32::EPSILON
                }
            },
        }
    }

    pub(super) fn default_label(self, defaults: &Values) -> String {
        match self {
            Self::Nickname => "Nickname: Unset".into(),
            Self::Timing(Timing::Physics) => {
                format!("Simulation tick rate: {} Hz", defaults.tick_hz)
            }
            _ => self.label(defaults, UVec2::ZERO),
        }
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}
