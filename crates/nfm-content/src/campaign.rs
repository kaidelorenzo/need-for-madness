//! Campaign rules and reproducible race presets, independent of menu and save I/O.
//! Original stage mapping, boss slots and unlock thresholds:
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L7055>
use crate::RaceOptions;
use nfm_sim::{
    ai::config::{Controller, Goal, Maneuver, Profile},
    catalog::CAR_NAMES,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edition {
    Nfm1,
    Nfm2,
}
impl Edition {
    #[must_use]
    pub const fn len(self) -> usize {
        match self {
            Self::Nfm1 => 11,
            Self::Nfm2 => 17,
        }
    }
    #[must_use]
    pub const fn is_empty(self) -> bool {
        false
    }
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nfm1 => "NFM1",
            Self::Nfm2 => "NFM2",
        }
    }
    /// Zero-based campaign index to the multiplayer edition's asset number.
    #[must_use]
    pub fn stage(self, index: usize) -> Option<usize> {
        if index >= self.len() {
            None
        } else if index + 1 == self.len() {
            Some(27)
        } else {
            Some(index + if self == Self::Nfm1 { 1 } else { 11 })
        }
    }
    #[must_use]
    pub fn index(self, stage: usize) -> Option<usize> {
        (0..self.len()).find(|&index| self.stage(index) == Some(stage))
    }
    #[must_use]
    pub fn boss(self, index: usize) -> Option<usize> {
        if index + 1 >= self.len() {
            return None;
        }
        Some(match self {
            Self::Nfm1 => [5, 6, 11, 14, 15][index / 2],
            Self::Nfm2 => 8 + index / 2,
        })
    }
    #[must_use]
    pub fn car_available(self, car: usize, completed: usize) -> bool {
        if car >= CAR_NAMES.len() {
            return false;
        }
        match self {
            Self::Nfm1 => match car {
                0..=4 => true,
                5 => completed >= 2,
                6 => completed >= 4,
                11 => completed >= 6,
                14 => completed >= 8,
                15 => completed >= 10,
                _ => false,
            },
            Self::Nfm2 => car < 8 || completed >= (car - 7) * 2,
        }
    }
    /// The same preset powers campaign and unrestricted freeplay practice.
    /// # Errors
    /// Rejects a stage outside this campaign. Custom player keys may use the supplied asset root.
    pub fn race(
        self,
        index: usize,
        player: &str,
        defaults: &RaceOptions,
    ) -> Result<RaceOptions, &'static str> {
        let stage = self.stage(index).ok_or("invalid campaign stage")?;
        let mut options = defaults.clone();
        options.stage = stage.to_string();
        options.bots = if self == Self::Nfm1 { 4 } else { 6 };
        // GameSparker.loadstage moves the fifth NFM1 slot to the front center.
        // Keep the preset grid in race data so preview and simulation agree.
        // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L2348
        options.grid = if self == Self::Nfm1 {
            [0, -350, 350, 0, 0]
                .into_iter()
                .zip([-760, -380, -380, 0, 760])
                .map(|(x, z)| nfm_sim::stage::GridPosition { x, z, yaw: 0 })
                .collect()
        } else {
            Vec::new()
        };
        options.paint.clear();
        options.names.clear();
        options.ai.clear();
        let boss = self.boss(index).filter(|&boss| CAR_NAMES[boss] != player);
        let mut pool: Vec<_> = CAR_NAMES
            .iter()
            .enumerate()
            .filter(|(slot, key)| {
                **key != player
                    && Some(*slot) != boss
                    && self.car_available(*slot, (index + 1).min(self.len()))
            })
            .map(|(slot, _)| slot)
            .collect();
        // Stable seed-based ordering; no simulation RNG or wall-clock state.
        pool.sort_by_key(|&slot| {
            let mut bytes = options.seed.to_le_bytes().to_vec();
            bytes.extend(index.to_string().as_bytes());
            bytes.push(0);
            bytes.extend(CAR_NAMES[slot].as_bytes());
            *blake3::hash(&bytes).as_bytes()
        });
        let count = usize::from(options.bots);
        // Mandatory secondary rivals from sortcars (beyond the reserved boss).
        let rivals: &[usize] = match (self, stage) {
            (Self::Nfm1, 10) => &[11, 14],
            (Self::Nfm2, 22) => &[11],
            (Self::Nfm2, 24) => &[12, 10],
            (Self::Nfm2, 25) => &[11, 13],
            (Self::Nfm2, 26) => &[13, 12],
            _ => &[],
        };
        let mut slots: Vec<_> = rivals
            .iter()
            .copied()
            .filter(|&slot| CAR_NAMES[slot] != player && Some(slot) != boss)
            .collect();
        let ordinary = count - usize::from(boss.is_some());
        pool.retain(|slot| !slots.contains(slot));
        slots.extend(pool.iter().copied().cycle().take(ordinary - slots.len()));
        if let Some(boss) = boss {
            slots.push(boss);
        }
        options.cars = std::iter::once(player.to_owned())
            .chain(slots.iter().map(|&slot| CAR_NAMES[slot].into()))
            .collect();
        options.ai = slots
            .iter()
            .map(|&slot| profile(stage, boss == Some(slot), slot))
            .collect();
        Ok(options)
    }
}
fn profile(stage: usize, boss: bool, car: usize) -> Profile {
    let wasting = matches!(stage, 3 | 14 | 23) || (boss && matches!(car, 9 | 11 | 13 | 15));
    // Campaign personality selection stays outside the reusable AI policies.
    let mut profile = match car {
        13 => Profile::advanced_ambusher(),
        11 => Profile::advanced_hunter(),
        _ if wasting => Profile::advanced_aggressor(),
        _ => Profile::advanced_racer(),
    };
    if boss || matches!(car, 11 | 13) {
        for goal in &mut profile.goals {
            match goal {
                Goal::Combat(combat) => combat.target_player = Some(0),
                Goal::Ambush(ambush) => ambush.attack.target_player = Some(0),
                _ => {}
            }
        }
    }
    if matches!(stage, 18 | 20 | 26) {
        for controller in &mut profile.controllers {
            if let Controller::Stunts(stunts) = controller {
                stunts.maneuvers =
                    vec![Maneuver::FrontFlip, Maneuver::RollLeft, Maneuver::RollRight];
            }
        }
    }
    profile
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Progress {
    nfm1: u8,
    nfm2: u8,
}
impl Progress {
    #[must_use]
    pub fn completed(&self, edition: Edition) -> usize {
        usize::from(match edition {
            Edition::Nfm1 => self.nfm1,
            Edition::Nfm2 => self.nfm2,
        })
        .min(edition.len())
    }
    #[must_use]
    pub fn stage_available(&self, edition: Edition, index: usize) -> bool {
        index < edition.len() && index <= self.completed(edition)
    }
    pub fn reset(&mut self, edition: Edition) {
        *self.entry(edition) = 0;
    }
    /// Only winning the next unlocked stage advances this edition.
    pub fn win(&mut self, edition: Edition, index: usize) -> bool {
        if index != self.completed(edition) || index >= edition.len() {
            return false;
        }
        *self.entry(edition) += 1;
        true
    }
    fn entry(&mut self, edition: Edition) -> &mut u8 {
        match edition {
            Edition::Nfm1 => &mut self.nfm1,
            Edition::Nfm2 => &mut self.nfm2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heavy_rivals_use_distinct_composable_personalities() {
        for car in [11, 13] {
            let actual = profile(26, false, car);
            assert!(actual.validate().is_ok());
            assert!(actual.goals.iter().any(|goal| matches!(goal,Goal::Combat(c) if c.target_player==Some(0) && c.start_gap.is_some())));
            assert_eq!(
                actual
                    .goals
                    .iter()
                    .any(|goal| matches!(goal,Goal::Ambush(c) if c.attack.target_player==Some(0))),
                car == 13
            );
            assert_eq!(actual.controllers, profile(26, false, 0).controllers);
        }
    }
    #[test]
    #[allow(clippy::float_cmp)] // Authored grid coordinates are exactly representable.
    fn nfm1_boss_uses_the_front_center_grid_in_campaign_and_freeplay_presets() {
        for index in 0..Edition::Nfm1.len() {
            let options = Edition::Nfm1
                .race(index, CAR_NAMES[0], &RaceOptions::default())
                .unwrap();
            let definition = options
                .load(nfm_sim::roster::PlayerCount::new(1).unwrap())
                .unwrap();
            let simulation = nfm_sim::race::Simulation::from_definition(&definition);
            let state = simulation.snapshot();
            assert_eq!((state.cars[4].body.x, state.cars[4].body.z), (0.0, 760.0));
            assert_eq!(
                definition.track().grid[0],
                nfm_sim::stage::GridPosition {
                    x: 0,
                    z: -760,
                    yaw: 0
                }
            );
            if let Some(boss) = Edition::Nfm1.boss(index) {
                assert_eq!(options.cars[4], CAR_NAMES[boss]);
            }
        }
    }
    #[test]
    fn campaigns_map_final_party_and_unlock_independently() {
        let mut progress = Progress::default();
        for edition in [Edition::Nfm1, Edition::Nfm2] {
            for index in 0..edition.len() {
                assert!(progress.stage_available(edition, index));
                assert!(!progress.win(edition, index + 1));
                assert!(progress.win(edition, index));
                assert!(!progress.win(edition, index));
            }
            assert_eq!(edition.stage(edition.len() - 1), Some(27));
            assert!(edition.car_available(15, progress.completed(edition)));
        }
        progress.reset(Edition::Nfm1);
        assert_eq!(progress.completed(Edition::Nfm1), 0);
        assert_eq!(progress.completed(Edition::Nfm2), 17);
    }
    #[test]
    fn every_preset_is_reproducible_valid_and_available_without_progress() {
        for edition in [Edition::Nfm1, Edition::Nfm2] {
            for index in 0..edition.len() {
                let preset = edition
                    .race(index, CAR_NAMES[0], &RaceOptions::default())
                    .unwrap();
                assert_eq!(
                    preset,
                    edition
                        .race(index, CAR_NAMES[0], &RaceOptions::default())
                        .unwrap()
                );
                assert_eq!(preset.cars.len(), 1 + usize::from(preset.bots));
                if let Some(boss) = edition.boss(index) {
                    assert_eq!(preset.cars.last().unwrap(), CAR_NAMES[boss]);
                }
                assert!(preset.ai.iter().all(|profile| profile.validate().is_ok()));
                assert!(
                    preset
                        .load(nfm_sim::roster::PlayerCount::new(1).unwrap())
                        .is_ok()
                );
            }
        }
    }
}
