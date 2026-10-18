//! One endpoint and its process identity travel together throughout discovery and gameplay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Endpoint {
    #[serde(with = "crate::protocol::socket_address")]
    pub address: std::net::SocketAddr,
    pub nonce: u64,
}
