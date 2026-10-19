//! A local camera-relative compass. Target selection never affects driving.
mod route;
use super::{AuxiliaryHud, CameraSettings, RaceCamera, world_position};
use crate::race::Race;
use bevy::prelude::*;
use nfm_config::Navigation;
use nfm_sim::race::{CarSnapshot, Track};

#[derive(Resource, Default)]
pub(crate) struct NavigationSettings {
    mode: Navigation,
    opponent: Option<usize>,
    subject: Option<(usize, u32)>,
    route: route::Guide,
}
impl NavigationSettings {
    pub(crate) fn new(mode: Navigation) -> Self {
        Self { mode, ..default() }
    }
}
#[derive(Component)]
pub(super) struct Arrow;
#[derive(Component)]
pub(super) struct Label;

pub(super) fn spawn(commands: &mut Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            Node {
                position_type: PositionType::Absolute,
                right: px(30),
                bottom: px(30),
                width: px(230),
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    Arrow,
                    Node {
                        width: px(48),
                        height: px(64),
                        margin: UiRect::bottom(px(12)),
                        ..default()
                    },
                ))
                .with_children(|arrow| {
                    // Three rectangles form an arrow without relying on font coverage.
                    for (left, top, height, angle) in [
                        (12, -2, 28, 45.0_f32),
                        (30, -2, 28, -45.0),
                        (22, 4, 48, 0.0),
                    ] {
                        arrow.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(left),
                                top: px(top),
                                width: px(4),
                                height: px(height),
                                ..default()
                            },
                            UiTransform::from_rotation(Rot2::degrees(angle)),
                            BackgroundColor(Color::srgb(1.0, 0.82, 0.2)),
                        ));
                    }
                });
            parent.spawn((
                Label,
                Text::new(""),
                TextFont {
                    font_size: bevy::text::FontSize::Px(18.0),
                    ..default()
                },
                TextLayout::justify(Justify::Center),
            ));
        });
}

// Retain a live target until another is at least 10% closer. Ignore height:
// cars on ramps should not cause rapid target changes on the ground plane.
fn closest(cars: &[CarSnapshot], viewed: usize, previous: Option<usize>) -> Option<usize> {
    let origin = Vec3::from_array(cars[viewed].continuous_world_position());
    let distance = |index: usize| {
        let delta = Vec3::from_array(cars[index].continuous_world_position()) - origin;
        delta.x * delta.x + delta.z * delta.z
    };
    let live = |index: usize| {
        index != viewed
            && !cars[index].physics.is_destroyed()
            && cars[index].progress.eliminated_at.is_none()
    };
    let nearest = (0..cars.len())
        .filter(|&index| live(index))
        .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))?;
    Some(
        previous
            .filter(|&old| {
                old < cars.len() && live(old) && distance(nearest) >= distance(old) * 0.81
            })
            .unwrap_or(nearest),
    )
}

fn bearing(camera: &Transform, delta: Vec3) -> f32 {
    let right = *camera.right();
    let forward = *camera.forward();
    // Flatten pitch so a point straight ahead stays straight up on the compass.
    let right = Vec3::new(right.x, 0.0, right.z).normalize_or_zero();
    let forward = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
    delta.dot(right).atan2(delta.dot(forward))
}

pub(super) fn update(
    race: Res<Race>,
    track: Res<Track>,
    keys: Res<ButtonInput<KeyCode>>,
    settings: (ResMut<NavigationSettings>, Res<CameraSettings>),
    camera: Query<(&Camera, &Transform), With<RaceCamera>>,
    mut arrows: Query<(&mut UiTransform, &mut Visibility), With<Arrow>>,
    mut labels: Query<&mut Text, With<Label>>,
) {
    let (mut settings, view) = settings;
    if keys.just_pressed(KeyCode::Tab) {
        settings.mode = match settings.mode {
            Navigation::Checkpoint => Navigation::Opponent,
            Navigation::Opponent => Navigation::Off,
            Navigation::Off => Navigation::Checkpoint,
        };
    }
    let viewed = race.viewed_player(view.spectate_on_waste);
    let subject = (viewed, race.current.race.restart.round);
    if settings.subject != Some(subject) {
        settings.opponent = None;
        settings.route = route::Guide::default();
        settings.subject = Some(subject);
    }
    let car = &race.current.cars[viewed];
    let origin = Vec3::from_array(car.continuous_world_position()) * super::LEGACY_SCALE;
    let target = match settings.mode {
        Navigation::Checkpoint => settings
            .route
            .target(&track, &car.progress, car.continuous_world_position())
            .filter(|_| car.progress.finished_at.is_none() && !race.is_finished())
            .map(|target| {
                (
                    world_position(target.position),
                    format!(
                        "{}Checkpoint {}",
                        if target.checkpoint { "" } else { "Route · " },
                        car.progress.next_checkpoint + 1
                    ),
                )
            }),
        Navigation::Opponent => {
            settings.opponent = closest(&race.current.cars, viewed, settings.opponent);
            settings.opponent.map(|index| {
                (
                    Vec3::from_array(race.current.cars[index].continuous_world_position())
                        * super::LEGACY_SCALE,
                    race.definition
                        .label(race.current.cars[index].id)
                        .to_owned(),
                )
            })
        }
        Navigation::Off => None,
    };
    let target = target.zip(camera.single().ok());
    for (mut transform, mut visibility) in &mut arrows {
        *visibility = if target.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(((position, _), (camera, pose))) = &target {
            let angle = bearing(pose, *position - origin);
            transform.rotation = Rot2::radians(angle);
            let on_screen = camera
                .world_to_viewport(&GlobalTransform::from(**pose), *position)
                .ok()
                .zip(camera.logical_viewport_rect())
                .is_some_and(|(point, viewport)| viewport.contains(point));
            transform.scale = Vec2::splat(if !on_screen || angle.abs() > 0.6 {
                1.15
            } else {
                0.8
            });
        }
    }
    for mut label in &mut labels {
        label.0 = target
            .as_ref()
            .map_or_else(String::new, |((position, name), _)| {
                let delta = *position - origin;
                format!("{name}\n{:.0} m", Vec2::new(delta.x, delta.z).length())
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compass_is_camera_relative() {
        let camera = Transform::IDENTITY;
        assert_eq!(bearing(&camera, Vec3::NEG_Z), 0.0);
        assert!((bearing(&camera, Vec3::X) - std::f32::consts::FRAC_PI_2).abs() < 0.001);
        let turned = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        assert!(bearing(&turned, Vec3::NEG_X).abs() < 0.001);
    }
    #[test]
    fn nearest_target_is_stable_and_excludes_wasted_cars() {
        let snapshot = nfm_sim::race::Simulation::new(Track::default()).snapshot();
        let mut cars = vec![snapshot.cars[0].clone(); 3];
        cars[0].body.x = 0.0;
        cars[1].body.x = 100.0;
        cars[2].body.x = 95.0;
        assert_eq!(closest(&cars, 0, Some(1)), Some(1));
        cars[2].body.x = 80.0;
        assert_eq!(closest(&cars, 0, Some(1)), Some(2));
        cars[2].progress.eliminated_at = Some(1);
        assert_eq!(closest(&cars, 0, Some(2)), Some(1));
        assert_eq!(closest(&cars[..1], 0, None), None);
    }
}
