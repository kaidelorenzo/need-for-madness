//! Read-only dynamic presentation state. Spectators never execute or influence physics.
use crate::{Error, Result};
use nfm_sim::{
    legacy_physics::VehicleDynamics,
    race::RaceState,
    race::{Progress, Snapshot},
};
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
pub struct State {
    frame: u32,
    race: RaceState,
    #[serde(deserialize_with = "cars")]
    cars: Vec<Car>,
}
#[derive(Serialize, Deserialize)]
struct Car {
    id: u8,
    pose: [f32; 7],
    physics: VehicleDynamics,
    progress: Progress,
    vertices: Vec<Vec<[i32; 3]>>,
}
fn cars<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Car>, D::Error> {
    crate::protocol::Bounded::<_, 256>::deserialize(d).map(|v| v.0)
}
impl State {
    #[must_use]
    pub fn capture(snapshot: &Snapshot) -> Self {
        Self {
            frame: snapshot.frame,
            race: snapshot.race.clone(),
            cars: snapshot
                .cars
                .iter()
                .map(|car| Car {
                    id: car.id.0,
                    pose: [
                        car.body.x,
                        car.body.y,
                        car.body.z,
                        car.body.xz,
                        car.body.xy,
                        car.body.zy,
                        car.body.wxz,
                    ],
                    physics: car.physics.clone(),
                    progress: car.progress.clone(),
                    vertices: car
                        .body
                        .polygons
                        .iter()
                        .map(|p| p.vertices.clone())
                        .collect(),
                })
                .collect(),
        }
    }
    /// # Errors
    /// Rejects oversized or invalid dynamic-state frames.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let bytes = postcard::to_allocvec(self).map_err(|_| Error::InvalidManifest)?;
        if bytes.len() > crate::protocol::MAX_MANIFEST_BYTES {
            return Err(Error::InvalidManifest);
        }
        Ok(bytes)
    }
    /// # Errors
    /// Rejects malformed, oversized, mismatched or non-finite presentation state.
    pub fn apply(bytes: &[u8], snapshot: &mut Snapshot) -> Result<bool> {
        if bytes.len() > crate::protocol::MAX_MANIFEST_BYTES {
            return Err(Error::InvalidManifest);
        }
        let state: Self = postcard::from_bytes(bytes).map_err(|_| Error::InvalidManifest)?;
        if (state.race.restart.round, state.frame) < (snapshot.race.restart.round, snapshot.frame) {
            return Ok(false);
        }
        if state.cars.len() != snapshot.cars.len()
            || state.cars.iter().zip(&snapshot.cars).any(|(a, b)| {
                a.id != b.id.0
                    || a.pose.iter().any(|v| !v.is_finite())
                    || a.vertices.len() != b.body.polygons.len()
                    || (!a.physics.face_wear.is_empty()
                        && a.physics.face_wear.len() != b.body.polygons.len())
                    || a.vertices
                        .iter()
                        .zip(b.body.polygons.iter())
                        .any(|(v, p)| v.len() != p.vertices.len())
            })
        {
            return Err(Error::ContentMismatch);
        }
        snapshot.frame = state.frame;
        snapshot.race = state.race;
        for (view, car) in state.cars.into_iter().zip(&mut snapshot.cars) {
            [
                car.body.x,
                car.body.y,
                car.body.z,
                car.body.xz,
                car.body.xy,
                car.body.zy,
                car.body.wxz,
            ] = view.pose;
            car.physics = view.physics;
            car.progress = view.progress;
            for (polygon, vertices) in std::sync::Arc::make_mut(&mut car.body.polygons)
                .iter_mut()
                .zip(view.vertices)
            {
                polygon.vertices = vertices;
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    #[test]
    fn presentation_roundtrip_preserves_damage_and_accepts_a_new_round() {
        let definition = RaceDefinition::practice(PlayerCount::new(2).unwrap());
        let mut original = Simulation::from_definition(&definition).snapshot();
        let mut view = original.clone();
        original.frame = 120;
        original.cars[0].body.x += 150.0;
        original.cars[0].physics.speed = 80.0;
        original.cars[1].progress.completed_laps = 2;
        let polygons = std::sync::Arc::make_mut(&mut original.cars[0].body.polygons);
        polygons[0].vertices[0][0] += 20;
        let face_count = polygons.len();
        original.cars[0].physics.face_wear = vec![
            nfm_sim::legacy_physics::FaceWear {
                accumulated: 42,
                displayed: 27,
            };
            face_count
        ]
        .into();
        let bytes = State::capture(&original).encode().unwrap();
        assert!(State::apply(&bytes, &mut view).unwrap());
        assert_eq!(view.frame, 120);
        assert_eq!(view.cars[0].body.x, original.cars[0].body.x);
        assert_eq!(view.cars[0].physics, original.cars[0].physics);
        assert_eq!(
            view.cars[0].body.polygons[0].vertices,
            original.cars[0].body.polygons[0].vertices
        );
        assert_eq!(view.cars[1].progress, original.cars[1].progress);
        original.frame = 0;
        assert!(!State::apply(&State::capture(&original).encode().unwrap(), &mut view).unwrap());
        original.race.restart.round += 1;
        assert!(State::apply(&State::capture(&original).encode().unwrap(), &mut view).unwrap());
        assert_eq!(view.frame, 0);
    }

    #[test]
    fn rejects_wear_for_the_wrong_number_of_faces_before_mutating_the_snapshot() {
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let mut view = Simulation::from_definition(&definition).snapshot();
        let before = view.digest();
        let mut state = State::capture(&view);
        state.cars[0].physics.face_wear = vec![nfm_sim::legacy_physics::FaceWear::default()].into();
        assert!(State::apply(&state.encode().unwrap(), &mut view).is_err());
        assert_eq!(view.digest(), before);
    }

    #[test]
    fn mismatched_roster_is_rejected_before_changing_any_state() {
        let definition = RaceDefinition::practice(PlayerCount::new(2).unwrap());
        let mut view = Simulation::from_definition(&definition).snapshot();
        let before = view.digest();
        let mut state = State::capture(&view);
        state.frame = 10;
        state.cars[0].pose[0] += 100.0;
        state.cars[1].id = 7;
        assert!(State::apply(&state.encode().unwrap(), &mut view).is_err());
        assert_eq!(view.digest(), before);
        state.cars[1].id = 1;
        state.cars[0].pose[0] = f32::NAN;
        assert!(State::apply(&state.encode().unwrap(), &mut view).is_err());
        assert_eq!(view.digest(), before);
    }
}
