//! Finalize random menu opponents once, before content agreement and simulation.
use nfm_content::{RaceOptions, ai::Role};
#[cfg(test)]
use nfm_sim::ai::config::Profile;

/// Draw once at launch; repeat small pools while preferring distinct other models.
pub(super) fn draw_cars(player: &str, mut candidates: Vec<String>, count: usize) -> Vec<String> {
    if candidates.iter().any(|car| car != player) {
        candidates.retain(|car| car != player);
    }
    fastrand::shuffle(&mut candidates);
    std::iter::once(player.to_owned())
        .chain(candidates.into_iter().cycle().take(count))
        .collect()
}

pub(super) fn finalize(options: &mut RaceOptions) -> nfm_content::Result<()> {
    let count = usize::from(options.bots);
    if count == 0 {
        options.ai.clear();
    } else if options.ai.is_empty() {
        let catalog = options.directory.as_ref().map_or_else(
            nfm_content::Catalog::embedded,
            nfm_content::Catalog::directory,
        );
        let encounter = catalog.stage_metadata(&options.stage)?.ai;
        let mut roles = if encounter.roles.is_empty() {
            let wasters = if count == 1 {
                usize::from(fastrand::bool())
            } else {
                fastrand::usize(1..count)
            };
            (0..count)
                .map(|i| {
                    if i < wasters {
                        Role::Aggressive
                    } else {
                        Role::Racer
                    }
                })
                .collect()
        } else {
            encounter
                .roles
                .iter()
                .copied()
                .cycle()
                .take(count)
                .collect::<Vec<_>>()
        };
        fastrand::shuffle(&mut roles);
        let humans = options.cars.len().saturating_sub(count).max(1);
        let weights = (0..count)
            .map(|bot| {
                let car = options
                    .cars
                    .get(humans + bot)
                    .or_else(|| options.cars.first())
                    .expect("validated car selection");
                catalog.car_metadata(car).map(|m| m.ai.role_weights)
            })
            .collect::<nfm_content::Result<Vec<_>>>()?;
        options.ai = nfm_content::ai_assignment::assign(&roles, &weights, options.seed)
            .into_iter()
            .map(Role::profile)
            .collect();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixtures_have_both_strong_roles_and_stay_fixed_after_finalization() {
        for _ in 0..12 {
            let mut options = RaceOptions {
                bots: 6,
                ..Default::default()
            };
            finalize(&mut options).unwrap();
            assert_eq!(options.ai.len(), 6);
            assert!(options.ai.contains(&Profile::advanced_racer()));
            assert!(options.ai.contains(&Profile::advanced_aggressor()));
            assert!(options.ai.contains(&Profile::focused_racer()));
            assert!(
                options
                    .ai
                    .iter()
                    .all(|profile| profile == &Profile::advanced_racer()
                        || profile == &Profile::advanced_aggressor()
                        || profile == &Profile::focused_racer())
            );
            let agreed = options.ai.clone();
            finalize(&mut options).unwrap();
            assert_eq!(options.ai, agreed);
        }
    }
    #[test]
    fn car_preferences_preserve_feasible_encounters_and_handle_a_racing_only_pool() {
        let mut options = RaceOptions {
            stage: "26".into(),
            bots: 6,
            cars: [
                "2000tornados",
                "formula7",
                "masheen",
                "lescrab",
                "king",
                "drifter",
                "canyenaro",
            ]
            .map(str::to_owned)
            .to_vec(),
            ..Default::default()
        };
        finalize(&mut options).unwrap();
        for bot in [0, 2] {
            assert!(
                [Profile::advanced_racer(), Profile::focused_racer()].contains(&options.ai[bot])
            );
        }
        let encounter = nfm_content::Catalog::embedded()
            .stage_metadata("26")
            .unwrap()
            .ai;
        for role in Role::ALL {
            assert_eq!(
                options.ai.iter().filter(|p| **p == role.profile()).count(),
                encounter.roles.iter().filter(|r| **r == role).count()
            );
        }
        options.cars = vec!["formula7".into(); 7];
        options.ai.clear();
        finalize(&mut options).unwrap();
        assert!(
            options
                .ai
                .iter()
                .all(|p| [Profile::advanced_racer(), Profile::focused_racer()].contains(p))
        );
        options.ai = vec![Profile::advanced_ambusher()];
        finalize(&mut options).unwrap();
        assert_eq!(options.ai, [Profile::advanced_ambusher()]);
    }
    #[test]
    fn explicit_profiles_are_kept_and_zero_or_one_bot_is_valid() {
        let mut options = RaceOptions {
            bots: 6,
            ai: vec![Profile::default()],
            ..Default::default()
        };
        finalize(&mut options).unwrap();
        assert_eq!(options.ai, vec![Profile::default()]);
        options.bots = 0;
        finalize(&mut options).unwrap();
        assert_eq!(options.ai, []);
        options.bots = 1;
        finalize(&mut options).unwrap();
        assert_eq!(options.ai.len(), 1);
        assert!(options.ai[0].validate().is_ok());
    }
}

/// Session-only Freeplay choices, keyed by asset identity rather than menu order.
#[derive(bevy::prelude::Resource, Default)]
pub(super) struct Pool {
    excluded: std::collections::BTreeSet<String>,
}
impl Pool {
    pub fn enabled(&self, key: &str) -> bool {
        !self.excluded.contains(key)
    }
    pub fn toggle(&mut self, key: &str) {
        if !self.excluded.remove(key) {
            self.excluded.insert(key.to_owned());
        }
    }
    pub fn select_all(&mut self, library: &super::library::Library, enabled: bool) {
        self.excluded = if enabled {
            std::collections::BTreeSet::default()
        } else {
            library
                .cars
                .iter()
                .filter(|e| e.path.is_none())
                .map(|e| e.key.clone())
                .collect()
        };
    }
    pub fn count(&self, library: &super::library::Library) -> usize {
        library
            .cars
            .iter()
            .filter(|e| e.path.is_none() && self.enabled(&e.key))
            .count()
    }
    pub fn options(
        &self,
        selection: super::Selection,
        defaults: &RaceOptions,
        library: &super::library::Library,
    ) -> nfm_content::Result<RaceOptions> {
        let mut options = defaults.clone();
        options
            .stage
            .clone_from(&library.stages[selection.stage].key);
        options.cars = vec![library.cars[selection.car].key.clone()];
        options.paint = selection.paint.into_iter().collect();
        self.apply(&mut options, library);
        finalize(&mut options)?;
        Ok(options)
    }
    fn apply(&self, options: &mut RaceOptions, library: &super::library::Library) {
        let player = options.cars[0].clone();
        let cars: Vec<_> = library
            .cars
            .iter()
            .filter(|e| e.path.is_none() && self.enabled(&e.key))
            .map(|e| e.key.clone())
            .collect();
        options.cars = draw_cars(&player, cars, 6);
        let count = options.cars.len() - 1;
        options.bots = u16::try_from(count).expect("six bot slots");
        let paint = options.paint.first().copied();
        options.paint.clear();
        if let Some(paint) = paint {
            options.paint = vec![nfm_sim::definition::CarPaint::default(); count + 1];
            options.paint[0] = paint;
        }
        if options.grid.len() != count + 1 {
            options.grid.clear();
        }
        options.names.clear();
        // The pool can add custom models even when track and player are bundled.
        options.directory = Some(library.root.clone());
    }
}

#[cfg(test)]
mod pool_tests {
    use super::super::{Selection, library::Library};
    use super::*;
    #[test]
    fn a_full_pool_draws_distinct_other_models_and_a_single_model_allows_mirrors() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::new(Some(directory.path()));
        let mut pool = Pool::default();
        let options = pool
            .options(Selection::default(), &RaceOptions::default(), &library)
            .unwrap();
        assert_eq!(
            options
                .cars
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            7
        );
        pool.select_all(&library, false);
        pool.toggle(&library.cars[0].key);
        let options = pool
            .options(Selection::default(), &RaceOptions::default(), &library)
            .unwrap();
        assert_eq!(options.bots, 6);
        assert!(options.cars.iter().all(|car| car == &library.cars[0].key));
        assert_eq!(options.paint, []);
    }
    #[test]
    fn received_models_are_excluded_from_the_local_pool() {
        let directory = tempfile::tempdir().unwrap();
        let mut library = Library::new(Some(directory.path()));
        let mut received = library.cars[0].clone();
        received.key = "cars/received.rad".into();
        received.path =
            Some(bevy::asset::AssetPath::from("cars/received.rad").with_source("received"));
        library.cars.push(received);
        let pool = Pool::default();
        assert_eq!(pool.count(&library), 16);
        let options = pool
            .options(Selection::default(), &RaceOptions::default(), &library)
            .unwrap();
        assert!(!options.cars.iter().any(|key| key == "cars/received.rad"));
    }
}
