use clap::Parser;
#[derive(Parser)]
#[command(version, about = "Run a Need for Madness race from TOML configuration")]
pub(super) struct Arguments {
    /// Configuration file; content paths are relative to this file.
    #[arg(default_value = "race.toml", value_name = "CONFIG")]
    pub(super) config: std::path::PathBuf,
}
