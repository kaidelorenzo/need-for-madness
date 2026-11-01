//! Optional per-car role preferences, applied before the simulation starts.
use crate::ai::Role;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CarMetadata {
    pub ai: CarAi,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CarAi {
    pub role_weights: RoleWeights,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoleWeights {
    pub racer: u16,
    pub focused_racer: u16,
    pub aggressive: u16,
    pub hunter: u16,
    pub ambusher: u16,
}
impl Default for RoleWeights {
    fn default() -> Self {
        Self {
            racer: 1,
            focused_racer: 1,
            aggressive: 1,
            hunter: 1,
            ambusher: 1,
        }
    }
}
impl RoleWeights {
    #[must_use]
    pub fn weight(self, role: Role) -> u16 {
        match role {
            Role::Racer => self.racer,
            Role::FocusedRacer => self.focused_racer,
            Role::Aggressive => self.aggressive,
            Role::Hunter => self.hunter,
            Role::Ambusher => self.ambusher,
        }
    }
}
impl CarMetadata {
    /// # Errors
    /// Rejects unknown fields, oversized metadata and cars with no allowed roles.
    pub fn parse(source: &str) -> Result<Self, String> {
        if source.len() > 16 * 1024 {
            return Err("car metadata exceeds 16 KiB".into());
        }
        let metadata: Self = toml::from_str(source).map_err(|e| e.to_string())?;
        if Role::ALL
            .iter()
            .all(|&r| metadata.ai.role_weights.weight(r) == 0)
        {
            return Err("car must allow at least one automatic AI role".into());
        }
        Ok(metadata)
    }
}
/// Missing sidecars use neutral weights. Read limits match the parser limit.
/// # Errors
/// Reports malformed or unreadable sidecars.
pub fn read(path: &std::path::Path) -> Result<Option<String>, std::io::Error> {
    use std::io::Read;
    match std::fs::File::open(path) {
        Ok(file) => {
            let mut text = String::new();
            file.take(16 * 1024 + 1).read_to_string(&mut text)?;
            CarMetadata::parse(&text).map_err(std::io::Error::other)?;
            Ok(Some(text))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_preferences_and_optional_custom_sidecars_share_one_schema() {
        let catalog = crate::Catalog::embedded();
        for name in nfm_sim::catalog::CAR_NAMES {
            assert!(catalog.car_metadata(name).is_ok(), "{name}");
        }
        for name in ["formula7", "lescrab"] {
            let weights = catalog.car_metadata(name).unwrap().ai.role_weights;
            assert_eq!(weights.hunter, 0);
            assert_eq!(weights.ambusher, 0);
        }
        let root = tempfile::tempdir().unwrap();
        let catalog = crate::Catalog::directory(root.path());
        assert_eq!(
            catalog
                .car_metadata("mine.rad")
                .unwrap()
                .ai
                .role_weights
                .racer,
            1
        );
        std::fs::write(
            root.path().join("mine.toml"),
            "[ai.role_weights]\nracer=20\nhunter=0",
        )
        .unwrap();
        assert_eq!(
            catalog
                .car_metadata("mine.rad")
                .unwrap()
                .ai
                .role_weights
                .racer,
            20
        );
        std::fs::write(root.path().join("mine.toml"), "[ai]\nunknown=4").unwrap();
        assert!(catalog.car_metadata("mine.rad").is_err());
    }
    #[test]
    fn malformed_weights_do_not_silently_use_defaults() {
        for source in [
            "[ai.role_weights]\nracer=-1",
            "[ai.role_weights]\nracer=1.5",
            "[ai.role_weights]\nracer=0\nfocused_racer=0\naggressive=0\nhunter=0\nambusher=0",
        ] {
            assert!(CarMetadata::parse(source).is_err());
        }
    }
}
