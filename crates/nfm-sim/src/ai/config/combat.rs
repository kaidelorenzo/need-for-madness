//! Shared engagement settings and local ambush configuration.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetRule {
    #[default]
    Nearest,
    Leader,
    Weakest,
    Opportunity,
    /// Attack better-placed rivals on the racing line; pursue the final rival
    /// off-line only while losing. Reassessed throughout an engagement.
    RaceThreat,
    /// Prefer reachable, badly damaged opponents, then quick interceptions.
    Finish,
}

impl TargetRule {
    pub(crate) fn evaluates_exchange(self) -> bool {
        matches!(self, Self::Opportunity | Self::RaceThreat | Self::Finish)
    }
}
/// Opponent eligibility/preference, independent of car models and roster size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetGroup {
    #[default]
    Any,
    Humans,
    PreferHumans,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Combat {
    pub target: TargetRule,
    pub target_group: TargetGroup,
    pub max_distance: u16,
    pub pursuit_ms: u16,
    pub cooldown_ms: u16,
    pub lead_ms: u16,
    pub tactic: CombatTactic,
    /// Restrict attacks to a particular roster slot; None considers every opponent.
    pub target_player: Option<u8>,
    pub min_power: u8,
    pub max_damage: u8,
    /// Maximum angle away from the current heading when starting an attack.
    pub attack_angle: u16,
    /// Optional signed target-minus-self route gap for acquiring a new target.
    pub start_gap: Option<RouteGap>,
    /// Admission horizon for a new pursuit; None disables that time limit.
    /// Existing commitments use target validity, pursuit duration and progress bounds.
    pub max_intercept_ms: Option<u16>,
    /// Abandon pursuits that make no meaningful distance gain; zero disables it.
    pub no_progress_ms: u16,
}
impl Default for Combat {
    fn default() -> Self {
        Self {
            target: TargetRule::Nearest,
            target_group: TargetGroup::Any,
            max_distance: 5000,
            pursuit_ms: 2000,
            cooldown_ms: 2000,
            lead_ms: 200,
            tactic: CombatTactic::Pursue,
            target_player: None,
            min_power: 0,
            max_damage: 100,
            attack_angle: 180,
            start_gap: None,
            max_intercept_ms: None,
            no_progress_ms: 0,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct RouteGap {
    pub min: Option<i32>,
    pub max: Option<i32>,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AmbushSite {
    /// Prefer track-authored spots; use route lookahead on unannotated tracks.
    Track,
    RouteAhead {
        distance: u16,
        offset: i16,
    },
    /// Canonical centimetres; useful for authored encounters and custom tracks.
    Position {
        position: [i32; 3],
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ambush {
    pub site: AmbushSite,
    /// The ordinary combat policy used after launch, including shared admission rules.
    pub attack: Combat,
    pub setup_ms: u16,
    pub wait_ms: u16,
    pub trigger_ms: u16,
    pub radius: u16,
}
impl Default for Ambush {
    fn default() -> Self {
        Self {
            site: AmbushSite::Track,
            attack: Combat {
                target: TargetRule::Opportunity,
                max_distance: 15000,
                min_power: 60,
                max_damage: 65,
                pursuit_ms: 4000,
                cooldown_ms: 4000,
                lead_ms: 1500,
                tactic: CombatTactic::Intercept,
                start_gap: Some(RouteGap {
                    min: None,
                    max: Some(-2000),
                }),
                max_intercept_ms: Some(6000),
                no_progress_ms: 1500,
                ..Combat::default()
            },
            setup_ms: 5000,
            wait_ms: 4000,
            trigger_ms: 1200,
            radius: 300,
        }
    }
}
/// Tactics share target selection, commitment and cooldown memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CombatTactic {
    #[default]
    Pursue,
    Intercept,
    RearAttack,
    Block,
}

impl Combat {
    pub(super) fn valid(&self) -> bool {
        self.max_distance > 0
            && self.pursuit_ms > 0
            && self.lead_ms <= 3000
            && self.min_power <= 98
            && self.max_damage <= 100
            && self.attack_angle <= 180
            && self.max_intercept_ms.is_none_or(|v| v > 0)
            && self.start_gap.as_ref().is_none_or(|gap| {
                gap.min.or(gap.max).is_some()
                    && match (gap.min, gap.max) {
                        (Some(min), Some(max)) => min <= max,
                        _ => true,
                    }
            })
    }
}
