//! Immutable, validated car content. File I/O belongs to the application.
pub use crate::car_stats::BUILTIN_SPECS;
use crate::{
    model::{CarModel, ModelError},
    physics::{CarSpec, Geometry, TORNADO},
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct CarDefinition {
    spec: CarSpec,
    model: CarModel,
}
impl CarDefinition {
    /// Decode model content and validate the separately supplied handling stats.
    /// Built-in handling comes from CarDefine.java, not the RAD model.
    /// # Errors
    /// Returns a line-numbered model error or invalid handling definition.
    pub fn from_rad(source: &str, spec: CarSpec) -> Result<Self, ModelError> {
        let floats = spec.acelf.into_iter().chain([
            spec.airs,
            spec.grip,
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
            || spec.swits.iter().any(|&n| n <= 0)
            || !spec.swits.windows(2).all(|pair| pair[0] < pair[1])
        {
            return Err(ModelError::new(0, "invalid car handling stats"));
        }
        Ok(Self {
            spec,
            model: CarModel::parse(source)?,
        })
    }
    /// # Panics
    /// Panics if the checked-in original model is malformed.
    #[must_use]
    pub fn tornado() -> Arc<Self> {
        Arc::new(
            Self::from_rad(
                include_str!("../../../assets/cars/2000tornados.rad"),
                TORNADO,
            )
            .expect("checked-in Tornado model"),
        )
    }
    #[must_use]
    pub fn spec(&self) -> CarSpec {
        self.spec
    }
    #[must_use]
    pub fn model(&self) -> &CarModel {
        &self.model
    }
    #[must_use]
    pub fn geometry(&self) -> Geometry {
        self.model.geometry()
    }
}
