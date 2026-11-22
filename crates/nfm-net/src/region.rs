//! In-memory regional discovery. Each process publishes only its own directory;
//! authenticated links push revisions and resynchronize on reconnect.
mod link;
mod node;
use crate::rooms::Room;
pub use node::{Event, Node};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
pub const MAX_INSTANCES: usize = 32;
pub const MAX_TRANSFER: usize = 64 * 1024 * 1024 + 512 * 1024;
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub name: String,
    pub bind: SocketAddr,
    pub advertise: SocketAddr,
    pub public: SocketAddr,
    #[serde(default)]
    pub peers: Vec<SocketAddr>,
    /// Environment variable containing a shared regional secret (at least 32 bytes).
    pub secret_env: String,
}
impl Config {
    /// # Errors
    /// Rejects incomplete regions, wildcard advertisements and oversized peer lists.
    pub fn validate(&self) -> crate::Result<()> {
        if self.name.is_empty()
            || self.name.len() > 64
            || self.secret_env.is_empty()
            || !crate::config::reachable(self.advertise)
            || !crate::config::reachable(self.public)
            || self.peers.len() >= MAX_INSTANCES
            || self.peers.iter().any(|a| !crate::config::reachable(*a))
        {
            return Err(crate::Error::Setup("invalid regional server configuration"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub id: u64,
    pub internal: SocketAddr,
    pub public: SocketAddr,
    pub draining: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub enum Transfer {
    Offer {
        id: u64,
        room: Room,
        #[serde(
            deserialize_with = "bytes",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        state: Vec<u8>,
    },
    Prepared {
        id: u64,
        room: Room,
    },
    Commit {
        id: u64,
        room: Room,
    },
    Committed {
        id: u64,
        room: Room,
    },
    Abort {
        id: u64,
    },
    Aborted {
        id: u64,
    },
    Rejected {
        id: u64,
        reason: String,
    },
}
fn bytes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    crate::protocol::bounded_bytes::<_, MAX_TRANSFER>(d)
}
#[derive(Clone, Serialize, Deserialize)]
enum Message {
    Snapshot {
        revision: u64,
        instance: Instance,
        #[serde(deserialize_with = "room_list")]
        rooms: Vec<Room>,
    },
    Delta {
        revision: u64,
        instance: Instance,
        #[serde(deserialize_with = "room_list")]
        upsert: Vec<Room>,
        #[serde(deserialize_with = "removed")]
        remove: Vec<u64>,
    },
    Resync,
    Peers(#[serde(deserialize_with = "instances")] Vec<Instance>),
    Heartbeat,
    Transfer(Box<Transfer>),
}
fn room_list<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Room>, D::Error> {
    crate::protocol::Bounded::<_, { crate::rooms::MAX_ROOMS }>::deserialize(d).map(|v| v.0)
}
fn removed<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u64>, D::Error> {
    crate::protocol::Bounded::<_, { crate::rooms::MAX_ROOMS }>::deserialize(d).map(|v| v.0)
}
fn instances<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Instance>, D::Error> {
    crate::protocol::Bounded::<_, MAX_INSTANCES>::deserialize(d).map(|v| v.0)
}
#[cfg(test)]
mod tests;
