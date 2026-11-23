//! Presets compose ordinary goals. No controller knows car IDs or stage numbers.
use super::{
    Ambush, Combat, CombatTactic, Controller, Driving, DrivingPolicy, Goal, Lookahead, Maneuver,
    ManeuverSelection, Obstacles, Power, Profile, Racing, Recovery, Repair, RouteGap, Stability,
    Stunts, TargetGroup, TargetRule, Traffic,
};
impl Profile {
    /// Full racing stack used by the offline challenge's fast racer. This
    /// changes decisions only; cars receive no physics or resource bonuses.
    #[must_use]
    pub fn advanced_racer() -> Self {
        Self {
            goals: vec![
                Goal::Repair(Repair {
                    damage_percent: 55,
                    urgent_damage_percent: 75,
                    max_distance: 20_000,
                    strategy: super::ResourceStrategy::RacePosition,
                    ..Repair::default()
                }),
                Goal::Power(Power {
                    strategy: super::ResourceStrategy::RacePosition,
                    below: 85,
                    ..Power::default()
                }),
                Goal::Race(Racing::default()),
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
                    max_maneuver_ms: 2200,
                    landing_margin_ms: 350,
                    max_maneuvers: 2,
                    // Choose reward-sized stunts from live motion estimates;
                    // full simulation admission remains an explicit reference mode.
                    maneuvers: vec![
                        Maneuver::RollLeft,
                        Maneuver::RollRight,
                        Maneuver::BackFlip,
                        Maneuver::FrontTabletop,
                        Maneuver::BackTabletop,
                        Maneuver::TabletopLeft,
                        Maneuver::TabletopRight,
                    ],
                    selection: ManeuverSelection::Reward,
                    predict_maneuvers: false,
                    max_landing_damage_percent: 2,
                }),
                Controller::Drive(Driving {
                    // Follow the authored route at speed; static solids refine
                    // blocked segments without treating other cars as walls.
                    cruise_speed: 500,
                    corner_speed: 500,
                    slow_distance: 1200,
                    steering_deadzone: 3,
                    prediction: Some(Lookahead::default()),
                    policies: vec![
                        DrivingPolicy::Obstacles(Obstacles::default()),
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

    /// Race competitively and attack threats on the current racing line.
    /// The last rival ahead may justify a pursuit to win by wasting.
    #[must_use]
    pub fn advanced_aggressor() -> Self {
        let mut profile = Self::advanced_racer();
        profile.goals.insert(
            2,
            Goal::Combat(Combat {
                tactic: CombatTactic::Intercept,
                max_distance: 9000,
                pursuit_ms: 4000,
                cooldown_ms: 700,
                lead_ms: 1000,
                min_power: 85,
                max_damage: 55,
                attack_angle: 140,
                target: TargetRule::RaceThreat,
                target_group: TargetGroup::Any,
                max_intercept_ms: Some(5000),
                no_progress_ms: 1500,
                ..Combat::default()
            }),
        );
        profile
    }

    /// Race specialist: favor a feasible forward flip for power, then glide
    /// toward the route instead of cycling scoring maneuvers. Car-independent.
    #[must_use]
    pub fn focused_racer() -> Self {
        let mut profile = Self::advanced_racer();
        for controller in &mut profile.controllers {
            if let Controller::Stunts(stunts) = controller {
                stunts.reserve_below_ms = 3000;
                stunts.max_maneuvers = 3;
                stunts.selection = ManeuverSelection::Ordered;
                stunts.maneuvers = vec![
                    Maneuver::FrontFlip,
                    Maneuver::RollLeft,
                    Maneuver::RollRight,
                    Maneuver::BackFlip,
                    Maneuver::FrontTabletop,
                    Maneuver::BackTabletop,
                    Maneuver::TabletopLeft,
                    Maneuver::TabletopRight,
                ];
            }
        }
        profile
    }

    /// Opportunistic hunting while not comfortably ahead; repairs and power
    /// management retain the same ordinary driving/controller stack.
    #[must_use]
    pub fn advanced_hunter() -> Self {
        let mut profile = Self::advanced_aggressor();
        for goal in &mut profile.goals {
            match goal {
                Goal::Repair(repair) => repair.strategy = super::ResourceStrategy::Survival,
                Goal::Power(power) => power.strategy = super::ResourceStrategy::Survival,
                _ => {}
            }
        }
        for goal in &mut profile.goals {
            if let Goal::Combat(combat) = goal {
                combat.target = TargetRule::Opportunity;
                combat.target_group = TargetGroup::PreferHumans;
                combat.max_damage = 85;
                combat.max_distance = 14000;
                combat.pursuit_ms = 6000;
                combat.lead_ms = 1500;
                combat.attack_angle = 180;
                combat.min_power = 60;
                combat.start_gap = Some(RouteGap {
                    min: Some(-1500),
                    max: None,
                });
                combat.max_intercept_ms = Some(6000);
            }
        }
        profile
    }
    /// Set up an ambush while ahead; otherwise attack threats along the race route.
    #[must_use]
    pub fn advanced_ambusher() -> Self {
        let mut profile = Self::advanced_hunter();
        for goal in &mut profile.goals {
            if let Goal::Combat(combat) = goal {
                // Backward attacks belong to the prepared ambush. Falling
                // back to unrestricted pursuit turns through nearby traffic
                // before a useful ambush site has even been reached.
                combat.target = TargetRule::RaceThreat;
            }
        }
        let mut ambush = Ambush::default();
        // Checkpoint traps can intercept rivals from the infield. Standings
        // rank the threat without requiring it to be ahead on our own leg.
        ambush.attack.target = TargetRule::Leader;
        profile.goals.insert(2, Goal::Ambush(ambush));
        profile
    }
}
