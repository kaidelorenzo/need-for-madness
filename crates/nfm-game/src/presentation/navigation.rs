//! A local camera-relative compass. Target selection never affects driving.
mod arrow;
mod route;
use super::{AuxiliaryHud, CameraSettings, RaceCamera, world_position};
use crate::race::{Race, RaceSettings};
pub(super) use arrow::Material as ArrowMaterial;
use bevy::{ecs::system::SystemParam, prelude::*};
use nfm_config::Navigation;
use nfm_sim::race::{CarSnapshot, Track};

#[derive(Resource, Default)]
pub(crate) struct NavigationSettings {
    mode: Navigation,
    opponent: Option<usize>,
    subject: Option<(usize, u32)>,
    route: route::Guide,
    race_point: Option<RacePoint>,
}
impl NavigationSettings {
    pub(super) fn race_point(&self) -> Option<RacePoint> {
        self.race_point
    }
    pub(super) fn opponent(&self) -> Option<usize> {
        self.opponent.filter(|_| self.mode == Navigation::Opponent)
    }
    pub(super) fn reset(&mut self) {
        *self = Self::new(self.mode);
    }
    pub(crate) fn new(mode: Navigation) -> Self {
        Self { mode, ..default() }
    }
}
#[derive(Clone, Copy)]
pub(super) struct RacePoint {
    pub meters: f32,
    pub checkpoint: bool,
}
const ROUTE_COLOR: Color = Color::srgb(1.0, 0.82, 0.2);
const CAR_COLOR: Color = Color::srgb(0.2, 0.6, 1.0);
pub(super) const CAPTION_SIZE: f32 = 18.0;
const GUIDANCE: &str = "Race guidance";
const NO_OPPONENTS: &str = "No other cars";
const OFF: &str = "Off";
const BEHIND: &str = " | Behind";

pub(super) fn caption_glyphs(binding: &str) -> String {
    format!("{GUIDANCE} {NO_OPPONENTS} {OFF}{BEHIND} {binding}")
}

#[derive(SystemParam)]
pub(super) struct Visuals<'w, 's> {
    arrows: Query<
        'w,
        's,
        (
            &'static MaterialNode<arrow::Material>,
            &'static mut Visibility,
        ),
        With<Arrow>,
    >,
    labels: Query<'w, 's, &'static mut Text, With<Label>>,
    materials: ResMut<'w, Assets<arrow::Material>>,
}
#[derive(Component)]
pub(super) struct Arrow;
#[derive(Component)]
pub(super) struct Label;

pub(super) fn install(app: &mut App) {
    arrow::install(app);
}

pub(super) fn spawn(commands: &mut Commands, materials: &mut Assets<arrow::Material>) {
    let material = materials.add(arrow::Material::new(ROUTE_COLOR, 0.0));
    commands
        .spawn((
            AuxiliaryHud,
            super::RacePresentation,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(18),
                width: percent(100),
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .with_children(|parent| {
            parent.spawn((
                Arrow,
                MaterialNode(material),
                Node {
                    width: px(140),
                    height: px(80),
                    margin: UiRect::bottom(px(12)),
                    ..default()
                },
            ));
            parent.spawn((
                Label,
                crate::input::InputIconText,
                Node {
                    width: px(320),
                    ..default()
                },
                Text::new(""),
                TextFont::from_font_size(CAPTION_SIZE),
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
    roster: Option<Res<RaceSettings>>,
    input: (Res<ButtonInput<KeyCode>>, Res<crate::input::Prompts>),
    settings: (
        ResMut<NavigationSettings>,
        Res<CameraSettings>,
        Res<crate::input::ControllerInput>,
        Res<crate::race::RaceUi>,
    ),
    camera: Query<&Transform, With<RaceCamera>>,
    mut visuals: Visuals,
) {
    let (mut settings, view, controller, ui) = settings;
    let (keys, prompts) = input;
    if !ui.is_open()
        && !race.local_wasted()
        && (keys.just_pressed(KeyCode::Tab)
            || controller.just_pressed_action(crate::input::PromptAction::Navigation))
    {
        settings.mode = match settings.mode {
            Navigation::Checkpoint => Navigation::Opponent,
            Navigation::Opponent => Navigation::Off,
            Navigation::Off => Navigation::Checkpoint,
        };
    }
    let viewed = race.viewed_player(view.spectated_player);
    let subject = (viewed, race.current.race.restart.round);
    if settings.subject != Some(subject) {
        settings.opponent = None;
        settings.route = route::Guide::default();
        settings.subject = Some(subject);
    }
    let car = &race.current.cars[viewed];
    let origin = Vec3::from_array(car.continuous_world_position()) * super::LEGACY_SCALE;
    let race_point = settings
        .route
        .target(&track, &car.progress, car.continuous_world_position())
        .filter(|_| car.progress.finished_at.is_none() && !race.is_finished());
    settings.race_point = race_point.as_ref().map(|target| {
        let delta = world_position(target.position) - origin;
        RacePoint {
            meters: Vec2::new(delta.x, delta.z).length(),
            checkpoint: target.checkpoint,
        }
    });
    let target = match settings.mode {
        Navigation::Checkpoint => race_point.map(|target| world_position(target.position)),
        Navigation::Opponent => {
            settings.opponent = closest(&race.current.cars, viewed, settings.opponent);
            settings.opponent.map(|index| {
                Vec3::from_array(race.current.cars[index].continuous_world_position())
                    * super::LEGACY_SCALE
            })
        }
        Navigation::Off => None,
    };
    let target = target.zip(camera.single().ok());
    let angle = target
        .as_ref()
        .map(|(position, pose)| bearing(pose, *position - origin));
    let color = if settings.mode == Navigation::Opponent {
        CAR_COLOR
    } else {
        ROUTE_COLOR
    };
    for (handle, mut visibility) in &mut visuals.arrows {
        *visibility = if target.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(mut material) = visuals.materials.get_mut(handle.id()) {
            *material = arrow::Material::new(color, angle.unwrap_or(0.0));
        }
    }
    let mode = match settings.mode {
        Navigation::Checkpoint => GUIDANCE,
        Navigation::Opponent => settings.opponent().map_or(NO_OPPONENTS, |index| {
            super::identity::roster_label(
                &race.definition,
                index,
                roster
                    .as_ref()
                    .map_or(&[], |settings| settings.options.cars.as_slice()),
            )
        }),
        Navigation::Off => OFF,
    };
    for mut label in &mut visuals.labels {
        let hint = if race.local_wasted() {
            String::new()
        } else {
            format!(
                " | {}",
                prompts.action(crate::input::PromptAction::Navigation)
            )
        };
        let direction = if angle.is_some_and(|angle| angle.cos() < 0.0) {
            BEHIND
        } else {
            ""
        };
        label.set_if_neq(Text::new(format!("{mode}{hint}{direction}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn arrow_color(world: &World, handle: &Handle<arrow::Material>) -> Color {
        Color::from(
            world
                .resource::<Assets<arrow::Material>>()
                .get(handle)
                .unwrap()
                .color,
        )
    }
    #[test]
    fn compass_is_camera_relative() {
        let camera = Transform::IDENTITY;
        assert_eq!(bearing(&camera, Vec3::NEG_Z), 0.0);
        assert!((bearing(&camera, Vec3::X) - std::f32::consts::FRAC_PI_2).abs() < 0.001);
        let turned = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        assert!(bearing(&turned, Vec3::NEG_X).abs() < 0.001);
    }
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "Exercise target, direction and mode changes in one HUD"
    )]
    fn arrow_size_is_constant_and_tab_exposes_the_target_mode() {
        use crate::race::{Mode, StartSequence};
        use bevy::ecs::system::RunSystemOnce;
        use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
        use std::sync::Arc;
        let definition = Arc::new(
            RaceDefinition::practice(PlayerCount::new(2).unwrap())
                .with_bots(1)
                .unwrap(),
        );
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut world = World::new();
        world.insert_resource(Race {
            mode: Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition,
            error: None,
            start: StartSequence::Running,
        });
        world.insert_resource(RaceSettings {
            options: nfm_content::RaceOptions::default(),
            humans: PlayerCount::default(),
        });
        world.insert_resource(Track::default());
        world.insert_resource(CameraSettings::default());
        world.insert_resource(NavigationSettings::new(Navigation::Opponent));
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<crate::input::ControllerInput>();
        world.init_resource::<crate::input::Prompts>();
        world.init_resource::<crate::race::RaceUi>();
        let camera = world
            .spawn((RaceCamera::default(), Transform::IDENTITY))
            .id();
        world.init_resource::<Assets<arrow::Material>>();
        let material = world
            .resource_mut::<Assets<arrow::Material>>()
            .add(arrow::Material::new(ROUTE_COLOR, 0.0));
        let arrow = world
            .spawn((
                Arrow,
                MaterialNode(material.clone()),
                UiTransform::default(),
                Visibility::Hidden,
            ))
            .id();
        let label = world.spawn((Label, Text::default())).id();
        for yaw in [0.0, 1.0, 2.0, 3.0] {
            world.get_mut::<Transform>(camera).unwrap().rotation = Quat::from_rotation_y(yaw);
            world.run_system_once(update).unwrap();
            assert_eq!(world.get::<UiTransform>(arrow).unwrap().scale, Vec2::ONE);
            assert_eq!(
                *world.get::<Visibility>(arrow).unwrap(),
                Visibility::Inherited
            );
            assert!(
                world
                    .get::<Text>(label)
                    .unwrap()
                    .contains("Tornado Shark | Tab")
            );
            let race = world.resource::<Race>();
            let origin = Vec3::from_array(race.current.cars[0].continuous_world_position());
            let target = Vec3::from_array(race.current.cars[1].continuous_world_position());
            let behind =
                bearing(world.get::<Transform>(camera).unwrap(), target - origin).cos() < 0.0;
            let text = world.get::<Text>(label).unwrap();
            let expected = if behind {
                "Tornado Shark | Tab | Behind"
            } else {
                "Tornado Shark | Tab"
            };
            assert_eq!(text.as_str(), expected);
        }
        assert!(
            !world
                .get::<Text>(label)
                .unwrap()
                .lines()
                .any(|line| line.ends_with(" m"))
        );
        assert_eq!(
            arrow_color(&world, &material),
            Color::from(CAR_COLOR.to_linear())
        );
        for mode in ["Off | Tab", "Race guidance | Tab", "Tornado Shark | Tab"] {
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::Tab);
            world.run_system_once(update).unwrap();
            assert!(world.get::<Text>(label).unwrap().starts_with(mode));
            let expected = if mode.starts_with("Tornado Shark") {
                CAR_COLOR
            } else {
                ROUTE_COLOR
            };
            assert_eq!(
                arrow_color(&world, &material),
                Color::from(expected.to_linear())
            );
        }
        world.resource_mut::<Race>().current.cars[0].physics.dest = true;
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Tab);
        world.run_system_once(update).unwrap();
        assert_eq!(
            world.resource::<NavigationSettings>().mode,
            Navigation::Opponent,
            "Tab after a wreck must not also change navigation"
        );
        assert!(!world.get::<Text>(label).unwrap().contains(" | Tab"));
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
