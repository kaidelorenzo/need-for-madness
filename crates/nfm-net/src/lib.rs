//! Authoritative input publication and cooperative prediction over UDP.
//! Complete physics snapshots stay local.
pub mod address;
pub mod casual;
pub mod client;
pub mod config;
pub mod connection;
pub mod diagnostics;
pub mod identity;
pub mod link;
pub mod lobby;
mod peer;
pub mod protocol;
pub mod rooms;
pub mod server;
pub mod spectator;

mod authority;
mod clock;
mod control;
mod inputs;
mod manifest;
mod shared_content;
pub use shared_content::SharedContent;
pub mod session;
mod transport;
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Protocol(#[from] protocol::ProtocolError),
    #[error(transparent)]
    Rollback(#[from] nfm_sim::rollback::RollbackError),
    #[error(transparent)]
    Content(#[from] nfm_sim::model::ModelError),
    #[error(transparent)]
    Ggrs(#[from] ggrs::GgrsError),
    #[error("match identity, roster, or routing changed; reconnect")]
    MatchChanged,
    #[error("host race settings are unavailable or invalid")]
    InvalidManifest,
    #[error(
        "race content mismatch: use identical track, car roster, seed, tick rate, rules, and build"
    )]
    ContentMismatch,
    #[error("peer slot exceeds protocol capacity")]
    InvalidPeerSlot,
    #[error("invalid casual match configuration: {0}")]
    InvalidCasual(&'static str),
    #[error(
        "no response from server {0} for 15 seconds; check that nfm-server is running and its UDP port is reachable"
    )]
    ServerTimeout(std::net::SocketAddr),
    #[error("session setup failed: {0}")]
    Setup(&'static str),
    #[error("lobby rejected connection: {0}")]
    LobbyRejected(String),
    #[error("GGRS message exceeds the transport budget")]
    MessageTooLarge,
    #[error("authority endpoint {0} disconnected; restart the race")]
    Disconnected(u8),
    #[error("simulation desync at frame {0}")]
    Desync(i32),
}

pub mod region;

pub use peer::NativeAddress;
#[cfg(feature = "nearby")]
pub mod nearby;
