//! Ordered, data-driven behavior composition. One profile can be shared or assigned per bot.
use crate::model::ModelError;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub goals: Vec<Goal>,
    pub controllers: Vec<Controller>,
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
}
impl Default for Racing {
    fn default() -> Self {
        Self {
            waypoint_radius: 900,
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
}
impl Default for Combat {
    fn default() -> Self {
        Self {
            target: TargetRule::Nearest,
            max_distance: 5000,
            pursuit_ms: 2000,
            cooldown_ms: 2000,
            lead_ms: 200,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recovery {
    pub stalled_ms: u16,
    pub reverse_ms: u16,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            stalled_ms: 2000,
            reverse_ms: 1000,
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
    pub min_height: u16,
    pub maneuver_ms: u16,
    pub landing_margin_ms: u16,
    pub maneuvers: Vec<Maneuver>,
}
impl Default for Stunts {
    fn default() -> Self {
        Self {
            power_below: 70,
            min_height: 1000,
            // Roughly 30 authored updates at the original racing-loop cadence.
            maneuver_ms: 1450,
            landing_margin_ms: 500,
            maneuvers: vec![Maneuver::RollLeft, Maneuver::BackFlip],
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
}
impl Default for Driving {
    fn default() -> Self {
        Self {
            cruise_speed: 180,
            corner_speed: 70,
            corner_angle: 35,
            slow_distance: 1800,
            steering_deadzone: 5,
        }
    }
}
impl Profile {
    /// # Errors
    /// Rejects unbounded stacks and settings outside the controller's supported ranges.
    pub fn validate(&self) -> Result<(), ModelError> {
        let valid = self.goals.len() <= 16
            && self.controllers.len() <= 16
            && self.goals.iter().all(|goal| match goal {
                Goal::Race(c) => c.waypoint_radius > 0 && c.waypoint_radius <= 2000,
                Goal::Repair(c) => {
                    c.damage_percent <= 100 && c.max_distance > 0 && c.timeout_ms > 0
                }
                Goal::Combat(c) => c.max_distance > 0 && c.pursuit_ms > 0 && c.lead_ms <= 1000,
            })
            && self.controllers.iter().all(|control| match control {
                Controller::Recover(c) => c.stalled_ms > 0 && c.reverse_ms > 0,
                Controller::Stunts(c) => {
                    c.power_below <= 98
                        && c.min_height > 0
                        && c.maneuver_ms > 0
                        && c.landing_margin_ms > 0
                        && !c.maneuvers.is_empty()
                        && c.maneuvers.len() <= 8
                }
                Controller::Drive(c) => {
                    c.cruise_speed > 0
                        && c.cruise_speed <= 500
                        && c.corner_speed > 0
                        && c.corner_speed <= c.cruise_speed
                        && c.corner_angle <= 180
                        && c.steering_deadzone <= 45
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
