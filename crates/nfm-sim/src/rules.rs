//! Race state and rules, separate from the direct legacy movement port.
//!
//! Pinned Java reference:
//! - [Mad.drive checkpoint, repair and stunt ordering](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L255).
#![allow(
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]
use crate::race::PlayerId;
// Bevy supplies its system parameters by value.
use bevy_ecs::prelude::Resource;
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RepairState {
    pub remaining: Option<u8>,
    pub last_station: Option<usize>,
    pub repairs: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Victory {
    Race,
    Elimination,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    #[default]
    Racing,
    Won {
        player: PlayerId,
        by: Victory,
    },
    Draw,
}
impl Outcome {
    #[must_use]
    pub const fn is_finished(self) -> bool {
        !matches!(self, Self::Racing)
    }
}
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RaceState {
    pub standings: Vec<PlayerId>,
    pub outcome: Outcome,
    pub restart: RestartState,
}

/// Round management is deterministic race state, independent of the legacy solver.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RestartState {
    pub round: u32,
    /// Three seconds on the grid followed by one second showing GO.
    pub start_ticks: u32,
    pub votes: std::collections::BTreeSet<PlayerId>,
}
impl RestartState {
    #[must_use]
    pub fn label(&self, hz: u32) -> Option<String> {
        match self.start_ticks {
            0 => None,
            ticks if ticks > hz => Some((ticks - hz).div_ceil(hz).to_string()),
            _ => Some("GO!".into()),
        }
    }
}

use crate::components::{
    FixedStep, IntegrationState, SimulationRandom, VehicleBody, VehiclePhysics,
};
use crate::{
    legacy_physics::{Body, VehicleDynamics},
    race::{Axis, CarRoster, Checkpoint, Frame, Progress, Track},
};
use bevy_ecs::prelude::*;

/// Original checkpoint envelope from Mad.drive, including gate height.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn crossed_checkpoint(
    body: &Body,
    dynamics: &VehicleDynamics,
    checkpoint: &Checkpoint,
) -> bool {
    let [velocity_x, _, velocity_z] = dynamics.wheel_velocity_sum();
    let near = match checkpoint.axis {
        Axis::Z => (body.z - checkpoint.z as f32).abs() < 60.0 + velocity_z.abs() / 4.0,
        Axis::X => (body.x - checkpoint.x as f32).abs() < 60.0 + velocity_x.abs() / 4.0,
    };
    near && checkpoint_opening_contains([body.x, body.y, body.z], checkpoint)
}

/// Source-space lateral/vertical opening, shared with prospective AI crossings.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn checkpoint_opening_contains(position: [f32; 3], checkpoint: &Checkpoint) -> bool {
    let lateral = match checkpoint.axis {
        Axis::X => position[2] - checkpoint.z as f32,
        Axis::Z => position[0] - checkpoint.x as f32,
    };
    lateral.abs() < 700.0 && (position[1] - checkpoint.y as f32 + 350.0).abs() < 450.0
}
/// Advance one vehicle's race progress, preserving source scan and lap order.
pub(crate) fn advance_progress(
    progress: &mut Progress,
    body: &Body,
    dynamics: &VehicleDynamics,
    track: &Track,
    frame: u32,
) {
    if progress.finished_at.is_some() || progress.eliminated_at.is_some() {
        return;
    }
    progress.elapsed_ticks += 1;
    if dynamics.is_destroyed() {
        return;
    }
    // The original scans checkpoint indices once, allowing consecutive gates
    // in the same tick but never a second scan after wrapping a lap.
    let start = progress.next_checkpoint;
    for index in start..track.checkpoints.len() {
        if !crate::rules::crossed_checkpoint(body, dynamics, &track.checkpoints[index]) {
            break;
        }
        progress.next_checkpoint += 1;
        if progress.next_checkpoint == track.checkpoints.len() {
            progress.next_checkpoint = 0;
            let elapsed = progress.elapsed_ticks;
            let lap_ticks = elapsed - progress.lap_started_at;
            progress.best_lap_ticks = Some(
                progress
                    .best_lap_ticks
                    .map_or(lap_ticks, |best| best.min(lap_ticks)),
            );
            progress.lap_started_at = elapsed;
            progress.completed_laps += 1;
            if progress.completed_laps == track.laps {
                progress.finished_at = Some(frame);
            }
            break;
        }
    }
}

/// Original repair-ring envelope. Integer divisions intentionally precede squaring.
#[must_use]
pub fn inside_repair(body: &Body, station: &crate::stage::RepairStation) -> bool {
    inside_repair_at([body.x, body.y, body.z], station)
}

/// Same body-center predicate for a predicted position in source coordinates.
pub(crate) fn inside_repair_at(body: [f32; 3], station: &crate::stage::RepairStation) -> bool {
    let [x, y, z] = station.position;
    // Repair rings are authored in hundred-unit cells. Preserve that discrete
    // rule locally without quantizing the vehicle's physical pose.
    let body_x = (body[0] as i32) / 100;
    let body_y = (body[1] as i32) / 100;
    let body_z = (body[2] as i32) / 100;
    let dy = body_y - y / 100;
    if station.rotated {
        (body[0] - x as f32).abs() < 200.0 && (body_z - z / 100).pow(2) + dy.pow(2) < 30
    } else {
        (body[2] - z as f32).abs() < 200.0 && (body_x - x / 100).pow(2) + dy.pow(2) < 30
    }
}
#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "race_repair",
    skip_all,
    level = "trace"
)]
pub(crate) fn repair_cars(
    track: Res<Track>,
    roster: Res<CarRoster>,
    mut cars: Query<(
        &crate::race::PlayerId,
        &mut VehicleBody,
        &mut VehiclePhysics,
        &mut IntegrationState,
        &mut Progress,
    )>,
) {
    for (id, mut body, mut dynamics, mut integration, mut progress) in &mut cars {
        let station = track
            .repairs
            .iter()
            .position(|station| inside_repair(&body, station));
        let entering = station.is_some() && progress.repair.last_station != station;
        progress.repair.last_station = station;
        if !entering || progress.repair.remaining == Some(0) {
            continue;
        }
        // Mad's damage reset and GameSparker's newcar reconstruction. Power and
        // velocities are deliberately preserved; repairing is not a respawn.
        crate::legacy_physics::repair_vehicle(
            &mut dynamics,
            &mut body,
            &mut integration,
            roster.0[usize::from(id.0)].model().polygons(),
        );
        progress.eliminated_at = None;
        progress.last_collision = None;
        progress.wasted_by = None;
        progress.repair.repairs += 1;
        if let Some(remaining) = &mut progress.repair.remaining {
            *remaining -= 1;
        }
    }
}
#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "race_stunts",
    skip_all,
    level = "trace"
)]
pub(crate) fn finish_stunts(
    step: Res<FixedStep>,
    roster: Res<CarRoster>,
    mut cars: Query<(
        &crate::race::PlayerId,
        &mut VehicleBody,
        &mut VehiclePhysics,
        &mut IntegrationState,
    )>,
) {
    for (id, mut body, mut dynamics, mut integration) in &mut cars {
        crate::legacy_physics::finish_stunts(
            &mut dynamics,
            &mut body,
            roster.0[usize::from(id.0)].spec(),
            step.0,
            &mut integration,
        );
    }
}
#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "race_results",
    skip_all,
    level = "trace"
)]
pub(crate) fn update_results(
    frame: Res<Frame>,
    hz: Res<crate::race::TickRate>,
    track: Res<Track>,
    mut random: ResMut<SimulationRandom>,
    mut state: ResMut<RaceState>,
    mut cars: Query<(
        &crate::race::PlayerId,
        &VehicleBody,
        &VehiclePhysics,
        &mut Progress,
    )>,
) {
    let mut entries = Vec::new();
    for (id, body, dynamics, mut progress) in &mut cars {
        if dynamics.is_destroyed() && progress.eliminated_at.is_none() {
            progress.eliminated_at = Some(frame.0);
            progress.wasted_by = progress
                .last_collision
                .and_then(|credit| credit.player_at(frame.0, hz.0));
        }
        let checkpoint = &track.checkpoints[progress.next_checkpoint];
        let dx = i64::from((body.x / 100.0 - checkpoint.x as f32 / 100.0) as i32);
        let dz = i64::from((body.z / 100.0 - checkpoint.z as f32 / 100.0) as i32);
        let clear = usize::from(progress.completed_laps) * track.checkpoints.len()
            + progress.next_checkpoint;
        entries.push((
            *id,
            progress.finished_at,
            progress.eliminated_at,
            clear,
            dx * dx + dz * dz,
        ));
    }
    entries.sort_by_key(|(id, finish, eliminated, clear, distance)| {
        (
            eliminated.is_some(),
            finish.is_none(),
            finish.unwrap_or(u32::MAX),
            // Preserve the already drawn order of tied wrecks as they move.
            std::cmp::Reverse(eliminated.unwrap_or(0)),
            std::cmp::Reverse(if eliminated.is_none() { *clear } else { 0 }),
            if eliminated.is_none() { *distance } else { 0 },
            if eliminated.is_some() {
                state.standings.iter().position(|player| player == id)
            } else {
                None
            },
            *id,
        )
    });
    // Draw only when a tied result first occurs. Standings and RNG are both
    // snapshotted, so replay draws identically and later ticks keep the order.
    for tied in entries.chunk_by_mut(|a, b| (a.1, a.2) == (b.1, b.2)) {
        if tied[0].1.or(tied[0].2) == Some(frame.0) {
            // Canonicalize before drawing, independent of ECS query order or
            // the racers' previous positions. Fisher-Yates also handles >2 ties.
            tied.sort_by_key(|entry| entry.0);
            for index in (1..tied.len()).rev() {
                // adapted_random is in [0, 1), so this is in 0..=index.
                #[allow(clippy::cast_sign_loss)]
                let other = (random.adapted_random() * (index + 1) as f64) as usize;
                tied.swap(index, other);
            }
        }
    }
    state.standings = entries.iter().map(|entry| entry.0).collect();
    if state.outcome != Outcome::Racing {
        return;
    }
    if let Some(entry) = entries.iter().find(|entry| entry.1.is_some()) {
        state.outcome = Outcome::Won {
            player: entry.0,
            by: Victory::Race,
        };
    } else {
        let alive = entries
            .iter()
            .filter(|entry| entry.2.is_none())
            .collect::<Vec<_>>();
        if alive.is_empty() {
            if let Some(winner) = entries.first() {
                state.outcome = Outcome::Won {
                    player: winner.0,
                    by: Victory::Elimination,
                };
            }
        } else if alive.len() == 1 && entries.len() > 1 {
            state.outcome = Outcome::Won {
                player: alive[0].0,
                by: Victory::Elimination,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checkpoint_and_repair_envelopes_match_extracted_java_predicates() {
        let base = crate::race::Simulation::default().snapshot().cars[0]
            .body
            .clone();
        for line in include_str!("../tests/fixtures/rules.csv").lines() {
            let fields = line.split(',').collect::<Vec<_>>();
            let mut body = base.clone();
            body.x = fields[0].parse().unwrap();
            body.y = fields[1].parse().unwrap();
            body.z = fields[2].parse().unwrap();
            let velocity = f32::from_bits(u32::from_str_radix(fields[3], 16).unwrap());
            let dynamics = VehicleDynamics {
                scx: [velocity; 4],
                scz: [velocity; 4],
                ..VehicleDynamics::default()
            };
            let z = Checkpoint {
                x: 100,
                y: 250,
                z: 200,
                axis: Axis::Z,
            };
            let x = Checkpoint {
                axis: Axis::X,
                ..z.clone()
            };
            let station = crate::stage::RepairStation {
                position: [100, 0, 200],
                rotated: false,
                special: false,
            };
            let rotated = crate::stage::RepairStation {
                rotated: true,
                ..station.clone()
            };
            let actual = [
                crossed_checkpoint(&body, &dynamics, &z),
                crossed_checkpoint(&body, &dynamics, &x),
                inside_repair(&body, &station),
                inside_repair(&body, &rotated),
            ];
            assert_eq!(
                actual,
                std::array::from_fn(|k| fields[k + 4] == "1"),
                "fixture {line}"
            );
        }
    }
}
