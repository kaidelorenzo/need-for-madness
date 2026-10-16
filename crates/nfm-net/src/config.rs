//! Match-wide routing policy for cooperative input exchange.
use nfm_sim::roster::PlayerCount;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Routing {
    /// Send proposed inputs straight to the other players.
    Direct,
    /// Forward proposed inputs through the coordinator's socket.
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MatchConfig {
    pub players: PlayerCount,
    pub routing: Routing,
}
