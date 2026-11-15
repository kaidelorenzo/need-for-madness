//! Screen existing steering trajectories against observed traffic motion.
//! Other cars keep their observed velocity; this is not a collision guarantee.
use crate::ai::{Context, GoalKind, Observation, planning::Plan};

pub(in crate::ai::lookahead) struct Forecast<'a> {
    peers: Vec<(&'a Observation, f64)>,
    dt: f32,
    horizon: f64,
}
impl<'a> Forecast<'a> {
    pub fn empty(hz: u32) -> Self {
        Self {
            peers: Vec::new(),
            dt: crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32,
            horizon: 0.0,
        }
    }
    pub fn new(ctx: &'a Context<'_>, path: &Plan) -> Self {
        let Some(config) = &path.traffic_screen else {
            return Self::empty(ctx.hz);
        };
        let peers = ctx.cars.iter().filter_map(|car| {
            if car.id == ctx.me.id
                || matches!(path.kind, GoalKind::Combat(id) | GoalKind::Ambush(id) if id == car.id)
                || car.active && crate::ai::targeting::favorable_exchange(ctx.me, car)
            {
                return None;
            }
            let delta = [
                f64::from(car.position[0] - ctx.me.position[0]),
                f64::from(car.position[2] - ctx.me.position[2]),
            ];
            let clearance = f64::from(config.clearance) + f64::from(ctx.me.radius + car.radius);
            let initial = delta[0] * delta[0] + delta[1] * delta[1];
            Some((car, initial.min(clearance * clearance)))
        }).collect();
        Self {
            peers,
            dt: crate::race::LEGACY_UPDATES_PER_SECOND / ctx.hz as f32,
            horizon: f64::from(config.horizon_ms)
                * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND)
                / 1000.0,
        }
    }
    pub fn blocked(&self, from: [f32; 3], to: [f32; 3], tick: u32) -> bool {
        let dt = f64::from(self.dt);
        let time = f64::from(tick) * dt;
        if time >= self.horizon || self.peers.is_empty() {
            return false;
        }
        self.peers.iter().any(|(car, envelope)| {
            let below_from =
                f64::from(car.position[1]) + f64::from(car.velocity[1]) * time - f64::from(from[1]);
            let below_to = f64::from(car.position[1]) + f64::from(car.velocity[1]) * (time + dt)
                - f64::from(to[1]);
            if below_from.min(below_to) > 400.0 || below_from.max(below_to) < -400.0 {
                return false;
            }
            let delta = [
                f64::from(car.position[0]) + f64::from(car.velocity[0]) * time - f64::from(from[0]),
                f64::from(car.position[2]) + f64::from(car.velocity[2]) * time - f64::from(from[2]),
            ];
            let relative = [
                f64::from(car.velocity[0]) - f64::from(to[0] - from[0]) / dt,
                f64::from(car.velocity[2]) - f64::from(to[2] - from[2]) / dt,
            ];
            let (_, gap) = crate::ai::prediction::closest_approach(
                delta,
                relative,
                dt.min(self.horizon - time),
            );
            gap[0] * gap[0] + gap[1] * gap[1] < *envelope
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{definition::RaceDefinition, input::Input, race::Simulation};

    #[test]
    fn a_traffic_sweep_checks_between_endpoints_and_allows_vertical_separation() {
        let def = RaceDefinition::practice(crate::roster::PlayerCount::new(2).unwrap());
        let mut sim = Simulation::from_definition(&def);
        sim.step([Input::NEUTRAL; 2]);
        let mut peer = sim.ai_observations()[1].clone();
        peer.position = [0.0; 3];
        peer.velocity = [0.0; 3];
        let mut screen = Forecast {
            peers: vec![(&peer, 100.0_f64.powi(2))],
            dt: 1.0,
            horizon: 21.0,
        };
        for hz in [21, 120] {
            screen.dt = 21.0 / hz as f32;
            for height in [0.0, 401.0] {
                let blocked = (0..hz).any(|tick| {
                    let from = [-500.0 + 1000.0 * tick as f32 / hz as f32, height, 0.0];
                    let to = [-500.0 + 1000.0 * (tick + 1) as f32 / hz as f32, height, 0.0];
                    screen.blocked(from, to, tick)
                });
                assert_eq!(blocked, height == 0.0);
            }
        }
        screen.dt = 1.0;
        assert!(screen.blocked([-500.0, 0.0, 0.0], [500.0, 0.0, 0.0], 0));
    }

    #[test]
    fn an_initial_overlap_can_separate_but_not_deepen() {
        let def = RaceDefinition::practice(crate::roster::PlayerCount::new(2).unwrap());
        let mut sim = Simulation::from_definition(&def);
        sim.step([Input::NEUTRAL; 2]);
        let mut peer = sim.ai_observations()[1].clone();
        peer.position = [0.0; 3];
        peer.velocity = [0.0; 3];
        let screen = Forecast {
            peers: vec![(&peer, 50.0_f64.powi(2))],
            dt: 1.0,
            horizon: 21.0,
        };
        assert!(!screen.blocked([50.0, 0.0, 0.0], [250.0, 0.0, 0.0], 0));
        assert!(screen.blocked([50.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0));
    }
}
