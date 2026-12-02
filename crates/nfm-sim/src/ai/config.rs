//! Ordered, data-driven behavior composition. One profile can be shared or assigned per bot.
mod combat;
mod personalities;
use crate::model::ModelError;
pub use combat::{Ambush, AmbushSite, Combat, CombatTactic, RouteGap, TargetGroup, TargetRule};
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
    Hunter,
    Ambusher,
    FocusedRacer,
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
            Preset::Hunter => Self::advanced_hunter(),
            Preset::Ambusher => Self::advanced_ambusher(),
            Preset::FocusedRacer => Self::focused_racer(),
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
                Controller::Stunts(Stunts {
                    power_below: 98,
                    ..Stunts::default()
                }),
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
    Power(Power),
    Combat(Combat),
    Ambush(Ambush),
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Racing {
    pub corridor_width: u16,
    /// Minimum route preview. Steering response and bend angle may extend it;
    /// the next required checkpoint always bounds it.
    /// Zero keeps direct waypoint aiming for simpler/custom drivers.
    pub lookahead_ms: u16,
}
impl Default for Racing {
    fn default() -> Self {
        Self {
            corridor_width: 2000,
            lookahead_ms: 450,
        }
    }
}
/// Use on-route ramps toward the stunt power target; allow detours when low.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Power {
    pub strategy: ResourceStrategy,
    /// Below this power, leaving the racing line for a feasible ramp is allowed.
    /// On-route opportunities use the stunt controller's `power_below` target.
    pub below: u8,
    pub max_distance: u16,
    pub timeout_ms: u16,
    pub cooldown_ms: u16,
}
impl Default for Power {
    fn default() -> Self {
        Self {
            strategy: ResourceStrategy::Survival,
            below: 65,
            max_distance: 12000,
            timeout_ms: 8000,
            cooldown_ms: 2000,
        }
    }
}
/// Racing prioritizes winning chances; survival roles can repair regardless of placement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceStrategy {
    #[default]
    Survival,
    RacePosition,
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
    pub strategy: ResourceStrategy,
    pub damage_percent: u8,
    /// Above this damage, leave the racing line to seek repairs immediately.
    pub urgent_damage_percent: u8,
    /// Nonurgent racers wait until an approach is this close and unobstructed.
    pub opportunity_radius: u16,
    pub max_distance: u16,
    /// Run-up/flight execution window; alignment travel uses `no_progress_ms`.
    pub timeout_ms: u16,
    pub cooldown_ms: u16,
    /// Yield to other goals when an attempt stops making spatial progress.
    pub no_progress_ms: u16,
}
impl Default for Repair {
    fn default() -> Self {
        Self {
            strategy: ResourceStrategy::Survival,
            damage_percent: 65,
            urgent_damage_percent: 90,
            opportunity_radius: 3000,
            max_distance: 12000,
            timeout_ms: 6000,
            cooldown_ms: 2000,
            no_progress_ms: 2000,
        }
    }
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
    TabletopLeft,
    TabletopRight,
    FrontTabletop,
    BackTabletop,
}
impl Maneuver {
    pub(crate) fn roll(self) -> bool {
        matches!(
            self,
            Self::RollLeft | Self::RollRight | Self::TabletopLeft | Self::TabletopRight
        )
    }
    pub(crate) fn direction(self) -> i32 {
        if matches!(
            self,
            Self::RollRight | Self::FrontFlip | Self::TabletopRight | Self::FrontTabletop
        ) {
            -1
        } else {
            1
        }
    }
    pub(crate) fn tabletop(self) -> bool {
        matches!(
            self,
            Self::TabletopLeft | Self::TabletopRight | Self::FrontTabletop | Self::BackTabletop
        )
    }
    pub(crate) fn earned(self, flags: [bool; 3]) -> bool {
        self.tabletop()
            && flags[if self.roll() {
                0
            } else if self.direction() < 0 {
                1
            } else {
                2
            }]
    }
}
/// How scoring maneuvers are considered; route corrections retain priority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ManeuverSelection {
    #[default]
    Cycle,
    Ordered,
    /// Compare feasible full-physics plans by actual landing reward and progress.
    Reward,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stunts {
    pub power_below: u8,
    /// Also seek a stunt before full-power protection expires; zero disables this trigger.
    pub reserve_below_ms: u16,
    pub min_height: u16,
    /// Upper commitment bound; actual maneuver time is estimated from handling.
    pub max_maneuver_ms: u16,
    pub landing_margin_ms: u16,
    pub maneuvers: Vec<Maneuver>,
    pub selection: ManeuverSelection,
    /// Expensive full-physics admission, retained for explicit reference comparisons.
    pub predict_maneuvers: bool,
    /// Maximum extra health percentage a forecast may spend on a scoring landing.
    pub max_landing_damage_percent: u8,
    /// Additional maneuvers require another full flight-time budget after leveling.
    pub max_maneuvers: u8,
}
impl Default for Stunts {
    fn default() -> Self {
        Self {
            power_below: 70,
            reserve_below_ms: 0,
            min_height: 1000,
            // A ceiling, not a fixed animation timer shared by all cars.
            max_maneuver_ms: 2200,
            landing_margin_ms: 500,
            maneuvers: vec![Maneuver::RollLeft, Maneuver::BackFlip],
            selection: ManeuverSelection::Cycle,
            predict_maneuvers: false,
            max_landing_damage_percent: 0,
            max_maneuvers: 1,
        }
    }
}
/// Ground-control estimate. Full physics is an explicit reference mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GroundModel {
    #[default]
    Planar,
    Physics,
}
/// Deterministic prediction horizon; work never depends on a wall-clock budget.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lookahead {
    pub model: GroundModel,
    pub horizon_ms: u16,
    pub replan_ms: u16,
}
impl Default for Lookahead {
    fn default() -> Self {
        Self {
            model: GroundModel::Planar,
            horizon_ms: 450,
            replan_ms: 150,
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
    pub prediction: Option<Lookahead>,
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
            prediction: None,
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
    /// Begin detouring only after a solid-wall contact.
    pub contact_only: bool,
    pub horizon_ms: u16,
    /// Preferred extra space; narrow detours may use the real footprint instead.
    pub clearance: u16,
    pub avoidance_angle: u16,
}
impl Default for Obstacles {
    fn default() -> Self {
        Self {
            contact_only: false,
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
    /// # Errors
    /// Rejects unbounded stacks and settings outside the controller's supported ranges.
    pub fn validate(&self) -> Result<(), ModelError> {
        let valid = self.goals.len() <= 16
            && self.controllers.len() <= 16
            // Shared route and resource planners each have one policy owner.
            && self.goals.iter().filter(|g| matches!(g, Goal::Race(_))).count() <= 1
            && self.goals.iter().filter(|g| matches!(g, Goal::Power(_))).count() <= 1
            && self.goals.iter().all(|goal| match goal {
                Goal::Race(c) => {
                    c.corridor_width > 0
                        && c.corridor_width <= 6000
                        && c.lookahead_ms <= 2000
                }
                Goal::Repair(c) => {
                    c.damage_percent <= c.urgent_damage_percent
                        && c.urgent_damage_percent <= 100
                        && c.opportunity_radius > 0
                        && c.max_distance > 0
                        && c.timeout_ms > 0
                        && c.no_progress_ms > 0
                }
                Goal::Power(c) => {
                    c.below <= 98 && c.max_distance > 0 && c.timeout_ms > 0 && c.cooldown_ms > 0
                }
                Goal::Combat(c) => c.valid(),
                Goal::Ambush(c) => {
                    c.attack.valid()
                        && c.setup_ms > 0
                        && c.wait_ms > 0
                        && (1..=3000).contains(&c.trigger_ms)
                        && (100..=1500).contains(&c.radius)
                        && match c.site {
                            AmbushSite::RouteAhead { distance, offset } => {
                                (1000..=15000).contains(&distance) && offset.unsigned_abs() <= 2000
                            }
                            AmbushSite::Position { .. } | AmbushSite::Track => true,
                        }
                }
            })
            && self.controllers.iter().all(|control| match control {
                Controller::Recover(c) => {
                    c.stalled_ms > 0 && c.reverse_ms > 0 && c.progress_distance > 0
                }
                Controller::Stunts(c) => {
                    c.max_landing_damage_percent <= 100
                        && c.power_below <= 98
                        && c.min_height > 0
                        && (1..=8000).contains(&c.max_maneuver_ms)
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
                        && c.prediction.as_ref().is_none_or(|p| {
                            (100..=1000).contains(&p.horizon_ms)
                                && (50..=500).contains(&p.replan_ms)
                                && p.replan_ms < p.horizon_ms
                        })
                        && c.policies.len() <= 16
                        && c.policies.iter().all(DrivingPolicy::valid)
                }
            })
            && (!self.goals.iter().any(|g| matches!(g, Goal::Power(_)))
                || self
                    .controllers
                    .iter()
                    .any(|c| matches!(c, Controller::Stunts(_))));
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ground_prediction_model_is_part_of_the_agreed_profile() {
        let planar = Profile::advanced_racer();
        let mut physics = planar.clone();
        for controller in &mut physics.controllers {
            if let Controller::Drive(drive) = controller
                && let Some(prediction) = &mut drive.prediction
            {
                prediction.model = GroundModel::Physics;
            }
        }
        assert_ne!(planar.fingerprint(), physics.fingerprint());
    }

    #[test]
    fn shared_planners_have_one_policy_but_tactical_behaviors_can_repeat() {
        for duplicate in [Goal::Race(Racing::default()), Goal::Power(Power::default())] {
            let mut profile = Profile::advanced_racer();
            profile.goals.push(duplicate);
            assert!(profile.validate().is_err());
        }
        let mut profile = Profile::advanced_aggressor();
        let combat = profile
            .goals
            .iter()
            .find(|g| matches!(g, Goal::Combat(_)))
            .unwrap()
            .clone();
        profile.goals.insert(1, combat);
        assert!(profile.validate().is_ok());
    }
}
