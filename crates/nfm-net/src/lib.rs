//! Cooperative input exchange over UDP. Physics state never travels over the wire.
pub mod client;
pub mod config;
pub mod protocol;
pub mod server;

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
    #[error("server changed match identity, roster, or routing; reconnect")]
    MatchChanged,
    #[error(
        "race content mismatch: use identical track, car roster, seed, tick rate, rules, and build"
    )]
    ContentMismatch,
    #[error("peer slot exceeds protocol capacity")]
    InvalidPeerSlot,
    #[error("GGRS message exceeds the transport budget")]
    MessageTooLarge,
    #[error("peer {0} disconnected; restart the race")]
    Disconnected(u8),
    #[error("simulation desync at frame {0}")]
    Desync(i32),
}
