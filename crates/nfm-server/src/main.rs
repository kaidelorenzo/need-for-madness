use nfm_net::server::SERVER_POLL_INTERVAL;
use std::error::Error;
#[derive(clap::Parser)]
#[command(
    version,
    about = "Run a Need for Madness server with multiple race rooms"
)]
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
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let regional = server.region.is_some();
    let mut service = nfm_server::Service::bind(server, options)?;
    tracing::info!(address = %service.local_addr()?, "server accepting room browsers");
    let stopping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let signal = stopping.clone();
    ctrlc::set_handler(move || signal.store(true, std::sync::atomic::Ordering::Relaxed))?;
    let mut next_drain = std::time::Instant::now();
    loop {
        service.poll()?;
        if stopping.load(std::sync::atomic::Ordering::Relaxed) {
            if !regional {
                break;
            }
            if std::time::Instant::now() >= next_drain {
                if let Err(error) = service.drain() {
                    tracing::warn!(%error,"waiting for a maintenance destination");
                }
                next_drain = std::time::Instant::now() + std::time::Duration::from_secs(5);
            }
            if service.is_drained() {
                tracing::info!("server drained; shutting down");
                break;
            }
        }
        std::thread::sleep(SERVER_POLL_INTERVAL);
    }
    Ok(())
}
