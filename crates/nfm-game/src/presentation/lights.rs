//! Night driving lights, attached to authored lamp geometry rather than car-specific offsets.
use super::{CarVisual, RaceCamera, model_position};
use bevy::{ecs::system::SystemParam, prelude::*};
use nfm_sim::{
    model::{LightChannel, Polygon, PolygonMaterial},
    race::Track,
};

#[derive(Component)]
pub(super) struct DrivingLight;

pub(super) fn emission(channel: LightChannel, night: bool) -> bevy::color::LinearRgba {
    use bevy::color::LinearRgba;
    match (night, channel) {
        (true, LightChannel::Front) => LinearRgba::rgb(4.0, 3.6, 2.8),
        (true, LightChannel::Rear) => LinearRgba::rgb(4.0, 0.08, 0.04),
        _ => LinearRgba::BLACK,
    }
}

pub(super) fn spawn(car: &mut ChildSpawnerCommands, polygons: &[Polygon]) {
    if let Some(center) = center(polygons, LightChannel::Front) {
        car.spawn((
            DrivingLight,
            Name::new("Headlight beam"),
            SpotLight {
                color: Color::srgb(1.0, 0.93, 0.78),
                intensity: 12_000.0,
                range: 24.0,
                radius: 0.12,
                inner_angle: 0.35,
                outer_angle: 0.6,
                // Nearby cars already use the stage's directional shadow maps.
                // A single combined beam per car avoids additional shadow passes.
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(center + Vec3::NEG_Z * 0.04)
                .looking_to(Vec3::new(0.0, -0.08, -1.0), Vec3::Y),
            Visibility::Hidden,
        ));
    }
    if let Some(center) = center(polygons, LightChannel::Rear) {
        car.spawn((
            DrivingLight,
            Name::new("Taillight spill"),
            PointLight {
                color: Color::srgb(1.0, 0.02, 0.005),
                intensity: 120.0,
                range: 3.0,
                radius: 0.1,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(center + Vec3::Z * 0.04),
            Visibility::Hidden,
        ));
    }
}
fn center(polygons: &[Polygon], channel: LightChannel) -> Option<Vec3> {
    let mut sum = Vec3::ZERO;
    let mut count = 0.0_f32;
    for polygon in polygons
        .iter()
        .filter(|polygon| polygon.light == channel && polygon.material != PolygonMaterial::Glass)
    {
        for &point in &polygon.vertices {
            sum += model_position(point);
            count += 1.0;
        }
    }
    (count > 0.0).then(|| sum / count)
}
#[derive(SystemParam)]
pub(super) struct View<'w, 's> {
    camera: Query<'w, 's, &'static Transform, With<RaceCamera>>,
    window: Query<'w, 's, &'static Window, With<bevy::window::PrimaryWindow>>,
}

/// Visibility inherits from the car, so loading placeholders and despawns also own the lights.
pub(super) fn update(
    race: Option<Res<crate::race::Race>>,
    track: Option<Res<Track>>,
    assets: Res<super::CarRenderAssets>,
    mut materials: ResMut<Assets<super::CarMaterial>>,
    view: View,
    cars: Query<(&CarVisual, &Transform), Without<RaceCamera>>,
    mut lights: Query<(&ChildOf, &mut Visibility), With<DrivingLight>>,
) {
    let night = track.is_some_and(|track| track.atmosphere.lights_on);
    let scale = view
        .window
        .single()
        .map_or(1.0, |window| window.resolution.scale_factor());
    assets.update_lights(&mut materials, night, scale);
    let camera = view.camera.single().ok();
    for (parent, mut visibility) in &mut lights {
        // Nighttime emissive lamp faces remain visible at any distance. Only nearby cars
        // contribute dynamic lighting, keeping large rosters inexpensive.
        let nearby =
            camera
                .zip(cars.get(parent.parent()).ok())
                .is_some_and(|(camera, (visual, car))| {
                    let alive = race.as_ref().is_none_or(|race| {
                        race.current
                            .cars
                            .get(usize::from(visual.0.0))
                            .is_some_and(|car| !car.physics.is_destroyed())
                    });
                    alive && camera.translation.distance_squared(car.translation) < 80.0_f32.powi(2)
                });
        visibility.set_if_neq(if night && nearby {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    #[test]
    fn authored_lamps_produce_forward_beams_and_short_shadow_free_rear_spill() {
        let model = nfm_sim::model::Model::parse_car(include_str!(
            "../../../../assets/models/2000tornados.rad"
        ))
        .unwrap();
        let mut world = World::new();
        world.init_resource::<super::super::CarRenderAssets>();
        world.init_resource::<Assets<super::super::CarMaterial>>();
        let polygons = model.polygons().to_vec();
        world
            .run_system_once(move |mut commands: Commands| {
                commands
                    .spawn((CarVisual(nfm_sim::race::PlayerId(0)), Transform::default()))
                    .with_children(|car| spawn(car, &polygons));
            })
            .unwrap();
        let (spot, transform) = world
            .query::<(&SpotLight, &Transform)>()
            .single(&world)
            .unwrap();
        assert!(!spot.shadow_maps_enabled);
        assert!(spot.range <= 24.0);
        assert!(transform.forward().dot(Vec3::NEG_Z) > 0.99);
        assert!(transform.forward().y < 0.0);
        assert!(transform.translation.z < 0.0);
        let (tail, transform) = world
            .query::<(&PointLight, &Transform)>()
            .single(&world)
            .unwrap();
        assert!(!tail.shadow_maps_enabled);
        assert!(tail.range <= 3.0);
        assert!(transform.translation.z > 0.0);
        assert!(center(&[], LightChannel::Front).is_none());
        world.spawn((RaceCamera::default(), Transform::default()));
        let mut track = Track::default();
        track.atmosphere.lights_on = true;
        world.insert_resource(track);
        world.run_system_once(update).unwrap();
        assert!(
            world
                .query_filtered::<&Visibility, With<DrivingLight>>()
                .iter(&world)
                .all(|v| *v == Visibility::Inherited)
        );
        let definition = std::sync::Arc::new(nfm_sim::definition::RaceDefinition::practice(
            nfm_sim::roster::PlayerCount::default(),
        ));
        let simulation = nfm_sim::race::Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        world.insert_resource(crate::race::Race {
            mode: crate::race::Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition,
            error: None,
            start: crate::race::StartSequence::Running,
        });
        world.resource_mut::<crate::race::Race>().current.cars[0]
            .physics
            .dest = true;
        world.run_system_once(update).unwrap();
        assert!(
            world
                .query_filtered::<&Visibility, With<DrivingLight>>()
                .iter(&world)
                .all(|v| *v == Visibility::Hidden)
        );
        world.resource_mut::<crate::race::Race>().current.cars[0]
            .physics
            .dest = false;
        world.run_system_once(update).unwrap();
        assert!(
            world
                .query_filtered::<&Visibility, With<DrivingLight>>()
                .iter(&world)
                .all(|v| *v == Visibility::Inherited)
        );
        world.resource_mut::<Track>().atmosphere.lights_on = false;
        world.run_system_once(update).unwrap();
        assert!(
            world
                .query_filtered::<&Visibility, With<DrivingLight>>()
                .iter(&world)
                .all(|v| *v == Visibility::Hidden)
        );
    }
}
