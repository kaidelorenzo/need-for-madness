use clap::Parser;
#[derive(Parser)]
#[command(version, about = "Run a Need for Madness race from TOML configuration")]
pub(super) struct Arguments {
    /// Optional configuration file; omit for built-in defaults. Content paths are relative to it.
    #[arg(value_name = "CONFIG")]
    pub(super) config: Option<std::path::PathBuf>,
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
