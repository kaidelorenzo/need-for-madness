//! Track encounter data, independent of car models and campaign progress.
use nfm_sim::ai::config::Profile;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Racer,
    FocusedRacer,
    Aggressive,
    Hunter,
    Ambusher,
}
impl Role {
    pub const ALL: [Self; 5] = [
        Self::Racer,
        Self::FocusedRacer,
        Self::Aggressive,
        Self::Hunter,
        Self::Ambusher,
    ];
    #[must_use]
    pub fn profile(self) -> Profile {
        match self {
            Self::Racer => Profile::advanced_racer(),
            Self::FocusedRacer => Profile::focused_racer(),
            Self::Aggressive => Profile::advanced_aggressor(),
            Self::Hunter => Profile::advanced_hunter(),
            Self::Ambusher => Profile::advanced_ambusher(),
        }
    }
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct TrackAi {
    /// Desired automatic role mix. Campaigns reserve the final role for the
    /// boss; other assignments honor car preferences. Explicit profiles are exact.
    pub roles: Vec<Role>,
    /// Car that fills the ambusher role when present among the automatic opponents.
    pub ambusher_car: Option<String>,
    /// Canonical centimetres, shared by any ambusher using this track.
    pub ambush_spots: Vec<[i32; 3]>,
    /// Progress-triggered ambushes in order of preference.
    pub ambush_traps: Vec<nfm_sim::race::AmbushTrap>,
}
impl TrackAi {
    pub(crate) fn valid(&self) -> bool {
        self.roles.len() <= 16
            && self
                .ambusher_car
                .as_deref()
                .is_none_or(crate::safe_asset_key)
            && self.ambush_spots.len() + self.ambush_traps.len() <= 64
            && self
                .ambush_traps
                .iter()
                .all(nfm_sim::race::AmbushTrap::valid)
    }

    pub fn apply_locations(self, track: &mut nfm_sim::race::Track) {
        track.ambush_spots = self.ambush_spots;
        track.ambush_traps = self.ambush_traps;
    }
    /// Shared desired encounter for menus and campaign stages. Resolved
    /// assignments depend on the chosen cars and retain a feasible role mix.
    #[must_use]
    pub fn role_mix(&self, count: usize) -> Vec<Role> {
        let roles = if self.roles.is_empty() {
            &[
                Role::Racer,
                Role::Aggressive,
                Role::Racer,
                Role::FocusedRacer,
                Role::Aggressive,
                Role::Racer,
            ][..]
        } else {
            &self.roles
        };
        roles.iter().copied().cycle().take(count).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unannotated_tracks_share_a_racer_majority_and_authored_roles_stay_exact() {
        let defaults = TrackAi::default();
        let mix = defaults.role_mix(6);
        assert_eq!(
            mix.iter()
                .filter(|role| matches!(role, Role::Racer | Role::FocusedRacer))
                .count(),
            4
        );
        assert_eq!(
            mix.iter().filter(|role| **role == Role::Aggressive).count(),
            2
        );
        let authored = TrackAi {
            roles: vec![Role::Ambusher, Role::Hunter],
            ..Default::default()
        };
        assert_eq!(
            authored.role_mix(3),
            vec![Role::Ambusher, Role::Hunter, Role::Ambusher]
        );
    }
    #[test]
    fn heavy_specialists_hunt_even_when_the_track_only_requests_racers() {
        let catalog = crate::Catalog::embedded();
        for seed in 0..16 {
            let profiles = crate::ai_assignment::profiles(
                &catalog,
                &[Role::Racer, Role::FocusedRacer],
                None,
                ["king", "masheen"],
                seed,
            )
            .unwrap();
            assert_eq!(profiles[0], Profile::advanced_hunter());
            assert!(
                [Profile::advanced_hunter(), Profile::advanced_ambusher()].contains(&profiles[1])
            );
        }
    }

    #[test]
    fn el_king_encounters_keep_a_specialist_without_turning_the_field_into_wasters() {
        for index in [6, 7] {
            let race = crate::campaign::Edition::Nfm2
                .race(index, "2000tornados", &crate::RaceOptions::default())
                .unwrap();
            assert_eq!(race.ai.last(), Some(&Profile::advanced_hunter()));
            assert_eq!(
                race.ai
                    .iter()
                    .filter(|profile| **profile == Profile::advanced_hunter()
                        || **profile == Profile::advanced_ambusher())
                    .count(),
                1
            );
        }
    }
    #[test]
    fn vertigo_campaign_reserves_the_ambush_for_masheen() {
        for seed in 0..16 {
            let race = crate::campaign::Edition::Nfm2
                .race(
                    15,
                    "2000tornados",
                    &crate::RaceOptions {
                        seed,
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(race.stage, "26");
            assert_eq!(race.cars[1], "masheen");
            assert_eq!(race.ai[0], Role::Ambusher.profile());
            let practice = crate::campaign::Edition::Nfm2
                .definition()
                .practice_race(
                    15,
                    "2000tornados",
                    &crate::RaceOptions {
                        seed,
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(practice.cars, race.cars);
            assert_eq!(practice.ai[0], Profile::advanced_ambusher());
        }
    }

    #[test]
    fn focused_role_keeps_racing_and_flight_skills_without_combat() {
        use nfm_sim::ai::config::{Controller, Goal};
        let profile = Role::FocusedRacer.profile();
        assert!(profile.validate().is_ok());
        assert!(profile.goals.iter().any(|g| matches!(g, Goal::Race(_))));
        assert!(
            !profile
                .goals
                .iter()
                .any(|g| matches!(g, Goal::Combat(_) | Goal::Ambush(_)))
        );
        assert!(profile.controllers.iter().any(
            |c| matches!(c,Controller::Stunts(s) if s.max_maneuvers==3 && s.reserve_below_ms>=3000)
        ));
    }
    #[test]
    fn campaign_ordinary_roles_honor_car_preferences_and_boss_roles_stay_authored() {
        use crate::{RaceOptions, campaign::Edition};
        let catalog = crate::Catalog::embedded();
        for edition in [Edition::Nfm1, Edition::Nfm2] {
            for index in 0..edition.definition().stages.len() {
                for seed in [0, 1, 2] {
                    let options = RaceOptions {
                        seed,
                        ..RaceOptions::default()
                    };
                    let race = edition.race(index, "2000tornados", &options).unwrap();
                    assert_eq!(
                        race.ai,
                        edition.race(index, "2000tornados", &options).unwrap().ai
                    );
                    let boss = edition.boss(index).is_some();
                    let ordinary = race.ai.len() - usize::from(boss);
                    for (car, profile) in race.cars[1..].iter().zip(&race.ai).take(ordinary) {
                        let role = Role::ALL
                            .into_iter()
                            .find(|role| role.profile() == *profile)
                            .unwrap();
                        assert!(
                            catalog
                                .car_metadata(car)
                                .unwrap()
                                .ai
                                .role_weights
                                .weight(role)
                                > 0,
                            "edition={edition:?} stage={index} seed={seed} car={car} role={role:?}"
                        );
                    }
                    if boss {
                        let roles = catalog
                            .stage_metadata(&race.stage)
                            .unwrap()
                            .ai
                            .role_mix(race.ai.len());
                        assert_eq!(race.ai.last().unwrap(), &roles.last().unwrap().profile());
                    }
                }
            }
        }
    }

    #[test]
    fn one_boss_campaign_and_explicit_profiles_do_not_need_an_ordinary_role_pool() {
        let mut campaign = crate::campaign::Edition::Nfm2.definition().clone();
        campaign.bots = 1;
        campaign.grid.clear();
        campaign.stages.truncate(1);
        campaign.stages[0].boss = Some("masheen".into());
        campaign.stages[0].ai = Some(TrackAi {
            roles: vec![Role::Ambusher],
            ..Default::default()
        });
        let race = campaign
            .race(0, "2000tornados", &crate::RaceOptions::default())
            .unwrap();
        assert_eq!(race.cars, ["2000tornados", "masheen"]);
        assert_eq!(race.ai, [Role::Ambusher.profile()]);
        campaign.stages[0].profiles = vec![Profile::advanced_ambusher()];
        let race = campaign
            .race(0, "2000tornados", &crate::RaceOptions::default())
            .unwrap();
        assert_eq!(race.ai, [Profile::advanced_ambusher()]);
    }
}

#[cfg(test)]
mod validation_tests {
    use crate::stage_metadata::StageMetadata;
    #[test]
    fn encounter_metadata_is_bounded_and_strict() {
        let source =
            "music=26\n[ai]\nroles=['focused_racer','ambusher']\nambush_spots=[[100,0,-5000]]";
        let metadata = StageMetadata::parse(source).unwrap();
        assert_eq!(metadata.ai.ambush_spots, [[100, 0, -5000]]);
        assert!(StageMetadata::parse(&source.replace("focused_racer", "unknown")).is_err());
        assert!(StageMetadata::parse(&source.replace("[ai]", "[ai]\nextra=true")).is_err());
        for (roles, spots, valid) in [(16, 64, true), (17, 64, false), (16, 65, false)] {
            let roles = std::iter::repeat_n("'racer'", roles)
                .collect::<Vec<_>>()
                .join(",");
            let spots = std::iter::repeat_n("[0,0,0]", spots)
                .collect::<Vec<_>>()
                .join(",");
            let source = format!("music=1\n[ai]\nroles=[{roles}]\nambush_spots=[{spots}]");
            assert_eq!(StageMetadata::parse(&source).is_ok(), valid);
        }
    }
}
