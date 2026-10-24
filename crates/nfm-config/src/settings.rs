//! Local user preferences, independent from race/session launch configuration.
use crate::Error;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Default for races started from the menu; explicit race configs own their rate.
    pub tick_hz: u32,
    pub display: Display,
    pub music: Music,
    pub effects: Effects,
    pub navigation: Navigation,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            tick_hz: nfm_sim::race::TICK_HZ,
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
            return Err(Error::Invalid("settings tick_hz must be 20..240"));
        }
        if settings.display.width == 0 || settings.display.height == 0 {
            return Err(Error::Invalid("display dimensions must be positive"));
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

/// Initial window size in logical pixels; scaling follows the operating system.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// Use a floating-point scene target with a display tonemapping pass.
    pub hdr: bool,
    pub camera_view: CameraView,
}
impl Default for Display {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fullscreen: true,
            hdr: true,
            camera_view: CameraView::default(),
        }
    }
}

/// Local sound effects gain, independent of soundtrack and simulation settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Effects {
    pub enabled: bool,
    /// Linear gain, 0..1.
    pub volume: f32,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.7,
        }
    }
}

/// Local presentation options; never included in multiplayer content agreement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Music {
    pub enabled: bool,
    /// Linear gain, 0..1.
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
            volume: 0.6,
            stage: None,
            main_menu: MenuTrack::Interface,
            stage_selection: MenuTrack::Nfm2Stages,
            car_selection: MenuTrack::Nfm2Cars,
        }
    }
}
