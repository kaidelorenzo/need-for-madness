//! Named controls shared by gameplay sampling and their on-screen prompts.
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Select,
    Back,
    Previous,
    Next,
    MenuUp,
    MenuDown,
    Accelerate,
    Brake,
    Left,
    Right,
    TrickUp,
    TrickDown,
    Trick,
    Fly,
    Camera,
    LookLeft,
    LookRight,
    Navigation,
    Details,
    Pause,
    Restart,
    Music,
    Effects,
}
impl Action {
    pub fn keys(self) -> &'static [KeyCode] {
        use KeyCode::{
            ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Enter, Escape, F3, KeyA, KeyD, KeyM, KeyN,
            KeyR, KeyS, KeyV, KeyW, KeyX, KeyZ, Space, Tab,
        };
        match self {
            Self::Select => &[Enter, Space],
            Self::Back | Self::Pause => &[Escape],
            Self::Previous => &[ArrowLeft],
            Self::Next => &[ArrowRight],
            Self::MenuUp => &[ArrowUp],
            Self::MenuDown => &[ArrowDown],
            Self::Accelerate | Self::TrickUp => &[ArrowUp, KeyW],
            Self::Brake | Self::TrickDown => &[ArrowDown, KeyS],
            Self::Left => &[ArrowLeft, KeyA],
            Self::Right => &[ArrowRight, KeyD],
            Self::Trick => &[Space],
            Self::Fly => &[ArrowUp, ArrowDown],
            Self::Camera => &[KeyV],
            Self::LookLeft => &[KeyZ],
            Self::LookRight => &[KeyX],
            Self::Navigation => &[Tab],
            Self::Details => &[F3],
            Self::Restart => &[KeyR],
            Self::Music => &[KeyM],
            Self::Effects => &[KeyN],
        }
    }
    pub fn buttons(self) -> &'static [GamepadButton] {
        use GamepadButton::{
            DPadDown, DPadLeft, DPadRight, DPadUp, East, LeftThumb, LeftTrigger, LeftTrigger2,
            North, RightThumb, RightTrigger, RightTrigger2, Select, South, Start, West,
        };
        match self {
            Self::Select | Self::Accelerate => &[South],
            Self::Back | Self::Brake => &[East],
            Self::Previous | Self::Restart => &[LeftTrigger],
            Self::Next | Self::Trick => &[RightTrigger],
            Self::MenuUp | Self::TrickUp => &[DPadUp],
            Self::MenuDown | Self::TrickDown => &[DPadDown],
            Self::Left => &[DPadLeft],
            Self::Right => &[DPadRight],
            Self::Fly => &[South, East],
            Self::Camera => &[North],
            Self::LookLeft => &[LeftTrigger2],
            Self::LookRight => &[RightTrigger2],
            Self::Navigation => &[West],
            Self::Details => &[Select],
            Self::Pause => &[Start],
            Self::Music => &[LeftThumb],
            Self::Effects => &[RightThumb],
        }
    }
}
