//! Reversible map-to-grid camera travel, driven only by presentation time.
use super::{Action, Page, preview::Scene};
use bevy::prelude::*;

const TRANSITION_SECONDS: f32 = 1.2;
#[derive(Resource, Default)]
pub(super) struct Journey {
    angle: f32,
    car_angle: f32,
    progress: f32,
    launch: Option<(Transform, f32)>,
}
impl Journey {
    fn advance(&mut self, page: Page, dt: f32) {
        let direction = if page == Page::Cars { 1.0 } else { -1.0 };
        self.progress = (self.progress + direction * dt / TRANSITION_SECONDS).clamp(0.0, 1.0);
        if page == Page::Cars {
            self.car_angle = (self.car_angle + dt * 0.35).rem_euclid(std::f32::consts::TAU);
        }
        if self.progress < 1.0 {
            self.angle = (self.angle + dt * 0.12).rem_euclid(std::f32::consts::TAU);
        }
    }
    fn weight(&self) -> f32 {
        self.progress * self.progress * (3.0 - 2.0 * self.progress)
    }
}
#[derive(Clone, Copy)]
pub(super) struct Framing {
    pub center: Vec3,
    pub radius: f32,
    pub car_offset: Vec3,
    pub car_focus: Vec3,
    pub start: Transform,
}
impl Framing {
    fn pose(self, journey: &Journey) -> Transform {
        let radius = self.radius;
        let offset = Vec3::new(
            journey.angle.sin() * radius,
            radius * 0.85,
            journey.angle.cos() * radius,
        );
        let wide = Transform::from_translation(self.center + offset)
            .looking_at(self.center - Vec3::Y * radius * 0.25, Vec3::Y);
        let car = Transform::from_translation(
            self.car_focus + Quat::from_rotation_y(journey.car_angle) * self.car_offset,
        )
        .looking_at(self.car_focus, Vec3::Y);
        let weight = journey.weight();
        Transform {
            translation: wide.translation.lerp(car.translation, weight),
            rotation: wide.rotation.slerp(car.rotation, weight),
            ..default()
        }
    }
}
pub(super) fn update(
    time: Res<Time>,
    page: Res<Page>,
    scene: Option<Res<Scene>>,
    mut journey: ResMut<Journey>,
    mut actions: MessageWriter<Action>,
    mut cameras: Query<&mut Transform, With<PreviewCamera>>,
) {
    let Some(scene) = scene else {
        return;
    };
    for mut camera in &mut cameras {
        if *page == Page::Starting {
            let (from, elapsed) = journey.launch.get_or_insert((*camera, 0.0));
            let was_finished = *elapsed >= TRANSITION_SECONDS;
            *elapsed += time.delta_secs();
            let progress = (*elapsed / TRANSITION_SECONDS).clamp(0.0, 1.0);
            let weight = progress * progress * (3.0 - 2.0 * progress);
            camera.translation = from
                .translation
                .lerp(scene.framing.start.translation, weight);
            camera.rotation = from.rotation.slerp(scene.framing.start.rotation, weight);
            if progress >= 1.0 && !was_finished {
                actions.write(Action::Launch);
            }
        } else {
            journey.advance(*page, time.delta_secs());
            *camera = scene.framing.pose(&journey);
        }
    }
}
#[derive(Component)]
pub(super) struct PreviewCamera;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn travel_is_reversible_and_takes_the_same_time_at_each_display_rate() {
        for hz in [30_u16, 60, 144] {
            let mut journey = Journey::default();
            let dt = 1.0 / f32::from(hz);
            for _ in 0..hz / 2 {
                journey.advance(Page::Cars, dt);
            }
            assert!((journey.progress - 0.5 / TRANSITION_SECONDS).abs() < 1e-6);
            let before = journey.weight();
            assert!((0.0..1.0).contains(&before));
            journey.advance(Page::Tracks, dt);
            assert!(journey.weight() < before);
            for _ in 0..hz * 2 {
                journey.advance(Page::Cars, dt);
            }
            assert!((journey.weight() - 1.0).abs() < f32::EPSILON);
            for _ in 0..hz * 2 {
                journey.advance(Page::Tracks, dt);
            }
            assert!(journey.weight().abs() < f32::EPSILON);
        }
    }
    #[test]
    fn car_preview_circles_the_subject_at_a_stable_distance() {
        let framing = Framing {
            center: Vec3::ZERO,
            radius: 100.0,
            car_focus: Vec3::new(10.0, 0.0, -20.0),
            car_offset: Vec3::new(0.0, 3.0, 8.0),
            start: Transform::default(),
        };
        for hz in [30_u16, 60, 144] {
            let mut journey = Journey {
                progress: 1.0,
                ..default()
            };
            let before = framing.pose(&journey);
            for _ in 0..hz * 5 {
                journey.advance(Page::Cars, 1.0 / f32::from(hz));
            }
            let after = framing.pose(&journey);
            assert!(after.translation.distance(before.translation) > 8.0);
            assert!(
                (after.translation.distance(framing.car_focus)
                    - before.translation.distance(framing.car_focus))
                .abs()
                    < 1e-5
            );
            assert!((after.translation.y - before.translation.y).abs() < 1e-5);
            assert!((journey.car_angle - 1.75).abs() < 1e-4);
        }
    }
}
