//! Pre-race player choices. Stable roster slots remain the gameplay identity.
use crate::{definition::CarPaint, model::ModelError};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerSelection {
    pub nickname: Option<String>,
    /// Built-in car name or a portable asset key relative to each machine's asset root.
    pub car: Option<String>,
    pub paint: Option<CarPaint>,
}
impl PlayerSelection {
    /// # Errors
    /// Rejects unbounded names, control characters and nonportable car keys.
    pub fn validate(&self) -> Result<(), ModelError> {
        if self
            .nickname
            .as_ref()
            .is_some_and(|name| !valid_nickname(name))
        {
            return Err(ModelError::new(
                0,
                "nickname must be 1..24 characters without surrounding whitespace or controls",
            ));
        }
        if self.car.as_ref().is_some_and(|key| {
            key.is_empty()
                || key.len() > 512
                || key.contains(['\\', ':', '\0'])
                || key
                    .split('/')
                    .any(|part| part.is_empty() || part == "." || part == "..")
        }) {
            return Err(ModelError::new(
                0,
                "player car must be a portable asset key",
            ));
        }
        Ok(())
    }
}
/// Whether a nickname fits the shared display-name contract.
#[must_use]
pub fn valid_nickname(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 24
        && name.trim() == name
        && !name.chars().any(char::is_control)
}
