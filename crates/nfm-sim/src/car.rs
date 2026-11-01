//! Immutable, validated car content. File I/O belongs to the application.
pub use crate::car_stats::BUILTIN_SPECS;
use crate::{
    legacy_physics::{CarSpec, Geometry, TORNADO},
    model::{Model, ModelError},
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct CarDefinition {
    spec: CarSpec,
    model: Model,
}
impl CarDefinition {
    /// Decode model content and validate the separately supplied handling stats.
    /// Built-in handling comes from `CarDefine.java`, not the RAD model.
    /// # Errors
    /// Returns a line-numbered model error or invalid handling definition.
    pub fn from_rad(source: &str, spec: CarSpec) -> Result<Self, ModelError> {
        Self::validated(Model::parse_car(source)?, spec)
    }
    /// Decode a custom RAD with original `stat()/physics()` handling conversion.
    /// # Errors
    /// Rejects invalid geometry or absent/malformed custom handling.
    pub fn custom(source: &str) -> Result<Self, ModelError> {
        let geometry = source
            .lines()
            .filter(|line| {
                !["stat(", "physics(", "handling(", "carmaker(", "publish("]
                    .iter()
                    .any(|prefix| line.trim().starts_with(prefix))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let model = Model::parse_car(&geometry)?;
        let spec = crate::custom_car::decode(source, &model)?;
        Self::validated(model, spec)
    }
    fn validated(model: Model, spec: CarSpec) -> Result<Self, ModelError> {
        let floats = spec.acelf.into_iter().chain([
            spec.airs,
            spec.grip,
            spec.minimum_grip,
            spec.bounce,
            spec.dammult,
            spec.moment,
            spec.comprad,
        ]);
        if floats.clone().any(|n| !n.is_finite())
            || floats.into_iter().any(|n| n < 0.0)
            || spec.powerloss <= 0
            || spec.maxmag <= 0
            || spec.clrad <= 0
            || spec.moment <= 0.0
            || spec.comprad <= 0.0
            || spec.minimum_grip < 1.0
            || spec.swits.iter().any(|&n| n <= 0)
            || !spec.swits.windows(2).all(|pair| pair[0] < pair[1])
        {
            return Err(ModelError::new(0, "invalid car handling stats"));
        }
        Ok(Self { spec, model })
    }
    /// # Panics
    /// Panics if the checked-in original model is malformed.
    #[must_use]
    pub fn tornado() -> Arc<Self> {
        Arc::new(
            Self::from_rad(
                include_str!("../../../assets/models/2000tornados.rad"),
                TORNADO,
            )
            .expect("checked-in Tornado model"),
        )
    }
    #[must_use]
    pub fn spec(&self) -> CarSpec {
        self.spec
    }
    /// Nominal level-ground driving limit at Java's full power (98).
    /// Source integer division matters for odd gear limits. Stunts and slopes
    /// can carry the car faster than this reference.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // Validated driving parameters, matching source arithmetic.
    pub fn full_power_speed(&self) -> f32 {
        (self.spec.swits[2] / 2) as f32 + self.spec.swits[2] as f32 / 2.0
    }
    #[must_use]
    pub fn maximum_damage(&self) -> i32 {
        self.spec.maxmag
    }
    #[must_use]
    pub fn model(&self) -> &Model {
        &self.model
    }
    #[must_use]
    pub fn geometry(&self) -> Geometry {
        self.model.geometry()
    }
}
