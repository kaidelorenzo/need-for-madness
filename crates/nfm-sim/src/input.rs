//! Tick-indexed controls. Opposing controls remain legal: the original handles them in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "WireInput", into = "WireInput")]
pub struct Input {
    bits: u8,
    restart: Option<u32>,
}

// GGRS groups several players' inputs using the default input's Bincode size.
// Keep that encoding fixed-width even when a restart command is absent.
#[derive(serde::Serialize, serde::Deserialize)]
struct WireInput {
    bits: u8,
    restart: bool,
    round: u32,
}
impl From<Input> for WireInput {
    fn from(input: Input) -> Self {
        Self {
            bits: input.bits,
            restart: input.restart.is_some(),
            round: input.restart.unwrap_or(0),
        }
    }
}
impl TryFrom<WireInput> for Input {
    type Error = InvalidInput;
    fn try_from(input: WireInput) -> Result<Self, Self::Error> {
        let buttons = Self::try_from(input.bits)?;
        Ok(if input.restart {
            buttons.with_restart(input.round)
        } else {
            buttons
        })
    }
}

impl Input {
    pub const UP: u8 = 1;
    pub const DOWN: u8 = 2;
    pub const LEFT: u8 = 4;
    pub const RIGHT: u8 = 8;
    pub const HANDBRAKE: u8 = 16;
    pub const NEUTRAL: Self = Self {
        bits: 0,
        restart: None,
    };

    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !31 == 0 {
            Some(Self {
                bits,
                restart: None,
            })
        } else {
            None
        }
    }
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.bits
    }
    #[must_use]
    pub const fn pressed(self, control: u8) -> bool {
        self.bits & control != 0
    }
    /// Vote to restart this round. Stale commands cannot vote in the next round.
    #[must_use]
    pub const fn with_restart(self, round: u32) -> Self {
        Self {
            restart: Some(round),
            ..self
        }
    }
    #[must_use]
    pub const fn restart(self) -> Option<u32> {
        self.restart
    }
    #[must_use]
    pub const fn without_restart(self) -> Self {
        Self {
            restart: None,
            ..self
        }
    }
    #[must_use]
    pub const fn without_driving(self) -> Self {
        Self { bits: 0, ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("input contains unknown control bits")]
pub struct InvalidInput;
impl TryFrom<u8> for Input {
    type Error = InvalidInput;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::from_bits(value).ok_or(InvalidInput)
    }
}
impl From<Input> for u8 {
    fn from(value: Input) -> Self {
        value.bits()
    }
}
