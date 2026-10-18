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
    pub input_window: InputWindow,
}

/// Server-owned acceptance budget, negotiated before GGRS starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct InputWindow(u16);
impl Default for InputWindow {
    fn default() -> Self {
        Self(150)
    }
}
impl TryFrom<u16> for InputWindow {
    type Error = &'static str;
    fn try_from(ms: u16) -> Result<Self, Self::Error> {
        if ms > 250 {
            return Err("input_window_ms must be 0..250");
        }
        Ok(Self(ms))
    }
}
impl From<InputWindow> for u16 {
    fn from(window: InputWindow) -> Self {
        window.0
    }
}
impl InputWindow {
    #[must_use]
    pub fn ticks(self, hz: u32) -> u32 {
        (u32::from(self.0) * hz).div_ceil(1000)
    }
}

/// About 500 ms of prediction, below GGRS's fixed 128-frame input queues.
#[must_use]
pub fn prediction_window(tick_hz: u32) -> usize {
    usize::try_from(tick_hz.div_ceil(2).clamp(8, 120)).unwrap_or(120)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prediction_window_stays_below_ggrs_queue_capacity_at_every_rate() {
        for hz in 20..=240 {
            let frames = prediction_window(hz);
            assert!((8..=120).contains(&frames));
            let expected = (f64::from(hz) / 2.0).clamp(8.0, 120.0);
            assert!((f64::from(u32::try_from(frames).unwrap()) - expected).abs() < 1.0);
        }
    }
}
