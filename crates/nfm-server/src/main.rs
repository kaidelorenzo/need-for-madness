use nfm_net::{
    config::Routing,
    server::{SERVER_POLL_INTERVAL, Server},
};
use nfm_sim::roster::PlayerCount;
use std::{
    error::Error,
    fmt::Write as _,
    net::SocketAddr,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
#[derive(clap::Parser)]
#[command(version, about = "Coordinate a cooperative Need for Madness race")]
struct Arguments {
    #[arg(default_value = "127.0.0.1:3456", value_name = "IP:PORT")]
    address: SocketAddr,
    #[arg(long, default_value_t = PlayerCount::default())]
    players: PlayerCount,
    /// Input routing: direct or relay.
    #[arg(long = "route", default_value = "relay")]
    routing: Routing,
    #[command(flatten)]
    race: nfm_content::RaceOptions,
}
fn main() -> Result<(), Box<dyn Error>> {
    use clap::Parser;
    let Arguments {
        address,
        players,
        routing,
        race: options,
    } = Arguments::parse();
    let definition = options.load(players)?;
    let session_id = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
    let mut server = Server::with_definition(address, session_id, routing, &definition)?;
    println!(
        "Input server listening on {}; waiting for {} players ({routing:?})",
        server.local_addr()?,
        players.get()
    );
    let mut fingerprint = String::with_capacity(64);
    for byte in definition.fingerprint() {
        write!(&mut fingerprint, "{byte:02x}")?;
    }
    println!(
        "Race: {} | {} laps | {} Hz | content {fingerprint}",
        definition.track().name,
        definition.track().laps,
        definition.tick_hz()
    );

    loop {
        server.poll(Instant::now())?;
        std::thread::sleep(SERVER_POLL_INTERVAL);
    }
}

#[cfg(test)]
mod cli_tests {
    use super::Arguments;
    use clap::Parser;
    use nfm_net::config::Routing;
    #[test]
    fn parses_routing_and_bind_address() {
        let args = Arguments::parse_from([
            "server",
            "0.0.0.0:1234",
            "--route",
            "direct",
            "--players",
            "3",
        ]);
        assert_eq!(args.address, "0.0.0.0:1234".parse().unwrap());
        assert_eq!(args.routing, Routing::Direct);
        assert_eq!(args.players.get(), 3);
        assert!(Arguments::try_parse_from(["server", "--route", "unknown"]).is_err());
        assert!(Arguments::try_parse_from(["server", "127.0.0.1:1", "127.0.0.1:2"]).is_err());
    }
}
