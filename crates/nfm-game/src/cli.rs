use clap::Parser;
use std::net::SocketAddr;
#[derive(Parser)]
#[command(version, about = "Run a Need for Madness race")]
pub(super) struct Arguments {
    #[command(flatten)]
    pub(super) race: nfm_content::RaceOptions,
    /// Join a coordinator; the roster is negotiated online.
    #[arg(long = "connect", value_name = "IP:PORT", conflicts_with = "players")]
    pub(super) server: Option<SocketAddr>,
    /// Offline roster size (defaults to at least two).
    #[arg(long)]
    pub(super) players: Option<nfm_sim::roster::PlayerCount>,
    /// Capture a screenshot and exit after a short race.
    #[arg(long)]
    pub(super) smoke: bool,
}

#[cfg(test)]
mod cli_tests {
    use super::Arguments;
    use clap::{Parser, error::ErrorKind};
    #[test]
    fn online_roster_is_negotiated() {
        let error =
            Arguments::try_parse_from(["game", "--connect", "127.0.0.1:3456", "--players", "2"])
                .err()
                .unwrap();
        assert_eq!(error.kind(), ErrorKind::ArgumentConflict);
    }
    #[test]
    fn roster_uses_protocol_bounds() {
        for count in ["0", "257", "abc"] {
            assert!(Arguments::try_parse_from(["game", "--players", count]).is_err());
        }
        assert_eq!(
            Arguments::parse_from(["game", "--players", "256"])
                .players
                .unwrap()
                .get(),
            256
        );
    }
}
