//! One endpoint and its process identity travel together throughout discovery and gameplay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Endpoint {
    pub address: crate::link::Route,
    pub nonce: u64,
}

/// A service on a native nearby peer; it is deliberately not an IP address.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct NativeAddress {
    pub node: u64,
    pub port: u16,
}
impl std::fmt::Display for NativeAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "nearby:{:016x}:{}", self.node, self.port)
    }
}

// Dedicated-server endpoints never leave the IP transport or enter the lobby codec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IpEndpoint {
    pub address: std::net::SocketAddr,
    pub nonce: u64,
}
