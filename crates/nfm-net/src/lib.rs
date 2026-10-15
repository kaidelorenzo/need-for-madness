//! Cooperative input exchange over UDP. Physics state never travels over the wire.
pub mod client;
pub mod config;
pub mod protocol;
pub mod server;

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
    #[error("server changed match identity, roster, or routing; reconnect")]
    MatchChanged,
    #[error(
        "race content mismatch: use identical track, car roster, seed, tick rate, rules, and build"
    )]
    ContentMismatch,
    #[error("client exceeded rollback history; restart match")]
    HistoryExpired,
    #[error("incomplete input frame")]
    IncompleteFrame,
    #[error("peer slot exceeds protocol capacity")]
    InvalidPeerSlot,
}
