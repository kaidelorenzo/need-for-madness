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
fn main() -> Result<(), Box<dyn Error>> {
    let mut address = "127.0.0.1:3456".parse::<SocketAddr>()?;
    let mut players = PlayerCount::default();
    let mut routing = Routing::Relay;
    let mut options = nfm_content::RaceOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if options.argument(&arg, &mut args)? {
            continue;
        }
        match arg.as_str() {
            "--help" => {
                println!(
                    "Usage: nfm-server [IP:PORT] [--players COUNT] [--route direct|relay]\n{}",
                    nfm_content::SELECTION_HELP
                );
                return Ok(());
            }

            "--players" => {
                players = PlayerCount::new(args.next().ok_or("--players needs a count")?.parse()?)?;
            }
            "--route" => {
                routing = args
                    .next()
                    .ok_or("--route needs direct or relay")?
                    .parse()?;
            }
            value if !value.starts_with('-') => address = value.parse()?,
            _ => {
                return Err(
                    "usage: server [bind-address] [--players COUNT] [--route direct|relay]".into(),
                );
            }
        }
    }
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
