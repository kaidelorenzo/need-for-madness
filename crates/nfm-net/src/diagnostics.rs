//! Disposable transport measurements. Never used as simulation inputs.
#[derive(Clone, Debug)]
pub struct Connection {
    /// None identifies the authority server; Some identifies a human peer slot.
    pub player: Option<u8>,
    /// GGRS round-trip estimate in milliseconds. None while measurements warm up.
    pub ping_ms: Option<u128>,
    pub interrupted: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Diagnostics {
    pub connections: Vec<Connection>,
    /// Unique local input proposals rejected by the authority, across race restarts.
    /// None when this connection has no authoritative input-rejection policy.
    pub dropped_ticks: Option<u64>,
    pub confirmation_lag_ms: u64,
    pub waiting: bool,
    pub rollbacks: u32,
    pub replayed_frames: u64,
}

pub(crate) fn confirmation_lag(frame: u32, confirmed: Option<u32>, hz: u32) -> u64 {
    u64::from(frame.saturating_sub(confirmed.map_or(0, |tick| tick.saturating_add(1)))) * 1_000
        / u64::from(hz)
}
