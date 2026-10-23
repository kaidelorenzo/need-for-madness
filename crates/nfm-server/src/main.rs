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
    let shutdown = nfm_runtime::shutdown()?;
    let http = server.http_bind;
    let service = nfm_server::Service::bind(server, options)?;
    tracing::info!(address = %service.local_addr()?, "server accepting room browsers");
    nfm_runtime::block_on(nfm_server::application::run(service, http, shutdown))?
}
