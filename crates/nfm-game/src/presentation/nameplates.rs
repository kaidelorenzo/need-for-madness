//! Screen-space identities follow rendered cars; no names live in rollback state.
use super::{AuxiliaryHud, CarVisual, RaceCamera};
use crate::race::Race;
use bevy::prelude::*;
use nfm_sim::race::PlayerId;

#[derive(Component)]
pub(super) struct Nameplate {
    player: PlayerId,
    car: Entity,
    height: f32,
}

pub(super) fn spawn(mut commands: Commands, race: Res<Race>, cars: Query<(Entity, &CarVisual)>) {
    for (entity, visual) in &cars {
        let car = &race.current.cars[usize::from(visual.0.0)];
        let definition = &race.definition.cars()[usize::from(car.id.0)];
        let color = race
            .definition
            .paint(car.id)
            .primary
            .or(definition.model().paint_colors()[0])
            .unwrap_or([230; 3]);
        commands.spawn((
            AuxiliaryHud,
            Nameplate {
                player: car.id,
                car: entity,
                height: definition
                    .model()
                    .polygons()
                    .iter()
                    .flat_map(|polygon| &polygon.vertices)
                    .map(|vertex| super::model_position(*vertex).y)
                    .fold(0.0_f32, f32::max)
                    + 0.8,
            },
            Text::new(race.definition.label(car.id)),
            TextFont {
                font_size: bevy::text::FontSize::Px(18.0),
                ..default()
            },
            TextColor(Color::WHITE),
            BackgroundColor(Color::srgba(0.01, 0.02, 0.03, 0.65)),
            BorderColor::all(Color::srgb_u8(color[0], color[1], color[2])),
            TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::BLACK,
            },
            Node {
                position_type: PositionType::Absolute,
                border: UiRect::bottom(px(3)),
                padding: UiRect::axes(px(6), px(2)),
                ..default()
            },
            UiTransform::from_translation(Val2::new(percent(-50), percent(-100))),
            Visibility::Hidden,
        ));
    }
}

type Plates<'w, 's> = Query<
    'w,
    's,
    (
        &'static Nameplate,
        &'static mut Node,
        &'static mut Visibility,
        &'static mut TextColor,
        &'static mut TextShadow,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
    ),
>;

pub(super) fn update(
    race: Res<Race>,
    camera: Query<(&Camera, &Transform), With<RaceCamera>>,
    cars: Query<&Transform, With<CarVisual>>,
    mut labels: Plates,
) {
    let Ok((camera, pose)) = camera.single() else {
        return;
    };
    let viewed = race.current.cars[race.viewed_player()].id;
    for (plate, mut node, mut visibility, mut color, mut shadow, mut background, mut border) in
        &mut labels
    {
        *visibility = Visibility::Hidden;
        if plate.player == viewed {
            continue;
        }
        let Ok(car) = cars.get(plate.car) else {
            continue;
        };
        let position = car.translation + Vec3::Y * plate.height;
        let distance = pose.translation.distance(position);
        let alpha = ((180.0 - distance) / 80.0).clamp(0.0, 1.0);
        if alpha == 0.0 {
            continue;
        }
        let Ok(point) = camera.world_to_viewport(&GlobalTransform::from(*pose), position) else {
            continue;
        };
        if camera
            .logical_viewport_rect()
            .is_none_or(|viewport| !viewport.contains(point))
        {
            continue;
        }
        node.left = px(point.x);
        node.top = px(point.y);
        color.0.set_alpha(alpha);
        shadow.color.set_alpha(alpha);
        background.0.set_alpha(alpha * 0.65);
        border.bottom.set_alpha(alpha);
        *visibility = Visibility::Inherited;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        presentation::PresentationPlugin,
        race::{Mode, StartSequence},
    };
    use bevy::{
        render::{camera::camera_system, texture::ManualTextureViews},
        window::{PrimaryWindow, WindowCreated, WindowResized, WindowScaleFactorChanged},
    };
    use nfm_sim::{
        definition::RaceDefinition,
        race::{Simulation, Track},
        roster::PlayerCount,
    };

    fn scene() -> (App, Entity, Entity, Entity) {
        let definition =
            std::sync::Arc::new(RaceDefinition::practice(PlayerCount::new(2).unwrap()));
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let mut app = App::new();
        app.add_plugins(PresentationPlugin)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<ManualTextureViews>()
            .insert_resource(Track::default())
            .insert_resource(Race {
                mode: Mode::Offline(Box::new(simulation)),
                previous: snapshot.clone(),
                current: snapshot,
                error: None,
                definition,
                start: StartSequence::Running,
            })
            .add_message::<WindowCreated>()
            .add_message::<WindowResized>()
            .add_message::<WindowScaleFactorChanged>()
            .add_message::<AssetEvent<Image>>()
            .add_systems(
                PostUpdate,
                camera_system.in_set(bevy::camera::CameraUpdateSystems),
            );
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Projection::Perspective(PerspectiveProjection::default()),
                Transform::IDENTITY,
                RaceCamera::default(),
            ))
            .id();
        let car = app
            .world_mut()
            .spawn((CarVisual(PlayerId(1)), Transform::from_xyz(1.0, 0.0, -10.0)))
            .id();
        let plate = app
            .world_mut()
            .spawn((
                Nameplate {
                    player: PlayerId(1),
                    car,
                    height: 1.0,
                },
                Node::default(),
                Visibility::Hidden,
                TextColor::default(),
                TextShadow::default(),
                BackgroundColor::default(),
                BorderColor::default(),
            ))
            .id();
        (app, window, camera, plate)
    }

    #[test]
    fn resized_and_rescaled_nameplates_use_the_current_frame_projection() {
        let (mut app, window, camera, plate) = scene();
        for (width, height, scale, zoom) in [
            (1280, 720, 1.0, 1.0),
            (1600, 1000, 1.0, 1.0),
            (1920, 1080, 1.0, 1.0),
            (1920, 1080, 2.0, 1.0),
            (1920, 1080, 2.0, 0.5),
            (1920, 1080, 2.0, 1.5),
            (1024, 768, 1.25, 1.0),
            (1280, 720, 1.0, 1.0),
        ] {
            {
                let mut window = app.world_mut().get_mut::<Window>(window).unwrap();
                window.resolution.set_physical_resolution(width, height);
                window.resolution.set_scale_factor(scale);
            }
            app.world_mut()
                .resource_mut::<super::super::CameraSettings>()
                .zoom = zoom;
            app.world_mut().write_message(WindowResized {
                window,
                width: width as f32 / scale,
                height: height as f32 / scale,
            });
            app.world_mut().write_message(WindowScaleFactorChanged {
                window,
                scale_factor: f64::from(scale),
            });
            app.world_mut().run_schedule(PostUpdate);
            let logical_height = height as f32 / scale;
            // The base view has a 75-degree vertical field of view.
            // Softened OS scaling and manual zoom magnify the projected car point;
            // text/node coordinates remain in logical pixels.
            let offset =
                logical_height / (2.0 * (75.0_f32.to_radians() / 2.0).tan()) * scale.sqrt() * zoom
                    / 10.0;
            let node = app.world().get::<Node>(plate).unwrap();
            let Val::Px(x) = node.left else {
                panic!("pixel position")
            };
            let Val::Px(y) = node.top else {
                panic!("pixel position")
            };
            assert!((x - (width as f32 / scale / 2.0 + offset)).abs() < 0.01);
            assert!((y - (logical_height / 2.0 - offset)).abs() < 0.01);
        }
        app.world_mut().clear_trackers();
        app.world_mut().run_schedule(PostUpdate);
        assert!(
            !app.world()
                .entity(camera)
                .get_ref::<Projection>()
                .unwrap()
                .is_changed(),
            "an unchanged scale/zoom must not trigger projection recalculation"
        );
    }
}
