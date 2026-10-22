//! Ordered, data-driven behavior composition. One profile can be shared or assigned per bot.
use crate::model::ModelError;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub goals: Vec<Goal>,
    pub controllers: Vec<Controller>,
}
/// Presets resolve into ordinary behavior lists before content agreement.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ProfileSettings {
    preset: Preset,
    goals: Option<Vec<Goal>>,
    controllers: Option<Vec<Controller>>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Preset {
    #[default]
    Basic,
    Racer,
    Aggressive,
}
impl<'de> Deserialize<'de> for Profile {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if !deserializer.is_human_readable() {
            #[derive(Deserialize)]
            struct Resolved {
                goals: Vec<Goal>,
                controllers: Vec<Controller>,
            }
            let Resolved { goals, controllers } = Resolved::deserialize(deserializer)?;
            return Ok(Self { goals, controllers });
        }
        let settings = ProfileSettings::deserialize(deserializer)?;
        let mut profile = match settings.preset {
            Preset::Basic => Self::default(),
            Preset::Racer => Self::advanced_racer(),
            Preset::Aggressive => Self::advanced_aggressor(),
        };
        if let Some(goals) = settings.goals {
            profile.goals = goals;
        }
        if let Some(controllers) = settings.controllers {
            profile.controllers = controllers;
        }
        Ok(profile)
    }
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            goals: vec![
                Goal::Repair(Repair::default()),
                Goal::Race(Racing::default()),
            ],
            controllers: vec![
                Controller::Recover(Recovery::default()),
                Controller::Stunts(Stunts::default()),
                Controller::Drive(Driving::default()),
            ],
        }
    }
}
/// First applicable goal wins. An empty list supplies no driving intent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Goal {
    Race(Racing),
    Repair(Repair),
    Combat(Combat),
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Racing {
    pub waypoint_radius: u16,
    pub corridor_width: u16,
    /// Follow the route this far ahead in time, bounded by the required checkpoint.
    /// Zero keeps direct waypoint aiming for simpler/custom drivers.
    pub lookahead_ms: u16,
}
impl Default for Racing {
    fn default() -> Self {
        Self {
            waypoint_radius: 900,
            corridor_width: 2000,
            lookahead_ms: 0,
        }
    }
}
/// First controller that handles the current situation wins. Goals and controls compose independently.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Controller {
    Recover(Recovery),
    Stunts(Stunts),
    Drive(Driving),
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Repair {
    pub damage_percent: u8,
    pub max_distance: u16,
    pub timeout_ms: u16,
    pub cooldown_ms: u16,
}
impl Default for Repair {
    fn default() -> Self {
        Self {
            damage_percent: 65,
            max_distance: 12000,
            timeout_ms: 6000,
            cooldown_ms: 2000,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetRule {
    #[default]
    Nearest,
    Leader,
    Weakest,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Combat {
    pub target: TargetRule,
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
}
impl Default for Combat {
    fn default() -> Self {
        Self {
            target: TargetRule::Nearest,
            max_distance: 5000,
            pursuit_ms: 2000,
            cooldown_ms: 2000,
            lead_ms: 200,
            tactic: CombatTactic::Pursue,
            target_player: None,
            min_power: 0,
            max_damage: 100,
            attack_angle: 180,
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
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recovery {
    pub stalled_ms: u16,
    pub reverse_ms: u16,
    /// Minimum actual body displacement during the stall window, independent of wheel spin.
    pub progress_distance: u16,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            stalled_ms: 2000,
            reverse_ms: 1000,
            progress_distance: 150,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Maneuver {
    #[default]
    RollLeft,
    RollRight,
    FrontFlip,
    BackFlip,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stunts {
    pub power_below: u8,
    /// Also seek a stunt before full-power protection expires; zero disables this trigger.
    pub reserve_below_ms: u16,
    pub min_height: u16,
    pub maneuver_ms: u16,
    pub landing_margin_ms: u16,
    pub maneuvers: Vec<Maneuver>,
    /// Additional maneuvers require another full flight-time budget after leveling.
    pub max_maneuvers: u8,
}
impl Default for Stunts {
    fn default() -> Self {
        Self {
            power_below: 70,
            reserve_below_ms: 0,
            min_height: 1000,
            // Roughly 30 authored updates at the original racing-loop cadence.
            maneuver_ms: 1450,
            landing_margin_ms: 500,
            maneuvers: vec![Maneuver::RollLeft, Maneuver::BackFlip],
            max_maneuvers: 1,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Driving {
    pub cruise_speed: u16,
    pub corner_speed: u16,
    pub corner_angle: u16,
    pub slow_distance: u16,
    pub steering_deadzone: u16,
    /// Ordered planners refine a shared steering target and may only lower its speed limit.
    pub policies: Vec<DrivingPolicy>,
}
impl Default for Driving {
    fn default() -> Self {
        Self {
            cruise_speed: 180,
            corner_speed: 70,
            corner_angle: 35,
            slow_distance: 1800,
            steering_deadzone: 5,
            policies: vec![
                DrivingPolicy::Corners(Corners::default()),
                DrivingPolicy::Traffic(Traffic::default()),
                DrivingPolicy::Obstacles(Obstacles::default()),
            ],
        }
    }
}
/// Driving refinements compose instead of competing for exclusive control.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrivingPolicy {
    Corners(Corners),
    Traffic(Traffic),
    Obstacles(Obstacles),
    Stability(Stability),
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Corners {
    /// Expected braking strength in legacy speed units per authored update.
    pub braking: u16,
    pub preview_angle: u16,
}
impl Default for Corners {
    fn default() -> Self {
        Self {
            braking: 4,
            preview_angle: 25,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Traffic {
    pub horizon_ms: u16,
    pub clearance: u16,
    pub pass_offset: u16,
}
impl Default for Traffic {
    fn default() -> Self {
        Self {
            horizon_ms: 750,
            clearance: 240,
            pass_offset: 600,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Obstacles {
    pub horizon_ms: u16,
    pub clearance: u16,
    pub avoidance_angle: u16,
}
impl Default for Obstacles {
    fn default() -> Self {
        Self {
            horizon_ms: 1000,
            clearance: 180,
            avoidance_angle: 35,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stability {
    /// Percentage of sideways motion to countersteer, 0..100.
    pub countersteer: u8,
    /// Allow ground handbrake turns independently of slip countersteering.
    pub handbrake_turns: bool,
    pub handbrake_angle: u16,
    pub handbrake_min_speed: u16,
}
impl Default for Stability {
    fn default() -> Self {
        Self {
            countersteer: 35,
            handbrake_turns: true,
            handbrake_angle: 75,
            handbrake_min_speed: 80,
        }
    }
}
impl DrivingPolicy {
    fn valid(&self) -> bool {
        match self {
            Self::Corners(c) => c.braking > 0 && c.braking <= 50 && c.preview_angle <= 180,
            Self::Traffic(c) => {
                c.horizon_ms > 0
                    && c.horizon_ms <= 3000
                    && c.clearance > 0
                    && c.clearance <= 2000
                    && c.pass_offset >= c.clearance
                    && c.pass_offset <= 2000
            }
            Self::Obstacles(c) => {
                c.horizon_ms > 0
                    && c.horizon_ms <= 3000
                    && c.clearance > 0
                    && c.clearance <= 2000
                    && c.avoidance_angle > 0
                    && c.avoidance_angle <= 80
            }
            Self::Stability(c) => {
                c.countersteer <= 100 && c.handbrake_angle <= 180 && c.handbrake_min_speed > 0
            }
        }
    }
}
impl Profile {
    /// Full racing stack used by the offline challenge's fast racer. This
    /// changes decisions only; cars receive no physics or resource bonuses.
    #[must_use]
    pub fn advanced_racer() -> Self {
        Self {
            goals: vec![
                Goal::Repair(Repair {
                    damage_percent: 55,
                    ..Repair::default()
                }),
                Goal::Race(Racing {
                    waypoint_radius: 700,
                    lookahead_ms: 450,
                    ..Racing::default()
                }),
            ],
            controllers: vec![
                Controller::Recover(Recovery {
                    stalled_ms: 1500,
                    reverse_ms: 900,
                    ..Recovery::default()
                }),
                Controller::Stunts(Stunts {
                    power_below: 98,
                    reserve_below_ms: 2000,
                    min_height: 300,
                    maneuver_ms: 1000,
                    landing_margin_ms: 350,
                    max_maneuvers: 2,
                    maneuvers: vec![Maneuver::RollLeft, Maneuver::RollRight, Maneuver::BackFlip],
                }),
                Controller::Drive(Driving {
                    // The car limits its own speed. Follow the authored route;
                    // generic wall detours fight its full-speed cornering line.
                    // Obstacle avoidance remains available for custom profiles.
                    cruise_speed: 500,
                    corner_speed: 500,
                    slow_distance: 1200,
                    steering_deadzone: 3,
                    policies: vec![
                        DrivingPolicy::Traffic(Traffic {
                            horizon_ms: 1000,
                            ..Traffic::default()
                        }),
                        DrivingPolicy::Stability(Stability {
                            handbrake_turns: false,
                            ..Stability::default()
                        }),
                    ],
                    ..Driving::default()
                }),
            ],
        }
    }

    /// The same driving and stunt skills as the racing preset, with opponent
    /// interception prioritized ahead of checkpoint progress.
    #[must_use]
    pub fn advanced_aggressor() -> Self {
        let mut profile = Self::advanced_racer();
        profile.goals.insert(
            1,
            Goal::Combat(Combat {
                tactic: CombatTactic::Intercept,
                max_distance: 9000,
                pursuit_ms: 4000,
                cooldown_ms: 700,
                lead_ms: 1000,
                min_power: 55,
                max_damage: 85,
                attack_angle: 140,
                ..Combat::default()
            }),
        );
        profile
    }

    /// # Errors
    /// Rejects unbounded stacks and settings outside the controller's supported ranges.
    pub fn validate(&self) -> Result<(), ModelError> {
        let valid = self.goals.len() <= 16
            && self.controllers.len() <= 16
            && self.goals.iter().all(|goal| match goal {
                Goal::Race(c) => {
                    c.waypoint_radius > 0
                        && c.waypoint_radius <= 2000
                        && c.corridor_width >= c.waypoint_radius
                        && c.corridor_width <= 6000
                        && c.lookahead_ms <= 2000
                }
                Goal::Repair(c) => {
                    c.damage_percent <= 100 && c.max_distance > 0 && c.timeout_ms > 0
                }
                Goal::Combat(c) => {
                    c.max_distance > 0
                        && c.pursuit_ms > 0
                        && c.lead_ms <= 3000
                        && c.min_power <= 98
                        && c.max_damage <= 100
                        && c.attack_angle <= 180
                }
            })
            && self.controllers.iter().all(|control| match control {
                Controller::Recover(c) => {
                    c.stalled_ms > 0 && c.reverse_ms > 0 && c.progress_distance > 0
                }
                Controller::Stunts(c) => {
                    c.power_below <= 98
                        && c.min_height > 0
                        && c.maneuver_ms > 0
                        && c.landing_margin_ms > 0
                        && !c.maneuvers.is_empty()
                        && c.maneuvers.len() <= 8
                        && (1..=4).contains(&c.max_maneuvers)
                }
                Controller::Drive(c) => {
                    c.cruise_speed > 0
                        && c.cruise_speed <= 500
                        && c.corner_speed > 0
                        && c.corner_speed <= c.cruise_speed
                        && c.corner_angle <= 180
                        && c.steering_deadzone <= 45
                        && c.policies.len() <= 16
                        && c.policies.iter().all(DrivingPolicy::valid)
                }
            });
        if valid {
            Ok(())
        } else {
            Err(ModelError::new(
                0,
                "invalid AI behavior settings or stack length",
            ))
        }
    }
    pub(crate) fn fingerprint(&self) -> [u8; 32] {
        // Postcard preserves this typed schema's field/sequence order. There are
        // no maps, floats, pointers, or platform-sized settings in profiles.
        let bytes = postcard::to_allocvec(self).expect("validated AI profile serializes");
        *blake3::hash(&bytes).as_bytes()
    }
}
