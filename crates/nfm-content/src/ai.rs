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
    /// Encounter roles in bot-slot order; menus shuffle the resolved assignments.
    pub roles: Vec<Role>,
    /// Canonical centimetres, shared by any ambusher using this track.
    pub ambush_spots: Vec<[i32; 3]>,
}
impl TrackAi {
    pub(crate) fn valid(&self) -> bool {
        self.roles.len() <= 16 && self.ambush_spots.len() <= 64
    }
    /// Shared default encounter for menus and campaign stages. Authored
    /// encounters retain their exact role slots; the menu may shuffle assignments.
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
    #[must_use]
    pub fn profiles(&self, count: usize) -> Vec<Profile> {
        self.role_mix(count)
            .into_iter()
            .map(Role::profile)
            .collect()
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
        assert_eq!(
            defaults.profiles(6),
            mix.into_iter().map(Role::profile).collect::<Vec<_>>()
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
    fn campaign_roles_are_track_data_and_survive_different_car_choices() {
        use crate::{RaceOptions, campaign::Edition};
        for (edition, index) in [(Edition::Nfm1, 4), (Edition::Nfm2, 15)] {
            let first = edition
                .race(index, "2000tornados", &RaceOptions::default())
                .unwrap();
            let second = edition
                .race(
                    index,
                    "king",
                    &RaceOptions {
                        seed: 42,
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(first.ai, second.ai);
            let data = crate::Catalog::embedded()
                .stage_metadata(&first.stage)
                .unwrap();
            assert_eq!(first.ai, data.ai.profiles(usize::from(first.bots)));
        }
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
