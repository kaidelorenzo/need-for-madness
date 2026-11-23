//! Reversible map-to-grid camera travel, driven only by presentation time.
use super::{Action, Page, preview::Scene};
use bevy::{ecs::system::SystemParam, prelude::*};

const TRANSITION_SECONDS: f32 = 1.2;
#[derive(Resource, Default)]
pub(super) struct Journey {
    angle: f32,
    car_angle: f32,
    progress: f32,
    launch: Option<(Transform, f32)>,
    launch_sent: bool,
}
impl Journey {
    fn advance(&mut self, page: Page, dt: f32) {
        let direction = if page == Page::Cars { 1.0 } else { -1.0 };
        self.progress = (self.progress + direction * dt / TRANSITION_SECONDS).clamp(0.0, 1.0);
        // Keep orbit endpoints fixed during travel. Advancing both while
        // choosing the shortest arc can flip its direction at the half turn.
        if page == Page::Cars && self.progress >= 1.0 {
            self.car_angle = (self.car_angle + dt * 0.35).rem_euclid(std::f32::consts::TAU);
        }
        if self.progress <= 0.0 {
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
        travel(
            wide,
            car,
            self.center - Vec3::Y * radius * 0.25,
            self.car_focus,
            journey.weight(),
        )
    }
}
// Interpolate the focal point and an orbit around it, rather than cutting a
// straight chord through the track while independently rotating the camera.
fn travel(
    from: Transform,
    to: Transform,
    from_focus: Vec3,
    to_focus: Vec3,
    weight: f32,
) -> Transform {
    if weight <= 0.0 {
        return from;
    }
    if weight >= 1.0 {
        return to;
    }
    let a = from.translation - from_focus;
    let b = to.translation - to_focus;
    let yaw_a = a.x.atan2(a.z);
    let turn = (b.x.atan2(b.z) - yaw_a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    let yaw = yaw_a + turn * weight;
    let radius = Vec2::new(a.x, a.z)
        .length()
        .lerp(Vec2::new(b.x, b.z).length(), weight);
    let focus = from_focus.lerp(to_focus, weight);
    Transform::from_translation(
        focus
            + Vec3::new(
                yaw.sin() * radius,
                a.y.lerp(b.y, weight),
                yaw.cos() * radius,
            ),
    )
    .looking_at(focus, Vec3::Y)
}
#[derive(SystemParam)]
pub(super) struct LaunchReadiness<'w, 's> {
    network: Res<'w, super::network::NetworkMenu>,
    plan: Option<Res<'w, super::LaunchPlan>>,
    arriving: Query<'w, 's, (), With<super::preview::GridArrival>>,
}

pub(super) fn update(
    time: Res<Time>,
    page: Res<Page>,
    scene: Option<Res<Scene>>,
    mut journey: ResMut<Journey>,
    mut actions: MessageWriter<Action>,
    mut cameras: Query<&mut Transform, With<PreviewCamera>>,
    LaunchReadiness {
        network,
        plan,
        arriving,
    }: LaunchReadiness,
) {
    let Some(scene) = scene else {
        return;
    };
    for mut camera in &mut cameras {
        if *page == Page::Starting {
            let (from, elapsed) = journey.launch.get_or_insert((*camera, 0.0));
            *elapsed += time.delta_secs();
            let progress = (*elapsed / TRANSITION_SECONDS).clamp(0.0, 1.0);
            let weight = progress * progress * (3.0 - 2.0 * progress);
            let from_focus = from.translation
                + *from.forward() * from.translation.distance(scene.framing.car_focus);
            let to = scene.framing.start;
            let to_focus = to.translation + *to.forward() * 8.0;
            *camera = travel(*from, to, from_focus, to_focus, weight);
            let lineup_ready = scene.lineup || network.launch.is_some();
            if progress >= 1.0
                && plan.is_some()
                && lineup_ready
                && arriving.is_empty()
                && !journey.launch_sent
            {
                actions.write(Action::Launch);
                journey.launch_sent = true;
            }
        } else {
            journey.launch = None;
            journey.launch_sent = false;
            let view = if *page == Page::Paint {
                Page::Cars
            } else if matches!(
                *page,
                Page::Nickname | Page::Timing(_) | Page::Controls | Page::OpponentPool
            ) {
                network.modal_parent
            } else {
                *page
            };
            journey.advance(view, time.delta_secs());
            *camera = scene.framing.pose(&journey);
        }
    }
}

/// Restore the driving atmosphere before replacing the preview at countdown.
pub(super) fn atmosphere(
    scene: Option<Res<Scene>>,
    track: Option<Res<nfm_sim::race::Track>>,
    journey: Res<Journey>,
    mut cameras: Query<&mut bevy::pbr::DistanceFog, With<PreviewCamera>>,
    mut scenery: Query<&mut Visibility, With<crate::presentation::OverviewScenery>>,
) {
    let (Some(scene), Some(track)) = (scene, track) else {
        return;
    };
    let launch = journey.launch.map_or(0.0, |(_, elapsed)| {
        let t = (elapsed / TRANSITION_SECONDS).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    });
    let overview = (1.0 - journey.weight()) * (1.0 - launch);
    for mut fog in &mut cameras {
        let mut driving = crate::presentation::stage_fog(&track);
        if let bevy::pbr::FogFalloff::Linear { start, end } = &mut driving.falloff {
            *start = start.lerp(scene.framing.radius * 3.0, overview);
            *end = end.lerp(scene.framing.radius * 5.0, overview);
        }
        *fog = driving;
    }
    let visibility = if overview > 0.01 {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut current in &mut scenery {
        current.set_if_neq(visibility);
    }
}
#[derive(Component)]
pub(super) struct PreviewCamera;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn descent_keeps_the_subject_in_view_and_does_not_cut_through_it() {
        let focus = Vec3::new(0.0, 1.0, 0.0);
        let from = Transform::from_xyz(0.0, 30.0, -40.0).looking_at(focus, Vec3::Y);
        let to = Transform::from_xyz(0.0, 4.0, 8.0).looking_at(focus, Vec3::Y);
        for step in 0..=100_u16 {
            let pose = travel(from, to, focus, focus, f32::from(step) / 100.0);
            assert!(pose.translation.y >= to.translation.y);
            assert!(pose.translation.distance(focus) >= to.translation.distance(focus) - 0.001);
            let direction = (focus - pose.translation).normalize();
            assert!(pose.forward().dot(direction) > 0.9999);
        }
        assert_eq!(travel(from, to, focus, focus, 0.0), from);
        assert_eq!(travel(from, to, focus, focus, 1.0), to);
    }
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
