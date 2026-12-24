//! Match-wide routing policy for cooperative input exchange.
use nfm_sim::roster::PlayerCount;
use std::net::SocketAddr;

/// Only the host selects race settings and roster size; joiners need its address.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Casual {
    Host {
        #[serde(default = "casual_bind")]
        bind: SocketAddr,
        players: PlayerCount,
        #[serde(default)]
        advertise: Option<SocketAddr>,
    },
    Join {
        host: SocketAddr,
        #[serde(default)]
        bind: Option<SocketAddr>,
        #[serde(default)]
        advertise: Option<SocketAddr>,
    },
}
fn casual_bind() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], 7000))
}
impl Casual {
    #[must_use]
    pub fn receives_settings(&self) -> bool {
        matches!(self, Self::Join { .. })
    }
    #[must_use]
    pub fn humans(&self) -> Option<PlayerCount> {
        if let Self::Host { players, .. } = self {
            Some(*players)
        } else {
            None
        }
    }
    /// # Errors
    /// Rejects invalid rosters, unreachable invitations and incompatible endpoint families.
    pub fn validate(&self) -> Result<(), &'static str> {
        let (bind, advertise) = match *self {
            Self::Host {
                bind,
                players,
                advertise,
            } => {
                if !crate::lobby::CAPACITIES.contains(&players.get()) {
                    return Err("casual hosting needs 2..7 humans");
                }
                (bind, advertise)
            }
            Self::Join {
                host,
                bind,
                advertise,
            } => {
                if !reachable(host) {
                    return Err("casual join needs a reachable host address");
                }
                let bind = bind.unwrap_or_else(|| unspecified(host));
                if bind.is_ipv4() != host.is_ipv4() {
                    return Err("bind and host address families must match");
                }
                (bind, advertise)
            }
        };
        if bind.ip().is_multicast()
            || advertise
                .is_some_and(|address| !reachable(address) || address.is_ipv4() != bind.is_ipv4())
        {
            return Err("advertise must be reachable and match the bind address family");
        }
        Ok(())
    }
}
pub(crate) fn reachable(address: SocketAddr) -> bool {
    address.port() != 0 && !address.ip().is_unspecified() && !address.ip().is_multicast()
}
pub(crate) fn unspecified(address: SocketAddr) -> SocketAddr {
    if address.is_ipv4() {
        SocketAddr::from(([0, 0, 0, 0], 0))
    } else {
        SocketAddr::from(([0; 8], 0))
    }
}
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
