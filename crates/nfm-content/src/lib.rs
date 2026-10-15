//! Application-side content I/O. Simulations only receive validated immutable definitions.
use nfm_sim::{
    car::{BUILTIN_SPECS, CarDefinition},
    catalog::{CAR_NAMES, OBJECT_NAMES},
    definition::RaceDefinition,
    model::{Model, ModelError},
    race::Track,
    roster::PlayerCount,
};
use std::{collections::BTreeMap, error::Error, path::PathBuf, sync::Arc};
pub const SELECTION_HELP: &str = "--stage NUMBER|PATH  --cars NAME[,NAME...]  --seed U64  --tick-hz 1..240 (pacing only; default 30)  --laps 1..15  --repairs COUNT|unlimited  --assets DIRECTORY";
type Result<T> = std::result::Result<T, Box<dyn Error>>;
mod embedded;
pub struct Catalog {
    directory: Option<PathBuf>,
    models: BTreeMap<String, Arc<Model>>,
}
impl Catalog {
    #[must_use]
    pub fn embedded() -> Self {
        Self {
            directory: None,
            models: BTreeMap::new(),
        }
    }
    #[must_use]
    pub fn directory(path: impl Into<PathBuf>) -> Self {
        Self {
            directory: Some(path.into()),
            models: BTreeMap::new(),
        }
    }
    fn source(&self, path: &str) -> Result<String> {
        if let Some(directory) = &self.directory {
            Ok(std::fs::read_to_string(directory.join(path))?)
        } else {
            embedded::source(path)
                .map(str::to_owned)
                .ok_or_else(|| format!("unknown built-in content {path}").into())
        }
    }
    /// Load a built-in car name, or a custom RAD path.
    /// # Errors
    /// Reports missing files and invalid model/handling data.
    pub fn car(&self, name: &str) -> Result<Arc<CarDefinition>> {
        if let Some(index) = CAR_NAMES.iter().position(|&value| value == name) {
            let source = self.source(&format!("models/{name}.rad"))?;
            Ok(Arc::new(CarDefinition::from_rad(
                &source,
                BUILTIN_SPECS[index],
            )?))
        } else {
            Ok(Arc::new(CarDefinition::custom(&std::fs::read_to_string(
                name,
            )?)?))
        }
    }
    /// Load an original stage number or a stage text path.
    /// # Errors
    /// Reports invalid stage commands and referenced object models.
    pub fn stage(&mut self, name: &str) -> Result<Track> {
        if name == "practice" {
            return Ok(Track::default());
        }
        let source = if name.parse::<u8>().is_ok() {
            self.source(&format!("stages/{name}.txt"))?
        } else {
            std::fs::read_to_string(name)?
        };
        Track::parse_stage(&source, |id| self.object(id)).map_err(Into::into)
    }
    fn object(&mut self, id: usize) -> std::result::Result<Arc<Model>, ModelError> {
        let name = *id
            .checked_sub(10)
            .and_then(|id| OBJECT_NAMES.get(id))
            .ok_or(ModelError {
                line: 0,
                message: "stage object ID outside 10..77",
            })?;
        if let Some(model) = self.models.get(name) {
            return Ok(model.clone());
        }
        let source = self
            .source(&format!("models/{name}.rad"))
            .map_err(|_| ModelError {
                line: 0,
                message: "stage object source unavailable",
            })?;
        let model = Arc::new(Model::parse_object(&source)?);
        self.models.insert(name.into(), model.clone());
        Ok(model)
    }
}
/// Selection before joining. One car name repeats across the roster; a list specifies every slot.
#[derive(Clone, Debug)]
pub struct RaceOptions {
    pub stage: String,
    pub cars: Vec<String>,
    pub seed: u64,
    pub tick_hz: u32,
    pub laps: Option<u8>,
    pub repair_limit: Option<u8>,
    pub directory: Option<PathBuf>,
}
impl Default for RaceOptions {
    fn default() -> Self {
        Self {
            stage: "1".into(),
            cars: vec!["2000tornados".into()],
            seed: 0,
            tick_hz: nfm_sim::race::TICK_HZ,
            laps: None,
            repair_limit: None,
            directory: None,
        }
    }
}
impl RaceOptions {
    /// Consume a shared content selection flag from an application argument iterator.
    /// # Errors
    /// Reports absent values and malformed typed options.
    pub fn argument(
        &mut self,
        flag: &str,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<bool> {
        if ![
            "--stage",
            "--cars",
            "--seed",
            "--tick-hz",
            "--laps",
            "--repairs",
            "--assets",
        ]
        .contains(&flag)
        {
            return Ok(false);
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--stage" => self.stage = value,
            "--cars" => {
                self.cars = value.split(',').map(|s| s.trim().to_owned()).collect();
                if self.cars.iter().any(String::is_empty) {
                    return Err("car names must not be empty".into());
                }
            }
            "--seed" => self.seed = value.parse()?,
            "--tick-hz" => self.tick_hz = value.parse()?,
            "--laps" => self.laps = Some(value.parse()?),
            "--repairs" => {
                self.repair_limit = if value == "unlimited" {
                    None
                } else {
                    Some(value.parse()?)
                }
            }
            _ => self.directory = Some(value.into()),
        }
        Ok(true)
    }
    /// Load once before joining; a single selected car expands to the negotiated roster.
    /// # Errors
    /// Reports invalid content, car selections, and race settings.
    pub fn selection(&self) -> Result<Arc<RaceDefinition>> {
        self.load(PlayerCount::new(self.cars.len())?)
    }
    /// Load and validate a full match, before clients begin ticking.
    /// # Errors
    /// Reports file/format errors, car count mismatches, and invalid race settings.
    pub fn load(&self, players: PlayerCount) -> Result<Arc<RaceDefinition>> {
        let mut catalog = self
            .directory
            .as_ref()
            .map_or_else(Catalog::embedded, Catalog::directory);
        let mut track = catalog.stage(&self.stage)?;
        if let Some(laps) = self.laps {
            if !(1..=15).contains(&laps) {
                return Err("laps must be 1..15".into());
            }
            track.laps = laps;
        }
        track.repair_limit = self.repair_limit;
        if self.cars.len() != 1 && self.cars.len() != players.get() {
            return Err("supply one car or one car per player".into());
        }
        let cars = self
            .cars
            .iter()
            .map(|name| catalog.car(name))
            .collect::<Result<Vec<_>>>()?;
        let cars = if cars.len() == 1 {
            vec![cars[0].clone(); players.get()]
        } else {
            cars
        };
        Ok(Arc::new(
            RaceDefinition::new(track, cars, self.seed)?.with_tick_hz(self.tick_hz)?,
        ))
    }
}
