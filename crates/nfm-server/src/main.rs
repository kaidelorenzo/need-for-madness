use nfm_net::server::{SERVER_POLL_INTERVAL, Server};
use std::{error::Error, fmt::Write as _, time::Instant};
#[derive(clap::Parser)]
#[command(version, about = "Host an authoritative Need for Madness race")]
struct Arguments {
    /// Optional configuration file; omit for built-in defaults. Content paths are relative to it.
    #[arg(value_name = "CONFIG")]
    config: Option<std::path::PathBuf>,
}
fn main() -> Result<(), Box<dyn Error>> {
    use clap::Parser;
    let args = Arguments::parse();
    let nfm_config::Config {
        race: options,
        server,
        ..
    } = args
        .config
        .as_deref()
        .map(|path| {
            nfm_config::Config::load(path).map_err(|error| format!("{}: {error}", path.display()))
        })
        .transpose()?
        .unwrap_or_default();
    let nfm_config::Server {
        bind: address,
        players,
        route: routing,
        input_window_ms: input_window,
    } = server;
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let definition = options.load(players)?;
    let session_id = nfm_net::identity::new_nonce()?;
    let manifest = nfm_content::manifest::Manifest::from_options(&options, players)?.encode()?;
    let mut server = Server::with_manifest(
        address,
        session_id,
        nfm_net::config::MatchConfig {
            players,
            routing,
            input_window,
        },
        &definition,
        manifest,
    )?;
    server.collect_selections();
    tracing::info!(address = %server.local_addr()?, players = players.get(), bots = definition.bot_count(), ?routing, "race authority listening");

    loop {
        server.poll(Instant::now())?;
        if let Some(selections) = server.selections() {
            let selected = options.with_players(&selections)?;
            let definition = selected.load(players)?;
            let manifest =
                nfm_content::manifest::Manifest::from_options(&selected, players)?.encode()?;
            let mut fingerprint = String::with_capacity(64);
            for byte in definition.fingerprint() {
                write!(&mut fingerprint, "{byte:02x}")?;
            }
            tracing::info!(stage = %definition.track().name, laps = definition.track().laps, tick_hz = definition.tick_hz(), content = %fingerprint, "race configured");
            server.publish_content((*definition).clone(), manifest)?;
        }
        std::thread::sleep(SERVER_POLL_INTERVAL);
    }
}
