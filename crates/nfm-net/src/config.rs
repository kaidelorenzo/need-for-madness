//! Match-wide routing policy; authority remains independent of the input path.
use nfm_sim::roster::PlayerCount;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Routing {
    /// Send proposed inputs straight to the other players.
    Direct,
    /// Forward proposed inputs through the authority's socket.
    #[default]
    Relay,
}
impl std::str::FromStr for Routing {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "direct" => Ok(Self::Direct),
            "relay" => Ok(Self::Relay),
            _ => Err("routing must be direct or relay".into()),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchConfig {
    pub players: PlayerCount,
    pub routing: Routing,
}
