use nfm_net::{
    config::{MatchConfig, Routing},
    server::{SERVER_POLL_INTERVAL, Server},
};
use nfm_sim::roster::PlayerCount;
use std::{
    error::Error,
    net::SocketAddr,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
fn main() -> Result<(), Box<dyn Error>> {
    let mut address = "127.0.0.1:3456".parse::<SocketAddr>()?;
    let mut players = PlayerCount::default();
    let mut routing = Routing::Relay;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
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
    let seed = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
    let mut server = Server::with_config(address, seed, MatchConfig { players, routing })?;
    println!(
        "Input server listening on {}; waiting for {} players ({routing:?})",
        server.local_addr()?,
        players.get()
    );
    loop {
        server.poll(Instant::now())?;
        std::thread::sleep(SERVER_POLL_INTERVAL);
    }
}
