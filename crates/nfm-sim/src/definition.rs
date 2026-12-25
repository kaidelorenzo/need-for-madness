//! Validated immutable race content and its canonical pre-race agreement hash.
use crate::{
    car::CarDefinition,
    model::{Model, ModelError},
    race::{Axis, PlayerId, Track},
    roster::PlayerCount,
};
use std::sync::Arc;
/// Humans occupy the first slots; deterministic bots follow them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    Human,
    Ai,
}
/// Optional sRGB paint overrides. Fixed details, glass and rims retain authored colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CarPaint {
    pub primary: Option<[u8; 3]>,
    pub secondary: Option<[u8; 3]>,
}
#[derive(Clone, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent synchronized physics options, not mutually exclusive states"
)]
pub struct RaceDefinition {
    track: Track,
    cars: Vec<Arc<CarDefinition>>,
    seed: u64,
    tick_hz: u32,
    ai_planning_interval_ticks: Option<u16>,
    experimental_scaling: bool,
    contact_history: bool,
    scheduled_roughness: bool,
    java_bug_fixes: bool,
    fingerprint: [u8; 32],
    drivers: Vec<Driver>,
    ai_profiles: Vec<Arc<crate::ai::config::Profile>>,
    paint: Vec<CarPaint>,
    names: Vec<String>,
    labels: Vec<String>,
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
            paint: Vec::new(),
            labels: Vec::new(),
            names: (1..=cars.len())
                .map(|slot| format!("Player {slot}"))
                .collect(),
            ai_profiles: Vec::new(),
            drivers: vec![Driver::Human; cars.len()],
            track,
            cars,
            seed,
            tick_hz: crate::race::TICK_HZ,
            ai_planning_interval_ticks: None,
            experimental_scaling: true,
            contact_history: true,
            scheduled_roughness: true,
            java_bug_fixes: true,
            fingerprint: [0; 32],
        };
        definition.refresh_labels();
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
    /// Mark the final slots as deterministic bots, leaving at least one human slot.
    /// # Errors
    /// Rejects a roster with no human input slots.
    pub fn with_bots(mut self, bots: usize) -> Result<Self, ModelError> {
        if bots >= self.cars.len() {
            return Err(ModelError::new(0, "race needs at least one human slot"));
        }
        self.drivers.fill(Driver::Human);
        let humans = self.cars.len() - bots;
        self.drivers[humans..].fill(Driver::Ai);
        for (bot, name) in self.names[humans..].iter_mut().enumerate() {
            *name = format!("Bot {}", bot + 1);
        }
        let profile = Arc::new(crate::ai::config::Profile::default());
        self.ai_profiles = vec![profile; bots];
        self.refresh_labels();
        self.fingerprint = self.hash();
        Ok(self)
    }
    /// One shared profile or one per AI slot; an empty list keeps default profiles.
    /// # Errors
    /// Rejects invalid profiles or profile counts that differ from the bot roster.
    pub fn with_ai_profiles(
        mut self,
        profiles: &[crate::ai::config::Profile],
    ) -> Result<Self, ModelError> {
        if profiles.is_empty() {
            return Ok(self);
        }
        if self.bot_count() == 0 || (profiles.len() != 1 && profiles.len() != self.bot_count()) {
            return Err(ModelError::new(0, "supply one AI profile or one per bot"));
        }
        for profile in profiles {
            profile.validate()?;
        }
        self.ai_profiles = if profiles.len() == 1 {
            let profile = Arc::new(profiles[0].clone());
            vec![profile; self.bot_count()]
        } else {
            profiles.iter().cloned().map(Arc::new).collect()
        };
        self.fingerprint = self.hash();
        Ok(self)
    }
    #[must_use]
    pub fn ai_profiles(&self) -> &[Arc<crate::ai::config::Profile>] {
        &self.ai_profiles
    }
    /// Omit paint for authored colors, repeat one scheme, or specify every slot.
    /// # Errors
    /// Rejects a paint list that differs from the roster size.
    pub fn with_paint(mut self, paint: &[CarPaint]) -> Result<Self, ModelError> {
        if paint.len() > 1 && paint.len() != self.cars.len() {
            return Err(ModelError::new(0, "supply one paint scheme or one per car"));
        }
        self.paint = paint.to_vec();
        self.fingerprint = self.hash();
        Ok(self)
    }
    /// Resolved overrides for a validated roster slot; absent channels keep authored colors.
    #[must_use]
    pub fn paint(&self, player: PlayerId) -> CarPaint {
        self.paint
            .get(if self.paint.len() == 1 {
                0
            } else {
                usize::from(player.0)
            })
            .copied()
            .unwrap_or_default()
    }
    /// Display names are agreed content, independent of rollback state.
    /// # Errors
    /// Rejects invalid names or a list that does not cover the whole roster.
    pub fn with_names(mut self, names: &[String]) -> Result<Self, ModelError> {
        if !names.is_empty() {
            if names.len() != self.cars.len()
                || names
                    .iter()
                    .any(|name| !crate::player::valid_nickname(name))
            {
                return Err(ModelError::new(
                    0,
                    "supply a valid display name for every driver",
                ));
            }
            self.names = names.to_vec();
            self.refresh_labels();
        }
        self.fingerprint = self.hash();
        Ok(self)
    }
    #[must_use]
    pub fn name(&self, player: PlayerId) -> &str {
        &self.names[usize::from(player.0)]
    }
    /// Duplicate nicknames retain a stable slot suffix in presentation.
    #[must_use]
    pub fn label(&self, player: PlayerId) -> &str {
        &self.labels[usize::from(player.0)]
    }
    fn refresh_labels(&mut self) {
        let mut counts = std::collections::BTreeMap::new();
        for name in &self.names {
            *counts.entry(name.as_str()).or_insert(0_usize) += 1;
        }
        self.labels = self
            .names
            .iter()
            .enumerate()
            .map(|(slot, name)| {
                if counts[name.as_str()] > 1 {
                    format!("{name} (P{})", slot + 1)
                } else {
                    name.clone()
                }
            })
            .collect();
    }
    #[must_use]
    pub fn drivers(&self) -> &[Driver] {
        &self.drivers
    }
    #[must_use]
    pub fn bot_count(&self) -> usize {
        self.drivers
            .iter()
            .filter(|&&driver| driver == Driver::Ai)
            .count()
    }
    /// Number of network peers / externally supplied input slots.
    /// # Panics
    /// Only if the validated roster invariant is violated.
    #[must_use]
    pub fn humans(&self) -> PlayerCount {
        PlayerCount::new(self.cars.len() - self.bot_count()).expect("validated human roster")
    }
    /// Shared planning period in physics ticks; automatic targets approximately 20 Hz.
    /// A period of one plans synchronously; longer periods pipeline concurrent jobs.
    /// # Panics
    /// Only if the validated physics-rate bound is violated.
    #[must_use]
    pub fn ai_planning_interval_ticks(&self) -> u16 {
        self.ai_planning_interval_ticks.unwrap_or_else(|| {
            u16::try_from((self.tick_hz + 10) / 20)
                .expect("bounded simulation rate")
                .max(1)
        })
    }
    /// # Errors
    /// Rejects zero or a period longer than 240 physics ticks.
    pub fn with_ai_planning_interval(mut self, interval: Option<u16>) -> Result<Self, ModelError> {
        if interval.is_some_and(|value| !(1..=240).contains(&value)) {
            return Err(ModelError::new(
                0,
                "AI planning interval must be 1..240 ticks",
            ));
        }
        self.ai_planning_interval_ticks = interval;
        self.fingerprint = self.hash();
        Ok(self)
    }
    /// Select timestep adaptations (enabled by default), independently of Java bug fixes.
    #[must_use]
    pub fn with_experimental_scaling(mut self, experimental_scaling: bool) -> Self {
        self.experimental_scaling = experimental_scaling;
        self.fingerprint = self.hash();
        self
    }
    #[must_use]
    pub fn experimental_scaling(&self) -> bool {
        self.experimental_scaling
    }
    /// Retain collision-probe progress with source-step relaxation; enabled by default.
    #[must_use]
    pub fn with_contact_history(mut self, enabled: bool) -> Self {
        self.contact_history = enabled;
        self.fingerprint = self.hash();
        self
    }
    #[must_use]
    pub fn contact_history(&self) -> bool {
        self.contact_history
    }
    /// Authored-cadence roughness bursts; enabled by default, independent of timestep scaling.
    #[must_use]
    pub fn with_scheduled_roughness(mut self, enabled: bool) -> Self {
        self.scheduled_roughness = enabled;
        self.fingerprint = self.hash();
        self
    }
    #[must_use]
    pub fn scheduled_roughness(&self) -> bool {
        self.scheduled_roughness
    }
    /// Source behavior repairs, including candidates; independent of timestep scaling.
    #[must_use]
    pub fn with_java_bug_fixes(mut self, enabled: bool) -> Self {
        self.java_bug_fixes = enabled;
        self.fingerprint = self.hash();
        self
    }
    #[must_use]
    pub fn java_bug_fixes(&self) -> bool {
        self.java_bug_fixes
    }
    /// Set the fixed simulation frequency.
    /// # Errors
    /// Rejects rates outside 20..=240 Hz.
    pub fn with_tick_hz(mut self, tick_hz: u32) -> Result<Self, ModelError> {
        if !(20..=240).contains(&tick_hz) {
            return Err(ModelError::new(0, "tick rate must be 20..240 Hz"));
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
    fn hash_drivers(&self, hash: &mut ContentHash) {
        if self.bot_count() != 0 {
            hash.bytes(b"AI driver v74");
            hash.count(self.humans().get());
            hash.count(self.bot_count());
            for profile in &self.ai_profiles {
                hash.bytes(&profile.fingerprint());
            }
        }
        for name in &self.names {
            hash.bytes(name.as_bytes());
        }
    }
    fn hash(&self) -> [u8; 32] {
        let mut hash = ContentHash(blake3::Hasher::new());
        hash.bytes(b"NFM race content v115");
        hash.car_impacts();
        hash.bytes(b"collision credit v1");
        hash.bytes(b"physical navigation surfaces v1");
        self.hash_drivers(&mut hash);
        hash.bytes(&self.seed.to_le_bytes());
        hash.bytes(&self.tick_hz.to_le_bytes());
        hash.bytes(&self.ai_planning_interval_ticks().to_le_bytes());
        hash.int(i64::from(self.experimental_scaling));
        hash.int(i64::from(self.contact_history));
        hash.int(i64::from(self.scheduled_roughness));
        hash.int(i64::from(self.java_bug_fixes));
        let track = &self.track;
        hash.bytes(track.name.as_bytes());
        hash.int(i64::from(track.laps));
        hash.int(track.repair_limit.map_or(-1, i64::from));
        hash.environment(track);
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
        hash.count(track.ambush_spots.len());
        for spot in &track.ambush_spots {
            hash.ints(*spot);
        }
        hash.count(track.ambush_traps.len());
        for trap in &track.ambush_traps {
            hash.ints(trap.position);
            hash.ints(trap.launch_near);
            hash.ints([trap.setup_after, trap.launch_after, trap.launch_radius].map(i32::from));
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
        for (slot, car) in self.cars.iter().enumerate() {
            hash.paint(self.paint(PlayerId(u8::try_from(slot).expect("validated roster"))));
            let spec = car.spec();
            hash.ints(spec.swits);
            for value in spec.acelf.into_iter().chain([
                spec.airs,
                spec.grip,
                spec.minimum_grip,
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
    fn car_impacts(&mut self) {
        use crate::legacy_physics::CarImpact;
        match CarImpact::BUILD {
            CarImpact::ImpactWear => {}
            CarImpact::Outward => self.bytes(b"outward car impact v1"),
            CarImpact::Relative => self.bytes(b"relative car impact v1"),
            CarImpact::Single => self.bytes(b"single car impact v1"),
            CarImpact::ApproachGuard => self.bytes(b"wheel approach guard v1"),
            CarImpact::Repeated {
                clear_dominance,
                cap_radius,
                guard_opening,
            } => {
                self.bytes(b"repeated car impact v1");
                self.bytes(&[
                    clear_dominance.into(),
                    cap_radius.into(),
                    guard_opening.into(),
                ]);
            }
            #[cfg(test)]
            CarImpact::Study(_)
            | CarImpact::Fractional(_)
            | CarImpact::Encounter(_)
            | CarImpact::Decay(..)
            | CarImpact::ReadEntry { .. }
            | CarImpact::PairWindow { .. }
            | CarImpact::Progress(_)
            | CarImpact::Ramp { .. }
            | CarImpact::Follow(_)
            | CarImpact::Deform(_)
            | CarImpact::Share(_)
            | CarImpact::Centered(_) => {
                unreachable!("diagnostics never select a build policy")
            }
            CarImpact::Original | CarImpact::Sustained => {}
        }
    }

    fn environment(&mut self, track: &Track) {
        self.bytes(&track.sky);
        self.bytes(&track.ground);
        self.bytes(&track.atmosphere.fog);
        self.bytes(&track.atmosphere.clouds);
        self.int(i64::from(track.atmosphere.cloud_sky_blend));
        self.ints([track.atmosphere.cloud_height, track.atmosphere.fade_from]);
        self.int(i64::from(track.atmosphere.density));
        self.int(i64::from(track.atmosphere.lights_on));
        self.int(i64::from(track.atmosphere.sky_flash));
        self.ints(track.scenery.color_snap.map(i32::from));
        self.bytes(&track.scenery.texture);
        self.int(i64::from(track.scenery.texture_blend));
        self.int(i64::from(track.scenery.mountain_seed));
        for edge in track.scenery.boundaries {
            self.int(i64::from(edge.is_some()));
            if let Some(edge) = edge {
                self.int(i64::from(edge));
            }
        }
    }

    fn paint(&mut self, paint: CarPaint) {
        for color in [paint.primary, paint.secondary] {
            self.int(i64::from(color.is_some()));
            if let Some(color) = color {
                self.bytes(&color);
            }
        }
    }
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
        self.int(i64::from(tracker.source_object.is_some()));
        if let Some(object) = tracker.source_object {
            self.count(object);
        }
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
        for color in model.paint_colors() {
            self.int(i64::from(color.is_some()));
            if let Some(color) = color {
                self.bytes(&color);
            }
        }
        let rims = model.rim_style();
        self.bytes(&rims.color);
        self.ints([rims.radius, rims.depth]);
        let semantics = model.semantics();
        self.ints([
            i32::from(semantics.casts_shadow),
            i32::from(semantics.decorative),
        ]);
        self.count(model.polygons().len());
        for polygon in model.polygons().iter() {
            self.bytes(&polygon.color);
            self.int(i64::from(polygon.material as u8));
            self.int(i64::from(polygon.paint as u8));
            self.int(i64::from(polygon.light as u8));
            self.ints([
                i32::from(polygon.surface.road),
                i32::from(polygon.surface.outline),
                polygon.surface.legacy_shading,
                polygon.surface.legacy_facing,
            ]);
            self.count(polygon.vertices.len());
            for vertex in &polygon.vertices {
                self.ints(*vertex);
            }
        }
        self.count(model.wheels().len());
        for wheel in model.wheels().iter() {
            self.ints(wheel.center);
            self.ints([
                wheel.width,
                wheel.height,
                i32::from(wheel.steering),
                wheel.legacy_shading,
            ]);
        }
        self.count(model.trackers().len());
        for tracker in model.trackers() {
            self.tracker(tracker);
        }
    }
}
