use clap::Parser;
#[derive(Parser)]
#[command(
    version,
    about = "Play Need for Madness; optionally launch a configured race"
)]
pub(super) struct Arguments {
    /// Optional race configuration file; omit for the menu. Content paths are relative to it.
    #[arg(value_name = "CONFIG")]
    pub(super) config: Option<std::path::PathBuf>,
    /// Run the standalone offline performance replay for a built-in stage.
    #[cfg(feature = "performance-replay")]
    #[arg(long, value_name = "STAGE", conflicts_with = "config", value_parser = clap::value_parser!(u8).range(1..=27))]
    pub(super) performance_replay: Option<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configuration_path_is_explicit_and_optional() {
        assert!(
            Arguments::try_parse_from(["nfm-game"])
                .unwrap()
                .config
                .is_none()
        );
        assert_eq!(
            Arguments::try_parse_from(["nfm-game", "my race.toml"])
                .unwrap()
                .config,
            Some(std::path::PathBuf::from("my race.toml"))
        );
    }
}
