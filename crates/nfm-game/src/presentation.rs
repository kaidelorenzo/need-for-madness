//! Rendering state is disposable; it never feeds back into authoritative physics.
// Bevy system parameters must be passed by value. Model coordinates intentionally
// convert to f32 here; all simulation arithmetic stays in nfm-sim.
#![allow(clippy::needless_pass_by_value, clippy::cast_precision_loss)]
use crate::race::{Mode, Race, RaceSystems, exit};
use bevy::prelude::*;
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology};
use bevy::{
    camera::{Exposure, Hdr},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
};
use nfm_sim::race::{PlayerId, Track};
/// Optical framing is local presentation, independent of monitor DPI and physics.
#[derive(Resource)]
pub(super) struct CameraSettings {
    pub zoom: f32,
}
impl CameraSettings {
    fn vertical_fov(&self) -> f32 {
        2.0 * ((std::f32::consts::FRAC_PI_4 / 2.0).tan() / self.zoom).atan()
    }
}
pub(super) struct PresentationPlugin;
impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                setup.run_if(resource_added::<Race>),
                sync_cars,
                present,
                camera,
                hud,
                exit,
            )
                .chain()
                .after(RaceSystems::Load)
                .run_if(resource_exists::<Race>),
        );
    }
}
#[derive(Component)]
pub(super) struct CarVisual(PlayerId);
#[derive(Component)]
pub(super) struct VisualModel(std::sync::Arc<[nfm_sim::model::Polygon]>);
#[derive(Component)]
pub(super) struct ChaseCamera;
#[derive(Component)]
pub(super) struct RaceHud;

pub(super) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    track: Res<Track>,
    camera_settings: Res<CameraSettings>,
) {
    commands.insert_resource(ClearColor(Color::srgb_u8(
        track.sky[0],
        track.sky[1],
        track.sky[2],
    )));
    spawn_track(&mut commands, &mut meshes, &mut materials, &track);
    commands.spawn((
        DirectionalLight {
            illuminance: 18000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-40.0, 80.0, 30.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: camera_settings.vertical_fov(),
            ..default()
        }),
        // Keep scene lighting in a floating-point target until the display transform.
        Hdr,
        Tonemapping::AgX,
        Exposure::OVERCAST,
        DebandDither::Enabled,
        // Sky-tinted fill keeps shadow detail visible at the outdoor exposure.
        AmbientLight {
            color: Color::srgb_u8(track.sky[0], track.sky[1], track.sky[2]),
            brightness: 1500.0,
            ..default()
        },
        ChaseCamera,
        Transform::from_xyz(-3.0, 6.0, -12.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Text::new(""),
        RaceHud,
        TextFont {
            font_size: bevy::text::FontSize::Px(24.0),
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            top: px(18),
            left: px(22),
            right: px(22),
            ..default()
        },
    ));
}
fn spawn_track(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    if !track.objects.is_empty() {
        spawn_original_track(commands, meshes, materials, track);
        return;
    }
    let ground = materials.add(Color::srgb(0.37, 0.43, 0.32));
    let road = materials.add(Color::srgb(0.18, 0.20, 0.22));
    let paint = materials.add(Color::srgb(0.87, 0.82, 0.61));
    let red = materials.add(Color::srgb(0.78, 0.19, 0.10));
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    commands.spawn((
        Mesh3d(cube.clone()),
        MeshMaterial3d(ground),
        Transform::from_xyz(-40.0, -0.5, 80.0).with_scale(Vec3::new(800.0, 1.0, 800.0)),
    ));
    for (x, z, w, l) in [
        (0.0, 80.0, 16.0, 180.0),
        (-80.0, 80.0, 16.0, 180.0),
        (-40.0, 160.0, 80.0, 16.0),
        (-40.0, 0.0, 80.0, 16.0),
    ] {
        commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(road.clone()),
            Transform::from_xyz(x, 0.01, z).with_scale(Vec3::new(w, 0.02, l)),
        ));
    }
    for k in 0..36_u16 {
        let z = f32::from(k) * 5.0 - 7.5;
        for x in [-8.0, 8.0, -88.0, -72.0] {
            commands.spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(if k % 2 == 0 {
                    paint.clone()
                } else {
                    red.clone()
                }),
                Transform::from_xyz(x, 0.04, z).with_scale(Vec3::new(0.45, 0.06, 2.5)),
            ));
        }
    }
    // The mesh and the tracker share the same plane: original Y points down.
    let ramp_angle = 15_f32.to_radians();
    commands.spawn((
        Mesh3d(cube.clone()),
        MeshMaterial3d(paint.clone()),
        Transform::from_xyz(0.0, 4.5, 80.0)
            .with_rotation(Quat::from_rotation_x(-ramp_angle))
            .with_scale(Vec3::new(20.0, 0.25, 30.0)),
    ));
    for (index, cp) in track.checkpoints.iter().enumerate() {
        let center = Vec3::new(cp.x as f32 / 100.0, 0.0, cp.z as f32 / 100.0);
        let rotated = matches!(cp.axis, nfm_sim::race::Axis::X);
        let axis = if rotated { Vec3::Z } else { Vec3::X };
        for side in [-1.0, 1.0] {
            commands.spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(paint.clone()),
                Transform::from_translation(center + axis * (side * 7.0) + Vec3::Y * 3.0)
                    .with_scale(Vec3::new(0.35, 6.0, 0.35)),
            ));
        }
        let scale = if rotated {
            Vec3::new(0.35, 0.6, 14.4)
        } else {
            Vec3::new(14.4, 0.6, 0.35)
        };
        commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(if index == 0 {
                red.clone()
            } else {
                paint.clone()
            }),
            Transform::from_translation(center + Vec3::Y * 6.0).with_scale(scale),
        ));
    }
}
pub(super) fn sync_cars(
    race: Res<Race>,
    known: Query<(Entity, &CarVisual)>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut present = vec![false; race.current.cars.len()];
    for (entity, car) in &known {
        if let Some(found) = present.get_mut(usize::from(car.0.0)) {
            *found = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    for car in &race.current.cars {
        if !present[usize::from(car.id.0)] {
            spawn_car(&mut commands, &mut meshes, &mut materials, car);
        }
    }
}
fn spawn_car(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    snapshot: &nfm_sim::race::CarSnapshot,
) {
    let id = snapshot.id.0;
    let color = if id == 0 {
        Color::srgb(0.25, 0.61, 0.95)
    } else {
        Color::srgb(0.95, 0.38, 0.13)
    };
    let material = materials.add(StandardMaterial {
        base_color: if id == 0 { Color::WHITE } else { color },
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    let tire = materials.add(Color::srgb(0.035, 0.035, 0.035));
    let polygons = snapshot.body.polygons.clone();
    let model = meshes.add(car_mesh(&polygons));
    commands
        .spawn((
            CarVisual(PlayerId(id)),
            VisualModel(polygons),
            Mesh3d(model),
            MeshMaterial3d(material),
            Transform::default(),
            Visibility::default(),
        ))
        .with_children(|car| {
            for wheel in snapshot.wheels.iter() {
                let mesh = meshes.add(Cylinder::new(
                    wheel.height as f32 * 1.3 / 100.0,
                    wheel.width.abs() as f32 * 0.8 / 100.0,
                ));
                car.spawn((
                    Mesh3d(mesh),
                    MeshMaterial3d(tire.clone()),
                    Transform::from_xyz(
                        wheel.center[0] as f32 / 100.0,
                        -wheel.center[1] as f32 / 100.0,
                        wheel.center[2] as f32 / 100.0,
                    )
                    .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
                ));
            }
        });
}

fn position(body: &nfm_sim::legacy_physics::Body) -> Vec3 {
    Vec3::new(
        body.x as f32 / 100.0,
        (250 - body.y) as f32 / 100.0,
        body.z as f32 / 100.0,
    )
}
fn rotation(body: &nfm_sim::legacy_physics::Body) -> Quat {
    Quat::from_rotation_y(-(body.xz as f32).to_radians())
        * Quat::from_rotation_x(-(body.zy as f32).to_radians())
        * Quat::from_rotation_z(-(body.xy as f32).to_radians())
}
pub(super) fn present(
    race: Res<Race>,
    fixed: Res<Time<Fixed>>,
    mut cars: Query<(&CarVisual, &mut Transform, &Mesh3d, &mut VisualModel)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (visual, mut transform, mesh, mut model) in &mut cars {
        let id = usize::from(visual.0.0);
        let Some(new) = race.current.cars.get(id).map(|car| &car.body) else {
            continue;
        };
        let old = race.previous.cars.get(id).map_or(new, |car| &car.body);
        let alpha = fixed.overstep_fraction();
        transform.translation = position(old).lerp(position(new), alpha);
        transform.rotation = rotation(old).slerp(rotation(new), alpha);
        if model.0 != new.polygons {
            if let Some(mut asset) = meshes.get_mut(&mesh.0) {
                *asset = car_mesh(&new.polygons);
            }
            model.0.clone_from(&new.polygons);
        }
    }
}
pub(super) fn camera(
    race: Res<Race>,
    time: Res<Time>,
    mut cameras: Query<&mut Transform, With<ChaseCamera>>,
) {
    let player = match &race.mode {
        Mode::Offline(_) => 0,
        Mode::Online(c) => usize::from(c.player().unwrap_or(0)),
    };
    let car = &race.current.cars[player.min(race.current.cars.len() - 1)].body;
    let target = position(car);
    let yaw = Quat::from_rotation_y(-(car.xz as f32).to_radians());
    let desired = target + yaw * Vec3::new(0.0, 5.0, -10.0);
    for mut camera in &mut cameras {
        camera.translation = camera
            .translation
            .lerp(desired, 1.0 - (-8.0 * time.delta_secs()).exp());
        camera.look_at(target + Vec3::Y, Vec3::Y);
    }
}
pub(super) fn hud(race: Res<Race>, track: Res<Track>, mut text: Query<&mut Text, With<RaceHud>>) {
    let player = match &race.mode {
        Mode::Offline(_) => 0,
        Mode::Online(c) => usize::from(c.player().unwrap_or(0)),
    };
    let car = &race.current.cars[player.min(race.current.cars.len() - 1)];
    let status = if let Some(error) = &race.error {
        format!("Connection stopped: {error}")
    } else if let Mode::Online(c) = &race.mode {
        if c.started() {
            format!("Player {}", player + 1)
        } else {
            "Waiting for all drivers...".into()
        }
    } else {
        "Local race".into()
    };
    let line = if car.physics.is_destroyed() {
        "WASTED".into()
    } else if car.progress.finished_at.is_some() {
        "RACE FINISHED".into()
    } else {
        format!(
            "LAP {} / {}    CHECKPOINT {} / {}",
            (car.progress.completed_laps + 1).min(track.laps),
            track.laps,
            car.progress.next_checkpoint + 1,
            track.checkpoints.len()
        )
    };
    let max_damage = race
        .definition
        .cars()
        .get(player)
        .unwrap_or(&race.definition.cars()[0])
        .maximum_damage();
    let damage =
        (car.physics.damage_magnitude() as f32 / max_damage as f32 * 100.0).clamp(0.0, 100.0);
    let rank = race
        .current
        .race
        .standings
        .iter()
        .position(|id| *id == car.id)
        .map_or(1, |n| n + 1);
    let outcome = match race.current.race.outcome {
        nfm_sim::race::Outcome::Racing => String::new(),
        nfm_sim::race::Outcome::Draw => " | No survivors".into(),
        nfm_sim::race::Outcome::Won { player, by } => {
            let reason = match by {
                nfm_sim::race::Victory::Race => "finishes first",
                nfm_sim::race::Victory::Elimination => "is the last car running",
            };
            format!(" | Player {} {reason}", player.0 + 1)
        }
    };
    for mut text in &mut text {
        text.0 = format!(
            "{} | Position {rank}/{} | Damage {damage:02.0}%{outcome}\n{line}\nSpeed {:03.0}    Power {:02.0}\n{status}\n\nWASD / arrows | Drive\nSpace | Handbrake / air stunts    Esc | Quit\nM | Mute music    N | Mute effects    F11 | Fullscreen",
            track.name,
            race.current.cars.len(),
            car.physics.speed.abs(),
            car.physics.power
        );
    }
}
fn car_mesh(polygons: &[nfm_sim::model::Polygon]) -> Mesh {
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for polygon in polygons {
        let color = if polygon.glass {
            Color::srgb(0.12, 0.22, 0.28)
        } else {
            Color::srgb_u8(polygon.color[0], polygon.color[1], polygon.color[2])
        }
        .to_linear()
        .to_f32_array();
        for k in 1..polygon.vertices.len() - 1 {
            for index in [0, k, k + 1] {
                let v = polygon.vertices[index];
                positions.push([
                    v[0] as f32 / 100.0,
                    -(v[1] as f32) / 100.0,
                    v[2] as f32 / 100.0,
                ]);
                colors.push(color);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_computed_normals()
}

fn spawn_original_track(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    let mut cache = std::collections::HashMap::new();
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        cull_mode: None,
        double_sided: true,
        perceptual_roughness: 0.9,
        ..default()
    });
    let mut min = Vec2::splat(0.0);
    let mut max = min;
    for object in &track.objects {
        // Pointer identity is only a disposable render-cache key, never a simulation input.
        let key = std::sync::Arc::as_ptr(&object.model) as usize;
        let mesh = cache
            .entry(key)
            .or_insert_with(|| meshes.add(car_mesh(object.model.polygons())))
            .clone();
        let position = Vec3::new(
            object.position[0] as f32 / 100.0,
            (250 - object.position[1]) as f32 / 100.0,
            object.position[2] as f32 / 100.0,
        );
        min = min.min(Vec2::new(position.x, position.z));
        max = max.max(Vec2::new(position.x, position.z));
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(position)
                .with_rotation(Quat::from_rotation_y(-(object.yaw as f32).to_radians())),
        ));
    }
    let center = (min + max) / 2.0;
    let size = max - min + Vec2::splat(200.0);
    let ground = materials.add(Color::srgb_u8(
        track.ground[0],
        track.ground[1],
        track.ground[2],
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(size.x, 0.2, size.y))),
        MeshMaterial3d(ground),
        Transform::from_xyz(center.x, -0.11, center.y),
    ));
}

#[cfg(test)]
mod camera_tests {
    use super::CameraSettings;
    #[test]
    fn viewport_density_and_aspect_preserve_vertical_gameplay_framing() {
        use bevy::{camera::CameraProjection, prelude::*};
        let mut projection = PerspectiveProjection {
            fov: CameraSettings { zoom: 1.0 }.vertical_fov(),
            ..default()
        };
        let point = Vec3::new(1.0, 1.0, -10.0);
        projection.update(1280.0, 720.0);
        let reference = projection.get_clip_from_view().project_point3(point);
        for (width, height) in [(2560.0, 1440.0), (960.0, 720.0), (1680.0, 720.0)] {
            projection.update(width, height);
            let actual = projection.get_clip_from_view().project_point3(point);
            assert!((actual.y - reference.y).abs() < 1e-6);
            let expected_x = reference.x * (1280.0 / 720.0) / (width / height);
            assert!((actual.x - expected_x).abs() < 1e-6);
        }
    }
    #[test]
    fn optical_zoom_preserves_default_framing_and_scales_projected_size() {
        let base = CameraSettings { zoom: 1.0 }.vertical_fov();
        assert!((base - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
        for zoom in [0.5, 1.0, 1.5, 2.0] {
            let fov = CameraSettings { zoom }.vertical_fov();
            assert!(((base / 2.0).tan() / (fov / 2.0).tan() - zoom).abs() < 1e-6);
        }
    }
}
