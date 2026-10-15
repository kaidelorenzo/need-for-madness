//! A validated match roster shared by simulation, transport, and presentation.
use bevy_ecs::prelude::Resource;
pub const MAX_PLAYERS: usize = 256;
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerCount(u16);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidPlayerCount;
impl std::fmt::Display for InvalidPlayerCount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "player count must be between 1 and {MAX_PLAYERS}")
    }
}
impl std::error::Error for InvalidPlayerCount {}
impl Default for PlayerCount {
    fn default() -> Self {
        Self(2)
    }
}
impl PlayerCount {
    /// # Errors
    /// Rejects empty rosters and rosters exceeding the bounded protocol capacity.
    pub fn new(count: usize) -> Result<Self, InvalidPlayerCount> {
        if !(1..=MAX_PLAYERS).contains(&count) {
            return Err(InvalidPlayerCount);
        }
        Ok(Self(u16::try_from(count).map_err(|_| InvalidPlayerCount)?))
    }
    #[must_use]
    pub fn get(self) -> usize {
        usize::from(self.0)
    }
}

impl std::str::FromStr for PlayerCount {
    type Err = InvalidPlayerCount;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value.parse().map_err(|_| InvalidPlayerCount)?)
    }
}
impl std::fmt::Display for PlayerCount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}
