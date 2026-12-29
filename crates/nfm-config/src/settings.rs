//! Local user preferences, independent from race/session launch configuration.
use crate::Error;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Preferred rate for new local races and casually hosted rooms.
    pub tick_hz: u32,
    /// Planning interval for new races; omitted automatically targets about 20 Hz.
    pub ai_planning_interval_ticks: Option<u16>,
    /// Local player identity, shared across races.
    pub nickname: Option<String>,
    /// Keep Bluetooth bonds created by this game after the link closes.
    pub keep_bluetooth_pairings: bool,
    pub display: Display,
    pub music: Music,
    pub effects: Effects,
    pub navigation: Navigation,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            tick_hz: 120,
            ai_planning_interval_ticks: None,
            nickname: None,
            keep_bluetooth_pairings: false,
            display: Display::default(),
            music: Music::default(),
            effects: Effects::default(),
            navigation: Navigation::default(),
        }
    }
}
impl Settings {
    /// # Errors
    /// Rejects malformed TOML, unknown fields and invalid preference values.
    pub fn parse(source: &str) -> Result<Self, Error> {
        let settings: Self = toml::from_str(source)?;
        if !(20..=240).contains(&settings.tick_hz) {
            return Err(Error::Invalid("tick_hz must be 20..240"));
        }
        if settings
            .ai_planning_interval_ticks
            .is_some_and(|ticks| !(1..=240).contains(&ticks))
        {
            return Err(Error::Invalid("ai_planning_interval_ticks must be 1..240"));
        }
        if settings
            .nickname
            .as_deref()
            .is_some_and(|name| !nfm_sim::player::valid_nickname(name))
        {
            return Err(Error::Invalid("nickname must be 1..24 characters"));
        }
        if settings.display.width == 0 || settings.display.height == 0 {
            return Err(Error::Invalid("display dimensions must be positive"));
        }
        if !(1..=4).contains(&settings.display.render_divisor) {
            return Err(Error::Invalid("render_divisor must be 1..4"));
        }
        if !settings.music.volume.is_finite()
            || !(0.0..=1.0).contains(&settings.music.volume)
            || settings
                .music
                .stage
                .is_some_and(|stage| !(1..=32).contains(&stage))
        {
            return Err(Error::Invalid("music requires volume 0..1 and stage 1..32"));
        }
        if !settings.effects.volume.is_finite() || !(0.0..=1.0).contains(&settings.effects.volume) {
            return Err(Error::Invalid("effects requires volume 0..1"));
        }
        Ok(settings)
    }
}

/// Local navigation aid; never part of shared race settings.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Navigation {
    #[default]
    Checkpoint,
    Opponent,
    Off,
}

/// Local race camera; independent of simulation and multiplayer settings.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CameraView {
    #[default]
    Chase,
    Orbit,
    Trackside,
}

/// Local geometry edge coverage. Kept independent from the graphics engine's
/// component type so preferences remain a portable configuration boundary.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum MsaaSamples {
    #[serde(rename = "off")]
    Off,
    #[default]
    #[serde(rename = "2x")]
    Two,
    #[serde(rename = "4x")]
    Four,
}

/// Local track shading. Cars keep their own materials in every mode.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TrackLighting {
    Flat,
    Simplified,
    #[default]
    Full,
}

/// Local menu color preference.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

/// Initial window size in logical pixels; scaling follows the operating system.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent on/off preferences map directly to display controls and TOML keys"
)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// Divide both physical dimensions of the 3D scene by this integer.
    pub render_divisor: u32,
    /// Use a floating-point scene target with a display tonemapping pass.
    pub hdr: bool,
    pub msaa: MsaaSamples,
    pub track_lighting: TrackLighting,
    pub car_shadows: bool,
    pub backdrop: bool,
    pub theme: ThemePreference,
    pub show_fps: bool,
    pub camera_view: CameraView,
}
impl Default for Display {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fullscreen: true,
            render_divisor: 1,
            hdr: true,
            msaa: MsaaSamples::default(),
            track_lighting: TrackLighting::default(),
            car_shadows: true,
            backdrop: true,
            theme: ThemePreference::default(),
            show_fps: true,
            camera_view: CameraView::default(),
        }
    }
}

/// Local sound effects gain, independent of soundtrack and simulation settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Effects {
    pub enabled: bool,
    /// Linear gain, 0..1; defaults to unattenuated source playback.
    pub volume: f32,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 1.0,
        }
    }
}

/// Local presentation options; never included in multiplayer content agreement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Music {
    pub enabled: bool,
    /// Linear gain, 0..1; defaults to unattenuated source playback.
    pub volume: f32,
    /// Override the soundtrack stage for practice/custom courses, 1..32.
    pub stage: Option<u8>,
    pub main_menu: MenuTrack,
    pub stage_selection: MenuTrack,
    pub car_selection: MenuTrack,
}

/// Bundled menu modules; any screen can use any of these tracks.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MenuTrack {
    Interface,
    Nfm1Stages,
    Nfm1Cars,
    Nfm2Menu,
    Nfm2Stages,
    Nfm2Cars,
}
impl Default for Music {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 1.0,
            stage: None,
            main_menu: MenuTrack::Interface,
            stage_selection: MenuTrack::Nfm2Stages,
            car_selection: MenuTrack::Nfm2Cars,
        }
    }
}
