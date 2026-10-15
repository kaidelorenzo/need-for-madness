//! Tick-indexed controls. Opposing controls remain legal: the original handles them in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Input(u8);

impl Input {
    pub const UP: u8 = 1;
    pub const DOWN: u8 = 2;
    pub const LEFT: u8 = 4;
    pub const RIGHT: u8 = 8;
    pub const HANDBRAKE: u8 = 16;
    pub const NEUTRAL: Self = Self(0);

    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !31 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }
    #[must_use]
    pub const fn pressed(self, control: u8) -> bool {
        self.0 & control != 0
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
