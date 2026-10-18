//! Authoritative input publication and cooperative prediction over UDP.
//! Complete physics snapshots stay local.
pub mod casual;
pub mod client;
pub mod config;
pub mod connection;
pub mod diagnostics;
pub mod identity;
mod peer;
pub mod protocol;
pub mod server;

mod authority;
mod clock;
mod inputs;
mod manifest;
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
    #[error("casual session setup failed: {0}")]
    Setup(&'static str),
    #[error("GGRS message exceeds the transport budget")]
    MessageTooLarge,
    #[error("authority endpoint {0} disconnected; restart the race")]
    Disconnected(u8),
    #[error("simulation desync at frame {0}")]
    Desync(i32),
}
