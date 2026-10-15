//! Validated immutable race content and its canonical pre-race agreement hash.
use crate::{
    car::CarDefinition,
    model::{Model, ModelError},
    race::{Axis, Track},
    roster::PlayerCount,
};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct RaceDefinition {
    track: Track,
    cars: Vec<Arc<CarDefinition>>,
    seed: u64,
    tick_hz: u32,
    fingerprint: [u8; 32],
}
impl RaceDefinition {
    /// # Errors
    /// Rejects empty/oversized rosters and incomplete tracks.
    pub fn new(track: Track, cars: Vec<Arc<CarDefinition>>, seed: u64) -> Result<Self, ModelError> {
        PlayerCount::new(cars.len()).map_err(|_| ModelError::new(0, "invalid race roster"))?;
        if track.laps == 0 || track.checkpoints.is_empty() {
            return Err(ModelError::new(0, "race needs laps and checkpoints"));
        }
        let mut definition = Self {
            track,
            cars,
            seed,
            tick_hz: crate::race::TICK_HZ,
            fingerprint: [0; 32],
        };
        definition.fingerprint = definition.hash();
        Ok(definition)
    }
    /// # Panics
    /// Panics if the bundled practice content is invalid.
    #[must_use]
    pub fn practice(players: PlayerCount) -> Self {
        Self::new(
            Track::default(),
            vec![CarDefinition::tornado(); players.get()],
            0,
        )
        .expect("built-in practice race")
    }
    /// Expand a shared car selection to the negotiated roster, or verify a full roster.
    /// # Errors
    /// Rejects a multi-car selection whose length differs from the match.
    pub fn for_players(&self, players: PlayerCount) -> Result<Self, ModelError> {
        if self.cars.len() == players.get() {
            return Ok(self.clone());
        }
        if self.cars.len() != 1 {
            return Err(ModelError::new(
                0,
                "car roster differs from negotiated player count",
            ));
        }
        Self::new(
            self.track.clone(),
            vec![self.cars[0].clone(); players.get()],
            self.seed,
        )?
        .with_tick_hz(self.tick_hz)
    }
    /// Set wall-clock pacing without changing legacy per-tick physics arithmetic.
    /// # Errors
    /// Rejects rates outside 30..=240 Hz.
    pub fn with_tick_hz(mut self, tick_hz: u32) -> Result<Self, ModelError> {
        if !(30..=240).contains(&tick_hz) {
            return Err(ModelError::new(0, "tick rate must be 30..240 Hz"));
        }
        self.tick_hz = tick_hz;
        self.fingerprint = self.hash();
        Ok(self)
    }
    #[must_use]
    pub fn tick_hz(&self) -> u32 {
        self.tick_hz
    }
    #[must_use]
    pub fn track(&self) -> &Track {
        &self.track
    }
    #[must_use]
    pub fn cars(&self) -> &[Arc<CarDefinition>] {
        &self.cars
    }
    #[must_use]
    pub fn seed(&self) -> u64 {
        self.seed
    }
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }
    /// # Panics
    /// Panics only if the private validated-roster invariant is violated.
    #[must_use]
    pub fn players(&self) -> PlayerCount {
        PlayerCount::new(self.cars.len()).expect("validated race")
    }
    fn hash(&self) -> [u8; 32] {
        let mut hash = ContentHash(blake3::Hasher::new());
        hash.bytes(b"NFM race content v3");
        hash.bytes(&self.seed.to_le_bytes());
        hash.bytes(&self.tick_hz.to_le_bytes());
        let track = &self.track;
        hash.bytes(track.name.as_bytes());
        hash.int(i64::from(track.laps));
        hash.int(track.repair_limit.map_or(-1, i64::from));
        hash.bytes(&track.sky);
        hash.bytes(&track.ground);
        hash.count(track.trackers.len());
        for tracker in &track.trackers {
            hash.tracker(tracker);
        }
        hash.count(track.checkpoints.len());
        for checkpoint in &track.checkpoints {
            hash.ints([checkpoint.x, checkpoint.y, checkpoint.z]);
            hash.int(match checkpoint.axis {
                Axis::X => 0,
                Axis::Z => 1,
            });
        }
        hash.count(track.route.len());
        for point in &track.route {
            hash.ints(point.position);
            hash.int(i64::from(point.kind));
        }
        hash.count(track.repairs.len());
        for repair in &track.repairs {
            hash.ints(repair.position);
            hash.int(i64::from(repair.rotated));
            hash.int(i64::from(repair.special));
        }
        hash.count(track.grid.len());
        for position in &track.grid {
            hash.ints([position.x, position.z, position.yaw]);
        }
        hash.count(track.objects.len());
        for object in &track.objects {
            hash.ints(object.position);
            hash.int(i64::from(object.yaw));
            hash.model(&object.model);
        }
        hash.count(self.cars.len());
        for car in &self.cars {
            let spec = car.spec();
            hash.ints(spec.swits);
            for value in spec.acelf.into_iter().chain([
                spec.airs,
                spec.grip,
                spec.bounce,
                spec.dammult,
                spec.moment,
                spec.comprad,
            ]) {
                hash.bytes(&value.to_bits().to_le_bytes());
            }
            hash.ints([
                spec.handb,
                spec.airc,
                spec.turn,
                spec.flipy,
                spec.powerloss,
                spec.clrad,
                spec.msquash,
                spec.maxmag,
                spec.push,
                spec.revpush,
                spec.lift,
                spec.revlift,
            ]);
            hash.model(car.model());
        }
        *hash.0.finalize().as_bytes()
    }
}
struct ContentHash(blake3::Hasher);
impl ContentHash {
    fn bytes(&mut self, bytes: &[u8]) {
        self.0.update(&(bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }
    fn count(&mut self, value: usize) {
        self.0
            .update(&u64::try_from(value).unwrap_or(u64::MAX).to_le_bytes());
    }
    fn int(&mut self, value: i64) {
        self.0.update(&value.to_le_bytes());
    }
    fn ints(&mut self, values: impl IntoIterator<Item = i32>) {
        for value in values {
            self.int(i64::from(value));
        }
    }
    fn tracker(&mut self, tracker: &crate::legacy_physics::Tracker) {
        self.ints([
            tracker.x,
            tracker.y,
            tracker.z,
            tracker.radx,
            tracker.rady,
            tracker.radz,
            tracker.xy,
            tracker.zy,
            i32::from(tracker.skid),
            tracker.damage,
            i32::from(tracker.notwall),
        ]);
    }
    fn model(&mut self, model: &Model) {
        self.ints(model.geometry().keyx);
        self.ints(model.geometry().keyz);
        self.ints([model.geometry().grat, model.max_radius()]);
        self.count(model.polygons().len());
        for polygon in model.polygons().iter() {
            self.bytes(&polygon.color);
            self.int(i64::from(polygon.glass));
            self.count(polygon.vertices.len());
            for vertex in &polygon.vertices {
                self.ints(*vertex);
            }
        }
        self.count(model.wheels().len());
        for wheel in model.wheels().iter() {
            self.ints(wheel.center);
            self.ints([wheel.width, wheel.height, i32::from(wheel.steering)]);
        }
        self.count(model.trackers().len());
        for tracker in model.trackers() {
            self.tracker(tracker);
        }
    }
}
