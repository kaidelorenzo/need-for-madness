//! Rendering state is disposable; it never feeds back into authoritative physics.
// Bevy system parameters must be passed by value. Model coordinates intentionally
// convert to f32 here; all simulation arithmetic stays in nfm-sim.
#![allow(clippy::needless_pass_by_value, clippy::cast_precision_loss)]
mod camera;
mod camera_shake;
pub(super) use camera::{CameraSettings, RaceCamera, follow_transform};
mod identity;
mod nameplates;
mod navigation;
mod power;
mod standings;
pub(super) use navigation::NavigationSettings;
mod effects;
mod network;
mod repair;
mod result;

use crate::race::{Mode, Race, RaceSystems, exit};
use bevy::prelude::*;
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology};
use bevy::{
    camera::{Exposure, Hdr},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
};
use camera_shake::ImpactShake;
use nfm_sim::{
    definition::CarPaint,
    race::{PlayerId, Track},
};
use std::fmt::Write as _;

const LEGACY_SCALE: f32 = 0.01;
// Painter-authored surfaces can differ by a few legacy coordinate units even
// when one is visibly intended to cover the other. Four world centimetres is
// enough to establish stable depth ordering without visibly floating markings.
const COPLANAR_LAYER_HEIGHT: f32 = 0.04;
const CAR_LIGHT_SURFACE_OFFSET: f32 = 0.01;
const OVERLAY_PLANE_TOLERANCE: f32 = 0.05;
const OVERLAP_SEPARATION_EPSILON: f32 = 0.0001;

fn scaled([x, y, z]: [i32; 3]) -> Vec3 {
    Vec3::new(x as f32, y as f32, z as f32) * LEGACY_SCALE
}

fn world_position(point: [i32; 3]) -> Vec3 {
    scaled(nfm_sim::world::position(point))
}

fn model_position(point: [i32; 3]) -> Vec3 {
    scaled(nfm_sim::world::model_position(point))
}

#[cfg(test)]
fn pose_rotation(pose: nfm_sim::world::WorldPose) -> Quat {
    Quat::from_rotation_y(pose.yaw.to_radians())
        * Quat::from_rotation_x(pose.pitch.to_radians())
        * Quat::from_rotation_z(pose.roll.to_radians())
}

pub(super) struct PresentationPlugin;
impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::input::ControllerInput>();
        app.init_resource::<CameraSettings>();
        app.init_resource::<camera::LookInput>();
        app.init_resource::<effects::EffectObserver>();
        app.init_resource::<network::DisplayOptions>();
        app.init_resource::<NavigationSettings>();
        app.add_systems(
            Update,
            (
                setup.run_if(resource_added::<Race>),
                sync_cars,
                nameplates::spawn.run_if(resource_added::<Race>),
                present,
                effects::emit,
                effects::animate,
                animate_finish_overlays,
                result::animate,
                camera::controls,
                camera::update,
                standings::update,
                power::update,
                network::toggle,
                hud,
                countdown_hud,
                exit,
            )
                .chain()
                .after(RaceSystems::Load)
                .run_if(resource_exists::<Race>),
        );
        app.add_systems(
            PostUpdate,
            (repair::animate, effects::sky::animate, follow_atmosphere)
                .run_if(any_with_component::<StageVisual>)
                .before(bevy::transform::TransformSystems::Propagate),
        );
        // World-to-screen projection must use this frame's window size. Bevy
        // updates camera projection in PostUpdate, after our camera motion.
        app.add_systems(
            PostUpdate,
            camera::scale_projection.before(bevy::camera::CameraUpdateSystems),
        );
        app.add_systems(
            PostUpdate,
            (navigation::update, nameplates::update)
                .after(bevy::camera::CameraUpdateSystems)
                .before(bevy::ui::UiSystems::Prepare)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                .run_if(resource_exists::<Race>),
        );
    }
}
#[derive(Component)]
pub(super) struct CarVisual(PlayerId);
#[derive(Component)]
struct FinishOverlay {
    checkpoint: usize,
}
#[derive(Component)]
pub(super) struct WheelVisual {
    car: PlayerId,
    steering: bool,
    radius: f32,
    roll: f32,
}
#[derive(Component)]
pub(super) struct CarSurface;
#[derive(Component)]
pub(super) struct VisualModel {
    polygons: std::sync::Arc<[nfm_sim::model::Polygon]>,
    meshes: [Option<Handle<Mesh>>; ModelSurface::COUNT],
    damage: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModelSurface {
    Opaque,
    Glass,
    FrontLight,
    RearLight,
}
impl ModelSurface {
    const ALL: [Self; 4] = [Self::Opaque, Self::Glass, Self::FrontLight, Self::RearLight];
    const COUNT: usize = Self::ALL.len();

    fn includes(self, polygon: &nfm_sim::model::Polygon) -> bool {
        use nfm_sim::model::{LightChannel, PolygonMaterial};
        match self {
            Self::Glass => polygon.material == PolygonMaterial::Glass,
            Self::FrontLight => {
                polygon.material != PolygonMaterial::Glass && polygon.light == LightChannel::Front
            }
            Self::RearLight => {
                polygon.material != PolygonMaterial::Glass && polygon.light == LightChannel::Rear
            }
            Self::Opaque => {
                polygon.material != PolygonMaterial::Glass && polygon.light == LightChannel::None
            }
        }
    }
}
fn has_surface(polygons: &[nfm_sim::model::Polygon], surface: ModelSurface) -> bool {
    has_renderable_polygon(polygons, |polygon| surface.includes(polygon))
}
#[derive(Component)]
pub(super) struct RaceHud;
/// Additional UI roots hidden by the minimum-window-size policy.
#[derive(Component)]
pub(super) struct AuxiliaryHud;
#[derive(Component)]
pub(super) struct CountdownHud;
#[derive(Component)]
struct AtmosphereAnchor;

pub(super) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    track: Res<Track>,
    race: Res<Race>,
) {
    spawn_world(&mut commands, &mut meshes, &mut materials, &track);
    spawn_camera(&mut commands, &track);
    effects::prepare(&mut commands, &mut meshes, &mut materials, &race.definition);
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
    commands.spawn((
        Text::new(""),
        CountdownHud,
        TextFont {
            font_size: bevy::text::FontSize::Px(96.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.82, 0.2)),
        TextLayout::justify(Justify::Center),
        TextShadow {
            offset: Vec2::splat(4.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.8),
        },
        Node {
            position_type: PositionType::Absolute,
            top: percent(30),
            width: percent(100),
            ..default()
        },
    ));
    navigation::spawn(&mut commands);
    power::spawn(&mut commands);
    result::prepare(&mut commands);
}

#[derive(Component)]
struct StageVisual;

/// Perimeter and decorative scenery omitted from the high menu overview.
/// Java also hides decorative objects for `trk == 1`:
/// <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1333>.
/// Omitting mountains and generated perimeter artwork is a presentation choice.
#[derive(Component)]
pub(super) struct OverviewScenery;

/// One disposable hierarchy shared by race presentation and menu previews.
pub(super) fn spawn_world(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) -> Entity {
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    commands.insert_resource(ClearColor(Color::srgb_u8(sky[0], sky[1], sky[2])));
    commands
        .spawn((
            StageVisual,
            Name::new("Stage"),
            Transform::default(),
            Visibility::default(),
        ))
        .with_children(|children| {
            spawn_clouds(children, meshes, materials, track);
            effects::sky::spawn(children, meshes, materials, track);
            spawn_track(children, meshes, materials, track);
            spawn_mountains(children, meshes, materials, track);
            repair::spawn(children, meshes, materials, track);
            children.spawn((
                DirectionalLight {
                    illuminance: 12000.0,
                    shadow_maps_enabled: true,
                    ..default()
                },
                Transform::from_xyz(-40.0, 80.0, 30.0).looking_at(Vec3::ZERO, Vec3::Y),
            ));
        })
        .id()
}

pub(super) fn spawn_camera(commands: &mut Commands, track: &Track) -> Entity {
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    commands
        .spawn((
            Camera3d::default(),
            // Keep scene lighting in a floating-point target until the display transform.
            Hdr,
            Tonemapping::AgX,
            Exposure::OVERCAST,
            DebandDither::Enabled,
            // Sky-tinted fill keeps shadow detail visible at the outdoor exposure.
            AmbientLight {
                color: Color::srgb_u8(sky[0], sky[1], sky[2]),
                brightness: 3000.0,
                ..default()
            },
            stage_fog(track),
            RaceCamera::default(),
            bevy::audio::SpatialListener::new(0.4),
            ImpactShake::default(),
            Transform::from_xyz(-3.0, 6.0, -12.0).looking_at(Vec3::ZERO, Vec3::Y),
        ))
        .id()
}

fn spawn_clouds(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    let coverage = usize::from(track.atmosphere.cloud_coverage);
    if coverage == 0 {
        return;
    }
    let mesh = meshes.add(Sphere::new(1.0));
    let [r, g, b] =
        nfm_sim::scenery::snapped_color(track.atmosphere.clouds, track.scenery.color_snap);
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba_u8(r, g, b, 90 + track.atmosphere.cloud_coverage * 10),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    // Java renders the cloud layer after converting world coordinates by 1/20.
    // Convert that authored height into the modern 1/100 world scale rather
    // than placing the clouds near the road (the equivalent factor is 5).
    let height = (-track.atmosphere.cloud_height as f32 * LEGACY_SCALE * 5.0).max(30.0);
    commands
        .spawn((
            AtmosphereAnchor,
            Transform::from_xyz(0.0, height, 0.0),
            Visibility::default(),
        ))
        .with_children(|sky| {
            for index in 0..(8 + coverage * 3) {
                let angle = index as f32 * 2.399_963_1;
                let radius = 25.0 + (index % 5) as f32 * 8.0;
                let scale = 7.0 + (index % 4) as f32 * 2.0;
                sky.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    bevy::light::NotShadowCaster,
                    Transform::from_xyz(
                        angle.cos() * radius,
                        (index % 3) as f32,
                        angle.sin() * radius,
                    )
                    .with_scale(Vec3::new(scale * 1.8, 0.8, scale)),
                ));
            }
        });
}

fn follow_atmosphere(
    camera: Query<&Transform, (With<RaceCamera>, Without<AtmosphereAnchor>)>,
    mut skies: Query<&mut Transform, (With<AtmosphereAnchor>, Without<RaceCamera>)>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    for mut sky in &mut skies {
        sky.translation.x = camera.translation.x;
        sky.translation.z = camera.translation.z;
    }
}

pub(super) fn stage_fog(track: &Track) -> bevy::pbr::DistanceFog {
    // `fadfrom(n)` creates Java fade bands at n, 1.5n, ... 4n.  Use the
    // authored first band for the start and the last band for the end, so the
    // modern fog covers the same spatial range instead of ending after only
    // twice the first band.
    let first_band = (track.atmosphere.fade_from as f32 * LEGACY_SCALE).max(10.0);
    let end = (first_band * 4.0).max(80.0);
    let density = f32::from(track.atmosphere.density);
    let start = first_band * (0.78 - density * 0.035).clamp(0.3, 0.78);
    let fog = nfm_sim::scenery::snapped_color(track.atmosphere.fog, track.scenery.color_snap);
    bevy::pbr::DistanceFog {
        color: Color::srgba_u8(fog[0], fog[1], fog[2], 235),
        directional_light_color: Color::srgba(1.0, 0.92, 0.78, 0.35),
        directional_light_exponent: 24.0,
        falloff: bevy::pbr::FogFalloff::Linear { start, end },
    }
}
fn spawn_track(
    commands: &mut ChildSpawnerCommands,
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
        Transform::from_xyz(-40.0, -0.5, -80.0).with_scale(Vec3::new(800.0, 1.0, 800.0)),
    ));
    for (x, z, w, l) in [
        (0.0, -80.0, 16.0, 180.0),
        (-80.0, -80.0, 16.0, 180.0),
        (-40.0, -160.0, 80.0, 16.0),
        (-40.0, 0.0, 80.0, 16.0),
    ] {
        commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(road.clone()),
            Transform::from_xyz(x, 0.01, z).with_scale(Vec3::new(w, 0.02, l)),
        ));
    }
    for k in 0..36_u16 {
        let z = 7.5 - f32::from(k) * 5.0;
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
        Transform::from_xyz(0.0, 4.5, -80.0)
            .with_rotation(Quat::from_rotation_x(ramp_angle))
            .with_scale(Vec3::new(20.0, 0.25, 30.0)),
    ));
    for cp in &track.checkpoints {
        let center = world_position([cp.x, 250, cp.z]);
        let rotated = matches!(cp.axis, nfm_sim::race::Axis::X);
        let axis = if rotated { Vec3::Z } else { Vec3::X };
        for side in [-1.0, 1.0] {
            commands.spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(paint.clone()),
                bevy::light::NotShadowCaster,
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
            MeshMaterial3d(paint.clone()),
            bevy::light::NotShadowCaster,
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
            spawn_car(
                &mut commands,
                &mut meshes,
                &mut materials,
                car,
                &race.definition.cars()[usize::from(car.id.0)],
                race.definition.paint(car.id),
            );
        }
    }
}
pub(super) fn spawn_car(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    snapshot: &nfm_sim::race::CarSnapshot,
    definition: &nfm_sim::car::CarDefinition,
    paint: CarPaint,
) -> Entity {
    let rims = definition.model().rim_style();
    let semantics = definition.model().semantics();
    let maximum_damage = definition.maximum_damage();
    let surface_materials = car_surface_materials(materials);
    let tire = materials.add(Color::srgb(0.035, 0.035, 0.035));
    let rim = materials.add(rim_material(rims.color));
    let polygons = snapshot.body.polygons.clone();
    let damage = snapshot.physics.damage_magnitude();
    let wear = damage_fraction(damage, maximum_damage);
    let surface_meshes = car_surface_meshes(meshes, &polygons, Some(paint), wear);
    commands
        .spawn((
            CarVisual(snapshot.id),
            VisualModel {
                polygons,
                meshes: surface_meshes.clone(),
                damage,
            },
            Transform::from_translation(position(snapshot)).with_rotation(rotation(snapshot)),
            Visibility::default(),
        ))
        .with_children(|car| {
            spawn_car_surfaces(
                car,
                surface_meshes,
                surface_materials,
                semantics.casts_shadow,
            );
            for wheel in snapshot.wheels.iter() {
                let radius = (wheel.height as f32 * 1.3 / 100.0).max(0.01);
                let width = (wheel.width.abs() as f32 * 0.8 / 100.0).max(0.01);
                let rim_radius =
                    (rims.radius as f32 * LEGACY_SCALE).clamp(radius * 0.35, radius * 0.86);
                let dish = (rims.depth as f32 / 160.0).clamp(-1.0, 1.0);
                let face_width = (width * (0.3 + dish.abs() * 0.7)).max(0.005);
                let cap_radius = rim_radius * (0.22 - dish * 0.05);
                let mesh = meshes.add(Cylinder::new(radius, width));
                let hub = meshes.add(Cylinder::new(rim_radius, face_width));
                let cap = meshes.add(Cylinder::new(cap_radius, width * 1.09));
                let spoke = meshes.add(Cuboid::new(
                    rim_radius * 1.55,
                    width * 1.06,
                    rim_radius * 0.14,
                ));
                let mut wheel_entity = car.spawn((
                    WheelVisual {
                        car: snapshot.id,
                        steering: wheel.steering,
                        radius,
                        roll: 0.0,
                    },
                    Mesh3d(mesh),
                    MeshMaterial3d(tire.clone()),
                    Transform::from_translation(model_position(wheel.center))
                        .with_rotation(wheel_rotation(0.0, 0.0, wheel.steering)),
                ));
                if !semantics.casts_shadow {
                    wheel_entity.insert(bevy::light::NotShadowCaster);
                }
                wheel_entity.with_children(|assembly| {
                    let mut hub_entity =
                        assembly.spawn((Mesh3d(hub), MeshMaterial3d(tire.clone())));
                    if !semantics.casts_shadow {
                        hub_entity.insert(bevy::light::NotShadowCaster);
                    }
                    for angle in [
                        0.0,
                        std::f32::consts::FRAC_PI_3,
                        2.0 * std::f32::consts::FRAC_PI_3,
                    ] {
                        let mut spoke_entity = assembly.spawn((
                            Mesh3d(spoke.clone()),
                            MeshMaterial3d(rim.clone()),
                            Transform::from_rotation(Quat::from_rotation_y(angle)),
                        ));
                        if !semantics.casts_shadow {
                            spoke_entity.insert(bevy::light::NotShadowCaster);
                        }
                    }
                    let mut cap_entity = assembly.spawn((Mesh3d(cap), MeshMaterial3d(rim.clone())));
                    if !semantics.casts_shadow {
                        cap_entity.insert(bevy::light::NotShadowCaster);
                    }
                });
            }
        })
        .id()
}

fn spawn_car_surfaces(
    car: &mut ChildSpawnerCommands,
    surface_meshes: [Option<Handle<Mesh>>; ModelSurface::COUNT],
    surface_materials: [Handle<StandardMaterial>; ModelSurface::COUNT],
    casts_shadow: bool,
) {
    for ((mesh, material), surface) in surface_meshes
        .into_iter()
        .zip(surface_materials)
        .zip(ModelSurface::ALL)
    {
        let Some(mesh) = mesh else {
            continue;
        };
        let mut surface_entity = car.spawn((
            CarSurface,
            Visibility::Inherited,
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Name::new(format!("{surface:?}")),
        ));
        if !casts_shadow || matches!(surface, ModelSurface::FrontLight | ModelSurface::RearLight) {
            surface_entity.insert(bevy::light::NotShadowCaster);
        }
    }
}

fn car_surface_meshes(
    meshes: &mut Assets<Mesh>,
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    wear: f32,
) -> [Option<Handle<Mesh>>; ModelSurface::COUNT] {
    ModelSurface::ALL.map(|surface| {
        has_surface(polygons, surface).then(|| meshes.add(car_mesh(polygons, paint, surface, wear)))
    })
}

fn car_surface_materials(
    materials: &mut Assets<StandardMaterial>,
) -> [Handle<StandardMaterial>; ModelSurface::COUNT] {
    [
        materials.add(car_material()),
        materials.add(glass_material()),
        materials.add(light_material(nfm_sim::model::LightChannel::Front)),
        materials.add(light_material(nfm_sim::model::LightChannel::Rear)),
    ]
}

fn car_material() -> StandardMaterial {
    StandardMaterial {
        // Original paint is already encoded per vertex. A whole-material tint
        // corrupts secondary paint and glass instead of selecting a car color.
        base_color: Color::WHITE,
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

fn track_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        cull_mode: None,
        double_sided: true,
        perceptual_roughness: 0.9,
        ..default()
    }
}

fn checkpoint_art_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        cull_mode: Some(bevy::render::render_resource::Face::Back),
        perceptual_roughness: 0.9,
        ..default()
    }
}

fn rim_material(color: [u8; 3]) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb_u8(color[0], color[1], color[2]),
        metallic: 0.75,
        perceptual_roughness: 0.28,
        ..default()
    }
}

fn glass_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        alpha_mode: AlphaMode::Blend,
        metallic: 0.1,
        perceptual_roughness: 0.12,
        reflectance: 0.75,
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

fn light_material(channel: nfm_sim::model::LightChannel) -> StandardMaterial {
    use bevy::color::LinearRgba;
    let emissive = match channel {
        nfm_sim::model::LightChannel::Rear => LinearRgba::rgb(4.0, 0.08, 0.04),
        _ => LinearRgba::rgb(4.0, 3.6, 2.8),
    };
    StandardMaterial {
        base_color: Color::WHITE,
        emissive,
        // Light polygons receive a real outward mesh offset; avoid screen-space
        // depth bias, which can pull their color through neighboring body faces.
        unlit: true,
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

fn position(car: &nfm_sim::race::CarSnapshot) -> Vec3 {
    Vec3::from_array(car.continuous_world_position()) * LEGACY_SCALE
}
fn interpolated_position(
    previous: &nfm_sim::race::CarSnapshot,
    current: &nfm_sim::race::CarSnapshot,
    alpha: f32,
) -> Vec3 {
    position(previous).lerp(position(current), alpha)
}
fn rotation(car: &nfm_sim::race::CarSnapshot) -> Quat {
    let [yaw, pitch, roll] = car.continuous_world_angles();
    Quat::from_rotation_y(yaw.to_radians())
        * Quat::from_rotation_x(pitch.to_radians())
        * Quat::from_rotation_z(roll.to_radians())
}
pub(super) fn present(
    race: Res<Race>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut cars: Query<(&CarVisual, &mut Transform, &mut VisualModel), Without<WheelVisual>>,
    mut wheels: Query<(&mut WheelVisual, &mut Transform), Without<CarVisual>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: Query<(&Mesh3d, &mut Visibility), With<CarSurface>>,
) {
    for (visual, mut transform, mut model) in &mut cars {
        let id = usize::from(visual.0.0);
        let Some(new) = race.current.cars.get(id) else {
            continue;
        };
        let old = race.previous.cars.get(id).unwrap_or(new);
        let alpha = fixed.overstep_fraction();
        transform.translation = interpolated_position(old, new, alpha);
        transform.rotation = rotation(old).slerp(rotation(new), alpha);
        let maximum_damage = race.definition.cars()[id].maximum_damage();
        let damage = new.physics.damage_magnitude();
        if model.polygons != new.body.polygons || model.damage != damage {
            let wear = damage_fraction(damage, maximum_damage);
            for surface in ModelSurface::ALL {
                if let Some(handle) = &model.meshes[surface as usize]
                    && let Some(mut asset) = meshes.get_mut(handle)
                {
                    let replacement = car_mesh(
                        &new.body.polygons,
                        Some(race.definition.paint(visual.0)),
                        surface,
                        wear,
                    );
                    let visible = replacement.count_vertices() > 0;
                    for (mesh, mut visibility) in &mut surfaces {
                        if mesh.0 == *handle {
                            visibility.set_if_neq(if visible {
                                Visibility::Inherited
                            } else {
                                Visibility::Hidden
                            });
                        }
                    }
                    // Damage can collapse every triangle in a material group.
                    // Keep its allocation while hidden so repair can restore it;
                    // never send a zero-vertex replacement to the GPU allocator.
                    if visible {
                        *asset = replacement;
                    }
                }
            }
            model.polygons.clone_from(&new.body.polygons);
            model.damage = damage;
        }
    }
    for (mut wheel, mut transform) in &mut wheels {
        let id = usize::from(wheel.car.0);
        let Some(new) = race.current.cars.get(id) else {
            continue;
        };
        let old = race.previous.cars.get(id).unwrap_or(new);
        let alpha = fixed.overstep_fraction();
        let steering = old.body.wxz + (new.body.wxz - old.body.wxz) * alpha;
        let speed = old.physics.speed + (new.physics.speed - old.physics.speed) * alpha;
        let distance =
            speed * LEGACY_SCALE * nfm_sim::race::LEGACY_UPDATES_PER_SECOND * time.delta_secs();
        wheel.roll = (wheel.roll - distance / wheel.radius).rem_euclid(std::f32::consts::TAU);
        transform.rotation = wheel_rotation(steering, wheel.roll, wheel.steering);
    }
}

fn wheel_rotation(steering_degrees: f32, roll_radians: f32, steering: bool) -> Quat {
    let steering = if steering {
        Quat::from_rotation_y(steering_degrees.to_radians())
    } else {
        Quat::IDENTITY
    };
    steering
        * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        * Quat::from_rotation_y(roll_radians)
}
fn hud(
    race: Res<Race>,
    track: Res<Track>,
    restart: Res<crate::input::RestartRequest>,
    network: Res<network::DisplayOptions>,
    camera: Res<CameraSettings>,
    controller: Res<crate::input::ControllerInput>,
    mut text: Query<&mut Text, With<RaceHud>>,
) {
    let player = race.mode.player().unwrap_or(0);
    let viewed = race.viewed_player(camera.spectated_player);
    let car = &race.current.cars[viewed];
    let mut status = if let Some(error) = &race.error {
        format!("Connection stopped: {error}")
    } else if !matches!(race.mode, Mode::Offline(_)) {
        if race.mode.ready() {
            race.definition
                .label(race.current.cars[player].id)
                .to_owned()
        } else {
            "Waiting for all drivers...".into()
        }
    } else {
        "Local race".into()
    };
    if let Some(diagnostics) = race.mode.diagnostics() {
        status.push('\n');
        status.push_str(&network::status(&diagnostics, network.details));
    }
    if viewed != player {
        let _ = write!(
            status,
            "\nSpectating: {}",
            race.definition.label(race.current.cars[viewed].id)
        );
    }
    let result = race
        .mode
        .session()
        .and_then(|session| session.official_snapshot())
        .unwrap_or(&race.current);
    let votes = result.race.restart.votes.len();
    if votes > 0 || restart.0 == Some(race.current.race.restart.round) {
        let _ = write!(
            status,
            "\nRestart: {votes}/{} agreed{}",
            race.definition.humans().get(),
            if restart.0.is_some() {
                " - requested"
            } else {
                " - press R to agree"
            }
        );
    }
    let line = if car.physics.is_destroyed() || car.progress.finished_at.is_some() {
        String::new()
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
        .get(viewed)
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
    let selection = if race.local_wasted() {
        "Next car (cycles back to yours)"
    } else {
        "Navigation: route / nearest car / off"
    };
    let controls = if controller.connected {
        format!(
            "D-pad left/right | Steer    RT/LT | Accelerate / brake\nBottom | Handbrake / tricks    Top | Camera: {}\nView/Select | {selection}    Menu/Start | Restart\nLB/RB (hold) | Look left/right    Stick clicks | Music/effects mute\nEsc | Quit    F11 | Fullscreen",
            camera.label()
        )
    } else {
        format!(
            "WASD / arrows | Drive\nSpace | Handbrake / air stunts    Esc | Quit\nM | Mute music    N | Mute effects    F11 | Fullscreen\nR | Restart (all players agree)    F3 | Network details\nV | Camera: {}    Z / X (hold) | Look left / right\nTab | {selection}",
            camera.label()
        )
    };
    for mut text in &mut text {
        text.0 = format!(
            "{} | Position {rank}/{} | Damage {damage:02.0}%\n{line}\nSpeed {:03.0}    Power {:02.0}\n{status}\n\n{controls}",
            track.name,
            race.current.cars.len(),
            car.physics.speed.abs(),
            car.physics.power,
        );
    }
}

fn countdown_hud(
    race: Res<Race>,
    mut text: Query<&mut Text, (With<CountdownHud>, Without<RaceHud>)>,
) {
    let label = race.start_label().unwrap_or_default();
    for mut text in &mut text {
        text.0.clone_from(&label);
    }
}
fn painted_color(polygon: &nfm_sim::model::Polygon, paint: Option<CarPaint>) -> [u8; 3] {
    let Some(paint) = paint else {
        return polygon.color;
    };
    match polygon.paint {
        nfm_sim::model::PaintChannel::Fixed => polygon.color,
        nfm_sim::model::PaintChannel::Primary => paint.primary.unwrap_or(polygon.color),
        nfm_sim::model::PaintChannel::Secondary => paint.secondary.unwrap_or(polygon.color),
    }
}

fn damage_fraction(damage: i32, maximum: i32) -> f32 {
    damage as f32 / maximum.max(1) as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn weathered_color(color: [u8; 3], damage: f32) -> [u8; 3] {
    let wear = damage.clamp(0.0, 1.0);
    let gray =
        0.2126 * f32::from(color[0]) + 0.7152 * f32::from(color[1]) + 0.0722 * f32::from(color[2]);
    let desaturation = wear * 0.48;
    let brightness = 1.0 - wear * 0.58;
    color.map(|channel| {
        let mixed = f32::from(channel) * (1.0 - desaturation) + gray * desaturation;
        (mixed * brightness).round().clamp(0.0, 255.0) as u8
    })
}

fn car_mesh(
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    surface: ModelSurface,
    damage: f32,
) -> Mesh {
    let offsets = car_surface_offsets(polygons);
    polygon_mesh_selected(polygons, paint, Some(&offsets), damage, |polygon| {
        surface.includes(polygon)
    })
}

fn car_surface_offsets(polygons: &[nfm_sim::model::Polygon]) -> Vec<Vec3> {
    let center = model_center(polygons);
    polygons
        .iter()
        .map(|polygon| {
            if polygon.light == nfm_sim::model::LightChannel::None {
                Vec3::ZERO
            } else {
                outward_polygon_normal(polygon, center).unwrap_or(Vec3::ZERO)
                    * CAR_LIGHT_SURFACE_OFFSET
            }
        })
        .collect()
}

#[cfg(test)]
fn polygon_mesh(
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    polygon_offsets: Option<&[Vec3]>,
) -> Mesh {
    polygon_mesh_selected(polygons, paint, polygon_offsets, 0.0, |_| true)
}

fn polygon_mesh_selected(
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    polygon_offsets: Option<&[Vec3]>,
    damage: f32,
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> Mesh {
    polygon_mesh_selected_with_options(
        polygons,
        PolygonMeshOptions {
            paint,
            polygon_offsets,
            damage,
            ..Default::default()
        },
        include,
    )
}

#[derive(Default)]
struct PolygonMeshOptions<'a> {
    paint: Option<CarPaint>,
    polygon_offsets: Option<&'a [Vec3]>,
    damage: f32,
    ground_shadow_color: Option<[u8; 3]>,
    front_direction: Option<Vec3>,
}

fn polygon_mesh_selected_with_options(
    polygons: &[nfm_sim::model::Polygon],
    options: PolygonMeshOptions<'_>,
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> Mesh {
    debug_assert!(
        options
            .polygon_offsets
            .is_none_or(|offsets| offsets.len() == polygons.len())
    );
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for (index, polygon) in polygons.iter().enumerate() {
        if !include(polygon) {
            continue;
        }
        let polygon_offset = options
            .polygon_offsets
            .map_or(Vec3::ZERO, |offsets| offsets[index]);
        let authored = if polygon.material == nfm_sim::model::PolygonMaterial::GroundShadow {
            options.ground_shadow_color.unwrap_or(polygon.color)
        } else {
            painted_color(polygon, options.paint)
        };
        let color = if polygon.material == nfm_sim::model::PolygonMaterial::Glass {
            let color = weathered_color(authored, options.damage * 0.65);
            Color::srgba_u8(color[0], color[1], color[2], 110)
        } else {
            let color = if polygon.light == nfm_sim::model::LightChannel::None {
                weathered_color(authored, options.damage)
            } else {
                authored
            };
            Color::srgb_u8(color[0], color[1], color[2])
        }
        .to_linear()
        .to_f32_array();
        for mut triangle in triangulate_polygon(polygon) {
            if let Some(front) = options.front_direction {
                let a = model_position(polygon.vertices[triangle[0]]);
                let b = model_position(polygon.vertices[triangle[1]]);
                let c = model_position(polygon.vertices[triangle[2]]);
                if (b - a).cross(c - a).dot(front) < 0.0 {
                    triangle.swap(1, 2);
                }
            }
            for index in triangle {
                let v = polygon.vertices[index];
                positions.push((model_position(v) + polygon_offset).to_array());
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

fn triangulate_polygon(polygon: &nfm_sim::model::Polygon) -> Vec<[usize; 3]> {
    let Some(normal) = polygon_normal(polygon) else {
        return Vec::new();
    };
    let absolute = normal.abs();
    let dominant_axis = if absolute.x >= absolute.y && absolute.x >= absolute.z {
        0
    } else if absolute.y >= absolute.z {
        1
    } else {
        2
    };
    let points = polygon
        .vertices
        .iter()
        .map(|vertex| {
            let point = model_position(*vertex);
            match dominant_axis {
                0 => Vec2::new(point.y, point.z),
                1 => Vec2::new(point.x, point.z),
                _ => Vec2::new(point.x, point.y),
            }
        })
        .collect::<Vec<_>>();
    let signed_area = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum::<f32>();
    let orientation = signed_area.signum();
    if orientation == 0.0 {
        return Vec::new();
    }

    let cross = |a: Vec2, b: Vec2, c: Vec2| (b - a).perp_dot(c - a);
    let mut remaining = (0..points.len()).collect::<Vec<_>>();
    let mut triangles = Vec::with_capacity(points.len().saturating_sub(2));
    while remaining.len() > 3 {
        let mut ear = None;
        for cursor in 0..remaining.len() {
            let previous = remaining[(cursor + remaining.len() - 1) % remaining.len()];
            let current = remaining[cursor];
            let next = remaining[(cursor + 1) % remaining.len()];
            let a = points[previous];
            let b = points[current];
            let c = points[next];
            if orientation * cross(a, b, c) <= f32::EPSILON {
                continue;
            }
            let contains_vertex = remaining.iter().copied().any(|candidate| {
                if candidate == previous || candidate == current || candidate == next {
                    return false;
                }
                let point = points[candidate];
                orientation * cross(a, b, point) > f32::EPSILON
                    && orientation * cross(b, c, point) > f32::EPSILON
                    && orientation * cross(c, a, point) > f32::EPSILON
            });
            if !contains_vertex {
                ear = Some((cursor, [previous, current, next]));
                break;
            }
        }
        let Some((cursor, triangle)) = ear else {
            let redundant = (0..remaining.len()).find(|&cursor| {
                let previous = remaining[(cursor + remaining.len() - 1) % remaining.len()];
                let current = remaining[cursor];
                let next = remaining[(cursor + 1) % remaining.len()];
                let duplicate = points[current].distance_squared(points[previous]) <= f32::EPSILON
                    || points[current].distance_squared(points[next]) <= f32::EPSILON;
                duplicate
                    || cross(points[previous], points[current], points[next]).abs() <= f32::EPSILON
            });
            let Some(cursor) = redundant else {
                // Self-intersecting source polygon: omit it instead of creating
                // fan triangles outside its authored boundary.
                return Vec::new();
            };
            remaining.remove(cursor);
            continue;
        };
        triangles.push(triangle);
        remaining.remove(cursor);
    }
    if let [a, b, c] = remaining.as_slice()
        && cross(points[*a], points[*b], points[*c]).abs() > f32::EPSILON
    {
        triangles.push([*a, *b, *c]);
    }
    triangles
}

fn has_renderable_polygon(
    polygons: &[nfm_sim::model::Polygon],
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> bool {
    polygons
        .iter()
        .any(|polygon| include(polygon) && !triangulate_polygon(polygon).is_empty())
}

fn stage_polygon_mesh_selected(
    polygons: &[nfm_sim::model::Polygon],
    polygon_offsets: Option<&[Vec3]>,
    ground_shadow_color: [u8; 3],
    front_direction: Option<Vec3>,
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> Mesh {
    polygon_mesh_selected_with_options(
        polygons,
        PolygonMeshOptions {
            polygon_offsets,
            ground_shadow_color: Some(ground_shadow_color),
            front_direction,
            ..Default::default()
        },
        include,
    )
}

fn polygon_normal(polygon: &nfm_sim::model::Polygon) -> Option<Vec3> {
    let origin = model_position(*polygon.vertices.first()?);
    for index in 1..polygon.vertices.len().saturating_sub(1) {
        let first = model_position(polygon.vertices[index]) - origin;
        let second = model_position(polygon.vertices[index + 1]) - origin;
        let normal = first.cross(second);
        if normal.length_squared() > f32::EPSILON {
            return Some(normal.normalize());
        }
    }
    None
}

fn separated_on_axis(a: &nfm_sim::model::Polygon, b: &nfm_sim::model::Polygon, axis: Vec3) -> bool {
    let project = |polygon: &nfm_sim::model::Polygon| {
        polygon
            .vertices
            .iter()
            .map(|vertex| model_position(*vertex).dot(axis))
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), value| {
                (min.min(value), max.max(value))
            })
    };
    let (a_min, a_max) = project(a);
    let (b_min, b_max) = project(b);
    a_max <= b_min + OVERLAP_SEPARATION_EPSILON || b_max <= a_min + OVERLAP_SEPARATION_EPSILON
}

fn coplanar_overlaps(a: &nfm_sim::model::Polygon, b: &nfm_sim::model::Polygon) -> bool {
    let (Some(a_normal), Some(b_normal)) = (polygon_normal(a), polygon_normal(b)) else {
        return false;
    };
    if a_normal.dot(b_normal).abs() < 1.0 - OVERLAY_PLANE_TOLERANCE {
        return false;
    }
    let near_plane =
        |plane: &nfm_sim::model::Polygon, normal: Vec3, candidate: &nfm_sim::model::Polygon| {
            let Some(&origin) = plane.vertices.first() else {
                return false;
            };
            let origin = model_position(origin);
            candidate.vertices.iter().all(|vertex| {
                (model_position(*vertex) - origin).dot(normal).abs() <= OVERLAY_PLANE_TOLERANCE
            })
        };
    if !near_plane(a, a_normal, b) && !near_plane(b, b_normal, a) {
        return false;
    }
    for polygon in [a, b] {
        for index in 0..polygon.vertices.len() {
            let start = model_position(polygon.vertices[index]);
            let end = model_position(polygon.vertices[(index + 1) % polygon.vertices.len()]);
            let axis = a_normal.cross(end - start);
            if axis.length_squared() > f32::EPSILON && separated_on_axis(a, b, axis.normalize()) {
                return false;
            }
        }
    }
    true
}

fn coplanar_layers(polygons: &[nfm_sim::model::Polygon]) -> Vec<u16> {
    let mut layers = vec![0_u16; polygons.len()];
    for index in 0..polygons.len() {
        layers[index] = (0..index)
            .filter(|previous| coplanar_overlaps(&polygons[index], &polygons[*previous]))
            .map(|previous| layers[previous] + 1)
            .max()
            .unwrap_or(0);
    }
    layers
}

fn polygon_center(polygon: &nfm_sim::model::Polygon) -> Vec3 {
    polygon
        .vertices
        .iter()
        .map(|vertex| model_position(*vertex))
        .sum::<Vec3>()
        / polygon.vertices.len().max(1) as f32
}

fn model_center(polygons: &[nfm_sim::model::Polygon]) -> Vec3 {
    polygons.iter().map(polygon_center).sum::<Vec3>() / polygons.len().max(1) as f32
}

fn outward_polygon_normal(polygon: &nfm_sim::model::Polygon, model_center: Vec3) -> Option<Vec3> {
    let mut normal = polygon_normal(polygon)?;
    let outward = polygon_center(polygon) - model_center;
    // A folded ramp can cross its model center, so centroid-based orientation
    // sends markings on its far half beneath the road. Authored road layers
    // always belong on the driveable/upward side.
    let orientation = if polygon.surface.road && normal.y.abs() > f32::EPSILON {
        normal.y
    } else {
        normal.dot(outward)
    };
    if orientation < 0.0 {
        normal = -normal;
    } else if orientation.abs() <= f32::EPSILON {
        let absolute = normal.abs();
        let component = if absolute.x >= absolute.y && absolute.x >= absolute.z {
            normal.x
        } else if absolute.y >= absolute.z {
            normal.y
        } else {
            normal.z
        };
        if component < 0.0 {
            normal = -normal;
        }
    }
    Some(normal)
}

fn coplanar_offsets(polygons: &[nfm_sim::model::Polygon]) -> Vec<Vec3> {
    let model_center = model_center(polygons);
    coplanar_layers(polygons)
        .into_iter()
        .zip(polygons)
        .map(|(layer, polygon)| {
            let Some(normal) = outward_polygon_normal(polygon, model_center) else {
                return Vec3::ZERO;
            };
            normal * f32::from(layer) * COPLANAR_LAYER_HEIGHT
        })
        .collect()
}

struct GroundFootprint {
    elevation: f32,
    triangles: Vec<[Vec2; 3]>,
    min: Vec2,
    max: Vec2,
    area: f32,
    layer: u16,
}

fn ground_footprints_overlap(a: &GroundFootprint, b: &GroundFootprint) -> bool {
    if (a.elevation - b.elevation).abs() > OVERLAY_PLANE_TOLERANCE {
        return false;
    }
    if a.max.x <= b.min.x + OVERLAP_SEPARATION_EPSILON
        || b.max.x <= a.min.x + OVERLAP_SEPARATION_EPSILON
        || a.max.y <= b.min.y + OVERLAP_SEPARATION_EPSILON
        || b.max.y <= a.min.y + OVERLAP_SEPARATION_EPSILON
    {
        return false;
    }
    let triangles_overlap = |a: &[Vec2; 3], b: &[Vec2; 3]| {
        let separated = |axis: Vec2| {
            let project = |points: &[Vec2; 3]| {
                points
                    .iter()
                    .map(|point| point.dot(axis))
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), value| {
                        (min.min(value), max.max(value))
                    })
            };
            let (a_min, a_max) = project(a);
            let (b_min, b_max) = project(b);
            a_max <= b_min + OVERLAP_SEPARATION_EPSILON
                || b_max <= a_min + OVERLAP_SEPARATION_EPSILON
        };
        for triangle in [a, b] {
            for index in 0..triangle.len() {
                let edge = triangle[(index + 1) % triangle.len()] - triangle[index];
                if edge.length_squared() > f32::EPSILON
                    && separated(Vec2::new(-edge.y, edge.x).normalize())
                {
                    return false;
                }
            }
        }
        true
    };
    a.triangles.iter().any(|a_triangle| {
        b.triangles
            .iter()
            .any(|b_triangle| triangles_overlap(a_triangle, b_triangle))
    })
}

fn stage_polygon_footprint(
    polygon: &nfm_sim::model::Polygon,
    position: Vec3,
    rotation: Quat,
    layer: u16,
) -> GroundFootprint {
    let vertices = polygon
        .vertices
        .iter()
        .map(|vertex| position + rotation * model_position(*vertex))
        .collect::<Vec<_>>();
    let elevation = vertices.first().map_or(position.y, |vertex| vertex.y);
    let points = vertices
        .iter()
        .map(|vertex| Vec2::new(vertex.x, vertex.z))
        .collect::<Vec<_>>();
    let (min, max) = points.iter().fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(min, max), point| (min.min(*point), max.max(*point)),
    );
    let triangles = triangulate_polygon(polygon)
        .into_iter()
        .map(|indices| indices.map(|index| points[index]))
        .collect::<Vec<_>>();
    let area = triangles
        .iter()
        .map(|[a, b, c]| (*b - *a).perp_dot(*c - *a).abs() * 0.5)
        .sum();
    GroundFootprint {
        elevation,
        triangles,
        min,
        max,
        area,
        layer,
    }
}

fn stage_ground_offsets(track: &Track) -> Vec<Vec<Vec3>> {
    let mut offsets = track
        .objects
        .iter()
        .map(|object| coplanar_offsets(object.model.polygons()))
        .collect::<Vec<_>>();
    let mut ordered = Vec::new();
    for (object_index, object) in track.objects.iter().enumerate() {
        let polygons = object.model.polygons();
        let local_layers = coplanar_layers(polygons);
        let position = world_position(object.position);
        let rotation = Quat::from_rotation_y((object.yaw as f32).to_radians());
        let checkpoint = placed_checkpoint_index(track, object).is_some();
        for (polygon_index, polygon) in polygons.iter().enumerate() {
            if !is_stage_ground_polygon(polygon) {
                continue;
            }
            let overlay =
                checkpoint || polygon.material == nfm_sim::model::PolygonMaterial::GroundShadow;
            ordered.push((
                overlay,
                object_index,
                polygon_index,
                stage_polygon_footprint(polygon, position, rotation, local_layers[polygon_index]),
            ));
        }
    }
    // A checkpoint can straddle several separately authored road objects, some
    // of which contain tiny horizontal edge caps. Declared checkpoint and
    // ground-shadow artwork therefore follows every supporting surface. Area
    // and source order resolve overlaps within those semantic classes.
    ordered.sort_by(
        |(a_shadow, a_object, a_polygon, a), (b_shadow, b_object, b_polygon, b)| {
            a_shadow
                .cmp(b_shadow)
                .then_with(|| b.area.total_cmp(&a.area))
                .then_with(|| a_object.cmp(b_object))
                .then_with(|| a_polygon.cmp(b_polygon))
        },
    );
    let mut previous = Vec::<GroundFootprint>::new();
    for (_, object_index, polygon_index, mut footprint) in ordered {
        footprint.layer = previous
            .iter()
            .filter(|prior| ground_footprints_overlap(&footprint, prior))
            .map(|prior| prior.layer.saturating_add(1))
            .max()
            .unwrap_or(footprint.layer)
            .max(footprint.layer);
        offsets[object_index][polygon_index] =
            Vec3::Y * f32::from(footprint.layer) * COPLANAR_LAYER_HEIGHT;
        previous.push(footprint);
    }
    offsets
}

#[cfg(test)]
fn track_mesh(polygons: &[nfm_sim::model::Polygon]) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    polygon_mesh(polygons, None, Some(&offsets))
}

fn is_finish_overlay(polygon: &nfm_sim::model::Polygon) -> bool {
    // checkpoint.rad's `// finish:` section uses this authored shading class.
    // It is metadata in the original painter stream, not a separate model.
    polygon.surface.legacy_shading == -13
}

fn is_checkpoint_art(polygon: &nfm_sim::model::Polygon) -> bool {
    matches!(polygon.surface.legacy_shading, -11 | -12)
}

fn is_checkpoint_model(polygons: &[nfm_sim::model::Polygon]) -> bool {
    polygons.iter().any(is_checkpoint_art)
}

fn placed_checkpoint_index(track: &Track, object: &nfm_sim::stage::PlacedObject) -> Option<usize> {
    if !is_checkpoint_model(object.model.polygons()) {
        return None;
    }
    track.checkpoints.iter().position(|checkpoint| {
        checkpoint.x == object.position[0]
            && checkpoint.y == object.position[1]
            && checkpoint.z == object.position[2]
    })
}

fn is_stage_ground_polygon(polygon: &nfm_sim::model::Polygon) -> bool {
    let Some(first) = polygon.vertices.first() else {
        return false;
    };
    polygon.material != nfm_sim::model::PolygonMaterial::Glass
        && polygon.light == nfm_sim::model::LightChannel::None
        && polygon.vertices.iter().all(|vertex| vertex[1] == first[1])
        && polygon_normal(polygon).is_some_and(|normal| normal.y.abs() > 0.999)
}

fn is_track_surface_polygon(polygon: &nfm_sim::model::Polygon, surface: ModelSurface) -> bool {
    if !surface.includes(polygon) || is_checkpoint_art(polygon) || is_finish_overlay(polygon) {
        return false;
    }

    surface != ModelSurface::Opaque || !is_stage_ground_polygon(polygon)
}

fn track_surface_mesh(
    polygons: &[nfm_sim::model::Polygon],
    surface: ModelSurface,
    ground_shadow_color: [u8; 3],
) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    stage_polygon_mesh_selected(
        polygons,
        Some(&offsets),
        ground_shadow_color,
        None,
        |polygon| is_track_surface_polygon(polygon, surface),
    )
}

fn track_ground_mesh(
    polygons: &[nfm_sim::model::Polygon],
    offsets: &[Vec3],
    ground_shadow_color: [u8; 3],
) -> Mesh {
    stage_polygon_mesh_selected(
        polygons,
        Some(offsets),
        ground_shadow_color,
        None,
        is_stage_ground_polygon,
    )
}

fn checkpoint_art_mesh(polygons: &[nfm_sim::model::Polygon], ground_shadow_color: [u8; 3]) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    stage_polygon_mesh_selected(
        polygons,
        Some(&offsets),
        ground_shadow_color,
        Some(Vec3::Z),
        is_checkpoint_art,
    )
}

fn finish_surface_mesh(polygons: &[nfm_sim::model::Polygon], ground_shadow_color: [u8; 3]) -> Mesh {
    let offsets = coplanar_offsets(polygons);
    stage_polygon_mesh_selected(
        polygons,
        Some(&offsets),
        ground_shadow_color,
        Some(Vec3::Z),
        is_finish_overlay,
    )
}

fn animate_finish_overlays(
    race: Res<Race>,
    track: Res<Track>,
    mut overlays: Query<(&mut Visibility, &FinishOverlay)>,
) {
    let local = race.mode.player().unwrap_or(0);
    let visible = race.current.cars.get(local).is_some_and(|car| {
        car.progress.completed_laps + 1 == track.laps
            && car.progress.next_checkpoint + 1 == track.checkpoints.len()
            && car.progress.finished_at.is_none()
            && !car.physics.is_destroyed()
    });
    for (mut visibility, overlay) in &mut overlays {
        *visibility = if visible {
            if overlay.checkpoint + 1 == track.checkpoints.len() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            }
        } else {
            Visibility::Hidden
        };
    }
}

// Stage-object construction keeps the complete model/surface ownership in one
// place; splitting it would force its mesh cache and material cache outward.
#[allow(clippy::too_many_lines)]
fn spawn_original_track(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    let mut cache = std::collections::HashMap::new();
    let ground_shadow_color = stage_ground_shadow_color(track);
    let surface_materials = [
        materials.add(track_material()),
        materials.add(glass_material()),
        materials.add(light_material(nfm_sim::model::LightChannel::Front)),
        materials.add(light_material(nfm_sim::model::LightChannel::Rear)),
    ];
    let track_ground_material = materials.add(track_material());
    let checkpoint_art_material = materials.add(checkpoint_art_material());
    let ground_offsets = stage_ground_offsets(track);
    for (object_index, object) in track.objects.iter().enumerate() {
        // Pointer identity is only a disposable render-cache key, never a simulation input.
        let checkpoint_index = placed_checkpoint_index(track, object);
        let key = std::sync::Arc::as_ptr(&object.model) as usize;
        let surface_meshes = cache
            .entry(key)
            .or_insert_with(|| {
                ModelSurface::ALL.map(|surface| {
                    has_renderable_polygon(object.model.polygons(), |polygon| {
                        is_track_surface_polygon(polygon, surface)
                    })
                    .then(|| {
                        meshes.add(track_surface_mesh(
                            object.model.polygons(),
                            surface,
                            ground_shadow_color,
                        ))
                    })
                })
            })
            .clone();
        let ground_mesh = has_renderable_polygon(object.model.polygons(), is_stage_ground_polygon)
            .then(|| {
                meshes.add(track_ground_mesh(
                    object.model.polygons(),
                    &ground_offsets[object_index],
                    ground_shadow_color,
                ))
            });
        let checkpoint_art_mesh = checkpoint_index
            .filter(|_| has_renderable_polygon(object.model.polygons(), is_checkpoint_art))
            .map(|_| {
                meshes.add(checkpoint_art_mesh(
                    object.model.polygons(),
                    ground_shadow_color,
                ))
            });
        let finish_mesh = checkpoint_index
            .filter(|_| has_renderable_polygon(object.model.polygons(), is_finish_overlay))
            .map(|_| {
                meshes.add(finish_surface_mesh(
                    object.model.polygons(),
                    ground_shadow_color,
                ))
            });
        let position = world_position(object.position);
        let yaw = (object.yaw as f32).to_radians();
        let object_model_semantics = object.model.semantics();
        let mut object_entity = commands.spawn((
            Transform::from_translation(position).with_rotation(Quat::from_rotation_y(yaw)),
            Visibility::default(),
        ));
        if object.boundary || object_model_semantics.decorative {
            object_entity.insert(OverviewScenery);
        }
        object_entity.with_children(|object| {
            for (surface, (mesh, material)) in ModelSurface::ALL
                .into_iter()
                .zip(surface_meshes.into_iter().zip(surface_materials.clone()))
            {
                let Some(mesh) = mesh else { continue };
                let mut surface_entity = object.spawn((Mesh3d(mesh), MeshMaterial3d(material)));
                if !object_model_semantics.casts_shadow
                    || matches!(surface, ModelSurface::FrontLight | ModelSurface::RearLight)
                {
                    surface_entity.insert(bevy::light::NotShadowCaster);
                }
            }
            if let Some(mesh) = ground_mesh {
                let mut ground_entity =
                    object.spawn((Mesh3d(mesh), MeshMaterial3d(track_ground_material.clone())));
                if !object_model_semantics.casts_shadow {
                    ground_entity.insert(bevy::light::NotShadowCaster);
                }
            }
            if let Some(mesh) = checkpoint_art_mesh {
                for rotation in [Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI)] {
                    object.spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(checkpoint_art_material.clone()),
                        Transform::from_rotation(rotation),
                        bevy::light::NotShadowCaster,
                    ));
                }
            }
            if let Some(mesh) = finish_mesh {
                for rotation in [Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI)] {
                    object.spawn((
                        FinishOverlay {
                            checkpoint: checkpoint_index.expect("checkpoint finish mesh"),
                        },
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(checkpoint_art_material.clone()),
                        Transform::from_rotation(rotation),
                        bevy::light::NotShadowCaster,
                        Visibility::Hidden,
                    ));
                }
            }
        });
    }
    let (min, max) = track_bounds(track);
    let center = (min + max) / 2.0;
    let size = max - min + Vec2::splat(200.0);
    commands.spawn((
        Mesh3d(meshes.add(scenery_ground_mesh(center, size, track))),
        MeshMaterial3d(materials.add(ground_material([255; 3]))),
    ));
}

fn track_bounds(track: &Track) -> (Vec2, Vec2) {
    let mut positions = track.objects.iter().map(|object| {
        let position = world_position(object.position);
        Vec2::new(position.x, position.z)
    });
    let Some(first) = positions.next() else {
        return (Vec2::splat(-100.0), Vec2::splat(100.0));
    };
    positions.fold((first, first), |(min, max), position| {
        (min.min(position), max.max(position))
    })
}

fn scenery_noise(seed: u32, x: u32, z: u32) -> f32 {
    let mut value = seed ^ x.wrapping_mul(0x9E37_79B9) ^ z.wrapping_mul(0x85EB_CA6B) ^ 0xC2B2_AE35;
    value ^= value >> 16;
    value = value.wrapping_mul(0x7FEB_352D);
    value ^= value >> 15;
    f32::from((value & 0xffff) as u16) / f32::from(u16::MAX)
}

fn stage_ground_palette(track: &Track) -> nfm_sim::scenery::GroundPalette {
    nfm_sim::scenery::ground_palette(
        track.ground,
        track.scenery.texture,
        track.scenery.texture_blend,
        track.scenery.color_snap,
    )
}

fn stage_ground_shadow_color(track: &Track) -> [u8; 3] {
    // Plane.java resolves `gshadow` to 92.5% of the stage ground color.
    stage_ground_palette(track)
        .base
        .map(|channel| u8::try_from(u32::from(channel) * 925 / 1000).expect("shadow is <= 235"))
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn scenery_ground_mesh(center: Vec2, size: Vec2, track: &Track) -> Mesh {
    const TILES: usize = 32;
    let palette = stage_ground_palette(track);
    let min = center - size / 2.0;
    let tile = size / TILES as f32;
    let mut positions = Vec::with_capacity(TILES * TILES * 6);
    let mut colors = Vec::with_capacity(positions.capacity());
    for z in 0..TILES {
        for x in 0..TILES {
            let mut x0 = min.x + x as f32 * tile.x;
            let mut x1 = x0 + tile.x;
            let mut z0 = min.y + z as f32 * tile.y;
            let mut z1 = z0 + tile.y;
            // Continue the outer tiles beyond the camera's far plane. Keeping
            // the same vertex colors avoids a visible rectangular seam between
            // authored terrain and a differently shaded backdrop plane.
            if x == 0 {
                x0 -= 20_000.0;
            }
            if x == TILES - 1 {
                x1 += 20_000.0;
            }
            if z == 0 {
                z0 -= 20_000.0;
            }
            if z == TILES - 1 {
                z1 += 20_000.0;
            }
            let shade = 0.97
                + scenery_noise(
                    track.scenery.mountain_seed,
                    u32::try_from(x).expect("small ground grid"),
                    u32::try_from(z).expect("small ground grid"),
                ) * 0.03;
            let color: [u8; 3] = std::array::from_fn(|channel| {
                f32::midpoint(
                    f32::from(palette.patch[channel]) * shade,
                    f32::from(palette.base[channel]),
                )
                .round() as u8
            });
            let color = Color::srgb_u8(color[0], color[1], color[2])
                .to_linear()
                .to_f32_array();
            positions.extend([
                [x0, -0.05, z0],
                [x1, -0.05, z1],
                [x1, -0.05, z0],
                [x0, -0.05, z0],
                [x0, -0.05, z1],
                [x1, -0.05, z1],
            ]);
            colors.extend([color; 6]);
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

fn spawn_mountains(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    if track.objects.is_empty() || track.scenery.mountain_seed == 0 {
        return;
    }
    let (min, max) = track_bounds(track);
    let center = (min + max) / 2.0;
    let half_extent = (max - min) / 2.0;
    let mountains =
        nfm_sim::scenery::mountain_strips(track.scenery.mountain_seed, track.scenery.color_snap);
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for mountain in mountains {
        let angle = (mountain.angle_degrees as f32).to_radians();
        // Medium rotated an east-west strip around a northward radius.
        let tangent = Vec2::new(angle.cos(), angle.sin());
        let outward = Vec2::new(-tangent.y, tangent.x);
        // `distance` is authored in legacy world units. The previous
        // normalization compressed 10,000–20,000 units into 0–20 modern units,
        // placing the ridge strips on the track like giant walls.
        let distance = mountain.distance as f32 * LEGACY_SCALE;
        let origin = center
            + Vec2::new(
                outward.x * (half_extent.x + 25.0 + distance),
                outward.y * (half_extent.y + 25.0 + distance),
            );
        for index in 0..mountain.ridge.len() - 1 {
            let point = |x: i32, y: i32| {
                let horizontal = origin + tangent * (x as f32 * LEGACY_SCALE);
                [horizontal.x, -(y as f32) * LEGACY_SCALE, horizontal.y]
            };
            let vertices = [
                point(mountain.ridge[index][0], mountain.ridge[index][1]),
                point(mountain.ridge[index + 1][0], mountain.ridge[index + 1][1]),
                point(mountain.base_x[index + 1], 10),
                point(mountain.ridge[index][0], mountain.ridge[index][1]),
                point(mountain.base_x[index + 1], 10),
                point(mountain.base_x[index], 10),
            ];
            let color = mountain.colors[index];
            let color = Color::srgb_u8(color[0], color[1], color[2])
                .to_linear()
                .to_f32_array();
            positions.extend(vertices);
            colors.extend([color; 6]);
        }
    }
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_computed_normals();
    commands.spawn((
        OverviewScenery,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 1.0,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
    ));
}

fn ground_material(color: [u8; 3]) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb_u8(color[0], color[1], color[2]),
        // Original road polygons and terrain are coplanar painter surfaces.
        // Keep the synthetic Bevy ground behind them in the depth buffer.
        depth_bias: -4.0,
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CAR_LIGHT_SURFACE_OFFSET, COPLANAR_LAYER_HEIGHT, CarPaint, ModelSurface, car_material,
        car_mesh, car_surface_offsets, checkpoint_art_material, checkpoint_art_mesh,
        coplanar_layers, coplanar_offsets, coplanar_overlaps, damage_fraction, glass_material,
        ground_footprints_overlap, ground_material, has_surface, is_checkpoint_model,
        is_finish_overlay, is_stage_ground_polygon, light_material, model_center, painted_color,
        placed_checkpoint_index, polygon_center, pose_rotation, rim_material, scenery_ground_mesh,
        stage_ground_offsets, stage_ground_shadow_color, stage_polygon_footprint,
        track_ground_mesh, track_mesh, weathered_color, wheel_rotation, world_position,
    };

    #[test]
    fn presentation_schedule_initializes_without_a_renderer() {
        let mut app = bevy::prelude::App::new();
        app.add_plugins((bevy::prelude::MinimalPlugins, super::PresentationPlugin));
        app.update();
    }

    #[test]
    fn absent_surface_channels_are_not_renderable_meshes() {
        use nfm_sim::model::{LightChannel, PaintChannel, Polygon, SurfaceSemantics};
        let polygons = [Polygon {
            vertices: vec![[0, 0, 0], [10, 0, 0], [0, 10, 0]],
            color: [255; 3],
            material: nfm_sim::model::PolygonMaterial::Opaque,
            paint: PaintChannel::Fixed,
            light: LightChannel::None,
            surface: SurfaceSemantics::default(),
        }];
        assert!(has_surface(&polygons, ModelSurface::Opaque));
        assert!(!has_surface(&polygons, ModelSurface::Glass));
        assert!(!has_surface(&polygons, ModelSurface::FrontLight));
        assert!(!has_surface(&polygons, ModelSurface::RearLight));
    }

    #[test]
    fn nonplanar_pile_face_with_a_horizontal_rim_remains_structural() {
        use nfm_sim::model::{LightChannel, PaintChannel, Polygon, SurfaceSemantics};
        let polygon = Polygon {
            vertices: vec![
                [-154, 0, 158],
                [9, 0, 195],
                [161, 0, 143],
                [78, -21, 66],
                [13, -18, 67],
                [-45, -25, 65],
            ],
            color: [120; 3],
            material: nfm_sim::model::PolygonMaterial::Opaque,
            paint: PaintChannel::Fixed,
            light: LightChannel::None,
            surface: SurfaceSemantics::default(),
        };

        assert!(!super::is_stage_ground_polygon(&polygon));
        assert_ne!(super::triangulate_polygon(&polygon), [] as [[usize; 3]; 0]);
    }

    #[test]
    fn degenerate_surface_does_not_request_an_empty_render_mesh() {
        use nfm_sim::model::{LightChannel, PaintChannel, Polygon, SurfaceSemantics};
        let polygon = Polygon {
            vertices: vec![[0, 0, 0], [10, 0, 0], [20, 0, 0]],
            color: [120; 3],
            material: nfm_sim::model::PolygonMaterial::Opaque,
            paint: PaintChannel::Fixed,
            light: LightChannel::None,
            surface: SurfaceSemantics::default(),
        };

        assert!(!has_surface(&[polygon], ModelSurface::Opaque));
    }

    #[test]
    fn canonical_left_heading_projects_to_chase_camera_left() {
        use bevy::prelude::*;
        use nfm_sim::world::WorldPose;
        let camera = Transform::from_xyz(0.0, 5.0, 10.0).looking_at(Vec3::Y, Vec3::Y);
        let screen_right = camera.rotation * Vec3::X;
        let left_forward = pose_rotation(WorldPose {
            position: [0.0; 3],
            yaw: 10.0,
            pitch: 0.0,
            roll: 0.0,
        }) * -Vec3::Z;
        assert!(left_forward.dot(screen_right) < 0.0);
    }

    #[test]
    fn damaged_polygon_vertices_are_written_to_the_render_mesh() {
        use bevy::mesh::VertexAttributeValues;
        use bevy::prelude::Mesh;
        use nfm_sim::model::Polygon;
        let mut polygon = Polygon {
            vertices: vec![[-100, -50, 200], [100, -50, 200], [0, -100, -200]],
            color: [255, 0, 0],
            material: nfm_sim::model::PolygonMaterial::Opaque,
            paint: nfm_sim::model::PaintChannel::Fixed,
            light: nfm_sim::model::LightChannel::None,
            surface: nfm_sim::model::SurfaceSemantics::default(),
        };

        let before = car_mesh(
            std::slice::from_ref(&polygon),
            None,
            ModelSurface::Opaque,
            0.0,
        );
        polygon.vertices[0][0] = -40;
        let after = car_mesh(&[polygon], None, ModelSurface::Opaque, 0.0);
        let positions = |mesh: &Mesh| match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            other => panic!("unexpected position attribute: {other:?}"),
        };

        let before = positions(&before);
        let after = positions(&after);
        for (actual, expected) in before[0].into_iter().zip([-1.0, 0.5, -2.0]) {
            assert!((actual - expected).abs() < f32::EPSILON);
        }
        for (actual, expected) in after[0].into_iter().zip([-0.4, 0.5, -2.0]) {
            assert!((actual - expected).abs() < 1e-6);
        }
        assert!((before[0][0] - after[0][0]).abs() > 0.5);
    }

    #[test]
    fn collapsed_damage_surfaces_hide_without_uploading_empty_meshes_and_repair_restores_them() {
        use crate::race::{Mode, Race, StartSequence};
        use bevy::{ecs::system::RunSystemOnce, prelude::*};
        use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
        let definition = RaceDefinition::practice(PlayerCount::default());
        let simulation = Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        let pristine = snapshot.cars[0].body.polygons.clone();
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<Time<Fixed>>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        let car = snapshot.cars[0].clone();
        let model = definition.cars()[0].clone();
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>| {
                    super::spawn_car(
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                        &car,
                        &model,
                        CarPaint::default(),
                    );
                },
            )
            .unwrap();
        world.insert_resource(Race {
            mode: Mode::Offline(Box::new(simulation)),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: StartSequence::Running,
        });
        for polygon in std::sync::Arc::make_mut(
            &mut world.resource_mut::<Race>().current.cars[0].body.polygons,
        ) {
            polygon.vertices.fill([0; 3]);
        }
        world.run_system_once(super::present).unwrap();
        let mut surfaces =
            world.query_filtered::<(&Mesh3d, &Visibility), With<super::CarSurface>>();
        assert!(surfaces.iter(&world).count() > 0);
        for (mesh, visibility) in surfaces.iter(&world) {
            assert_eq!(*visibility, Visibility::Hidden);
            assert!(
                world
                    .resource::<Assets<Mesh>>()
                    .get(&mesh.0)
                    .unwrap()
                    .count_vertices()
                    > 0
            );
        }
        world.resource_mut::<Race>().current.cars[0].body.polygons = pristine;
        world.run_system_once(super::present).unwrap();
        for (mesh, visibility) in surfaces.iter(&world) {
            assert_eq!(*visibility, Visibility::Inherited);
            assert!(
                world
                    .resource::<Assets<Mesh>>()
                    .get(&mesh.0)
                    .unwrap()
                    .count_vertices()
                    > 0
            );
        }
    }

    #[test]
    fn authored_car_colors_are_not_multiplied_by_player_tints() {
        assert_eq!(car_material().base_color, bevy::prelude::Color::WHITE);
    }

    #[test]
    fn damage_wear_is_normalized_and_darkens_without_recoloring_pristine_paint() {
        let color = [220, 80, 40];
        assert_eq!(weathered_color(color, 0.0), color);
        let half = weathered_color(color, damage_fraction(50, 100));
        let destroyed = weathered_color(color, damage_fraction(100, 100));
        assert!(
            half.into_iter().map(u16::from).sum::<u16>()
                > destroyed.into_iter().map(u16::from).sum::<u16>()
        );
        assert!(destroyed[0] > destroyed[1]);
        assert_eq!(weathered_color(color, 2.0), destroyed);
    }

    #[test]
    fn glass_and_lights_use_dedicated_modern_materials() {
        use bevy::prelude::{AlphaMode, Color};
        let glass = glass_material();
        assert_eq!(glass.base_color, Color::WHITE);
        assert_eq!(glass.alpha_mode, AlphaMode::Blend);
        assert!(glass.reflectance > 0.5);
        let front = light_material(nfm_sim::model::LightChannel::Front);
        let rear = light_material(nfm_sim::model::LightChannel::Rear);
        assert_ne!(front.emissive, bevy::color::LinearRgba::BLACK);
        assert_ne!(front.emissive, rear.emissive);
        assert!(front.depth_bias.abs() < f32::EPSILON);
        assert!(rear.depth_bias.abs() < f32::EPSILON);
    }

    #[test]
    fn tornado_lights_are_separated_outward_from_the_body_shell() {
        let model = nfm_sim::model::Model::parse_car(include_str!(
            "../../../assets/models/2000tornados.rad"
        ))
        .unwrap();
        let center = model_center(model.polygons());
        let offsets = car_surface_offsets(model.polygons());
        let lights = model
            .polygons()
            .iter()
            .zip(offsets)
            .filter(|(polygon, _)| polygon.light != nfm_sim::model::LightChannel::None)
            .collect::<Vec<_>>();
        assert_ne!(lights, []);
        for (polygon, offset) in lights {
            assert!((offset.length() - CAR_LIGHT_SURFACE_OFFSET).abs() < f32::EPSILON);
            assert!(offset.dot(polygon_center(polygon) - center) > 0.0);
        }
    }

    #[test]
    fn ground_shadow_material_uses_the_stage_ground_palette() {
        use bevy::{color::ColorToComponents, mesh::VertexAttributeValues, prelude::Color};
        let track = nfm_sim::race::Track {
            ground: [100, 200, 80],
            scenery: nfm_sim::race::StageScenery {
                color_snap: [0; 3],
                ..Default::default()
            },
            ..Default::default()
        };
        let shadow_color = stage_ground_shadow_color(&track);
        assert_eq!(shadow_color, [92, 185, 74]);

        let model =
            nfm_sim::model::Model::parse_object(include_str!("../../../assets/models/tree6.rad"))
                .unwrap();
        let offsets = coplanar_offsets(model.polygons());
        let mesh = track_ground_mesh(model.polygons(), &offsets, shadow_color);
        let Some(VertexAttributeValues::Float32x4(colors)) =
            mesh.attribute(bevy::prelude::Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("tree mesh needs vertex colors");
        };
        assert_eq!(
            colors.last().copied(),
            Some(Color::srgb_u8(92, 185, 74).to_linear().to_f32_array())
        );
    }

    #[test]
    fn every_authored_car_polygon_belongs_to_exactly_one_surface() {
        let model = nfm_sim::model::Model::parse_car(include_str!(
            "../../../assets/models/2000tornados.rad"
        ))
        .unwrap();
        for polygon in model.polygons().iter() {
            assert_eq!(
                ModelSurface::ALL
                    .into_iter()
                    .filter(|surface| surface.includes(polygon))
                    .count(),
                1
            );
        }
        for surface in ModelSurface::ALL {
            assert!(
                model
                    .polygons()
                    .iter()
                    .any(|polygon| surface.includes(polygon))
            );
        }
    }

    #[test]
    fn authored_rim_color_uses_a_metallic_presentation_material() {
        use bevy::prelude::Color;
        let material = rim_material([140, 120, 100]);
        assert_eq!(material.base_color, Color::srgb_u8(140, 120, 100));
        assert!(material.metallic > 0.5);
        assert!(material.perceptual_roughness < 0.5);
    }

    #[test]
    fn wheel_rotation_steers_only_declared_wheels_and_rolls_around_the_axle() {
        use bevy::prelude::*;
        let axle = Vec3::Y;
        let tread_marker = Vec3::Z;
        let straight = wheel_rotation(0.0, 0.0, true);
        let steered = wheel_rotation(30.0, 0.0, true);
        let fixed = wheel_rotation(30.0, 0.0, false);
        let rolled = wheel_rotation(0.0, 1.0, true);
        assert!((steered * axle).distance(straight * axle) > 0.1);
        assert!((fixed * axle).distance(straight * axle) < f32::EPSILON);
        assert!((rolled * tread_marker).distance(straight * tread_marker) > 0.1);
    }

    #[test]
    fn player_paint_changes_only_semantic_paint_channels() {
        use nfm_sim::model::{PaintChannel, Polygon};
        let paint = Some(CarPaint {
            primary: Some([1, 2, 3]),
            secondary: Some([4, 5, 6]),
        });
        let polygon = |channel| Polygon {
            vertices: vec![[0; 3]; 3],
            color: [10, 20, 30],
            material: nfm_sim::model::PolygonMaterial::Opaque,
            paint: channel,
            light: nfm_sim::model::LightChannel::None,
            surface: nfm_sim::model::SurfaceSemantics::default(),
        };
        assert_eq!(
            painted_color(&polygon(PaintChannel::Primary), paint),
            [1, 2, 3]
        );
        assert_eq!(
            painted_color(&polygon(PaintChannel::Secondary), paint),
            [4, 5, 6]
        );
        assert_eq!(
            painted_color(&polygon(PaintChannel::Fixed), paint),
            [10, 20, 30]
        );
        let partial = Some(CarPaint {
            primary: Some([90, 80, 70]),
            secondary: None,
        });
        assert_eq!(
            painted_color(&polygon(PaintChannel::Primary), partial),
            [90, 80, 70]
        );
        assert_eq!(
            painted_color(&polygon(PaintChannel::Secondary), partial),
            [10, 20, 30]
        );
        for channel in [
            PaintChannel::Primary,
            PaintChannel::Secondary,
            PaintChannel::Fixed,
        ] {
            assert_eq!(
                painted_color(&polygon(channel), Some(CarPaint::default())),
                [10, 20, 30]
            );
        }
    }

    #[test]
    fn later_overlapping_road_polygons_are_lifted_without_lifting_neighbors() {
        use bevy::mesh::VertexAttributeValues;
        use bevy::prelude::Mesh;
        use nfm_sim::model::{PaintChannel, Polygon};
        let polygon = |vertices| Polygon {
            vertices,
            color: [100; 3],
            material: nfm_sim::model::PolygonMaterial::Opaque,
            paint: PaintChannel::Fixed,
            light: nfm_sim::model::LightChannel::None,
            surface: nfm_sim::model::SurfaceSemantics::default(),
        };
        let road = polygon(vec![[0, 0, 0], [10, 0, 0], [10, 0, 10], [0, 0, 10]]);
        let neighbor = polygon(vec![[10, 0, 0], [20, 0, 0], [20, 0, 10], [10, 0, 10]]);
        let marking = polygon(vec![[2, 0, 2], [8, 0, 2], [8, 0, 8], [2, 0, 8]]);
        assert!(!coplanar_overlaps(&road, &neighbor));
        assert!(coplanar_overlaps(&road, &marking));

        let mesh = track_mesh(&[road, neighbor, marking]);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("track mesh needs positions");
        };
        assert!(
            positions[..12]
                .iter()
                .all(|position| position[1].abs() < f32::EPSILON)
        );
        assert!(
            positions[12..]
                .iter()
                .all(|position| (position[1] - COPLANAR_LAYER_HEIGHT).abs() < f32::EPSILON)
        );
    }

    #[test]
    fn original_start_road_contains_bounded_coplanar_overlay_layers() {
        let model =
            nfm_sim::model::Model::parse_object(include_str!("../../../assets/models/sroad.rad"))
                .unwrap();
        let highest = coplanar_layers(model.polygons())
            .into_iter()
            .max()
            .unwrap_or(0);
        assert!(highest > 0, "start-grid markings need an overlay layer");
        assert!(highest <= 4, "unexpected coplanar layer count: {highest}");
    }

    #[test]
    fn sloped_takeoff_markings_are_separated_from_the_ramp_surface() {
        let model =
            nfm_sim::model::Model::parse_object(include_str!("../../../assets/models/takeoff.rad"))
                .unwrap();
        let offsets = coplanar_offsets(model.polygons());
        let marking_offsets = model
            .polygons()
            .iter()
            .zip(offsets)
            .filter(|(polygon, _)| polygon.surface.legacy_shading == -14)
            .map(|(_, offset)| offset)
            .collect::<Vec<_>>();
        assert_ne!(marking_offsets, []);
        assert!(
            marking_offsets.iter().all(|offset| offset.y > 0.0),
            "every takeoff marking must be separated above its road surface"
        );
    }

    #[test]
    fn checkpoint_finish_is_separate_while_its_ground_uses_the_shared_path() {
        let model = nfm_sim::model::Model::parse_object(include_str!(
            "../../../assets/models/checkpoint.rad"
        ))
        .unwrap();
        assert!(model.polygons().iter().any(is_finish_overlay));
        assert!(model.polygons().iter().any(is_stage_ground_polygon));
        assert!(
            model
                .polygons()
                .iter()
                .any(|polygon| !is_finish_overlay(polygon))
        );
    }

    #[test]
    fn paved_and_dirt_checkpoint_ground_polygons_use_the_shared_ground_path() {
        let paved = nfm_sim::model::Model::parse_object(include_str!(
            "../../../assets/models/checkpoint.rad"
        ))
        .unwrap();
        let dirt = nfm_sim::model::Model::parse_object(include_str!(
            "../../../assets/models/offcheckpoint.rad"
        ))
        .unwrap();
        let air = nfm_sim::model::Model::parse_object(include_str!(
            "../../../assets/models/aircheckpoint.rad"
        ))
        .unwrap();

        assert!(paved.polygons().iter().any(is_stage_ground_polygon));
        assert!(dirt.polygons().iter().any(is_stage_ground_polygon));
        assert!(!air.polygons().iter().any(is_stage_ground_polygon));
    }

    #[test]
    fn stage_26_colocated_road_does_not_gain_checkpoint_semantics() {
        let track = nfm_content::Catalog::embedded().stage("26").unwrap();
        let checkpoint_position = [-46_550, 250, 54_950];
        let colocated = track
            .objects
            .iter()
            .enumerate()
            .filter(|(_, object)| object.position == checkpoint_position)
            .collect::<Vec<_>>();
        assert_eq!(colocated.len(), 2, "stage fixture changed");
        assert_eq!(
            colocated
                .iter()
                .filter(|(_, object)| placed_checkpoint_index(&track, object).is_some())
                .count(),
            1,
            "only the actual checkpoint model may own checkpoint overlays"
        );
        let &(_, road) = colocated
            .iter()
            .find(|(_, object)| !is_checkpoint_model(object.model.polygons()))
            .expect("stage 26 colocated road");
        assert!(
            road.model.polygons().iter().any(|polygon| {
                polygon.surface.legacy_shading == 150
                    && polygon.vertices.iter().all(|vertex| vertex[1] == 0)
            }),
            "the road shares the decal's legacy shading and geometry metadata"
        );
        assert_eq!(placed_checkpoint_index(&track, road), None);
        let offsets = stage_ground_offsets(&track);
        let mut checked = 0;
        for (checkpoint_index, checkpoint) in track.objects.iter().enumerate() {
            if placed_checkpoint_index(&track, checkpoint).is_none() {
                continue;
            }
            for (checkpoint_polygon_index, checkpoint_ground) in
                checkpoint.model.polygons().iter().enumerate()
            {
                if !is_stage_ground_polygon(checkpoint_ground) {
                    continue;
                }
                checked += 1;
                let checkpoint_footprint = stage_polygon_footprint(
                    checkpoint_ground,
                    world_position(checkpoint.position),
                    bevy::prelude::Quat::from_rotation_y((checkpoint.yaw as f32).to_radians()),
                    0,
                );
                let mut highest_overlapping_ground = f32::NEG_INFINITY;
                for (object_index, object) in track.objects.iter().enumerate() {
                    if object_index == checkpoint_index {
                        continue;
                    }
                    for (polygon_index, polygon) in object.model.polygons().iter().enumerate() {
                        if !is_stage_ground_polygon(polygon) {
                            continue;
                        }
                        let footprint = stage_polygon_footprint(
                            polygon,
                            world_position(object.position),
                            bevy::prelude::Quat::from_rotation_y((object.yaw as f32).to_radians()),
                            0,
                        );
                        if ground_footprints_overlap(&checkpoint_footprint, &footprint) {
                            highest_overlapping_ground = highest_overlapping_ground
                                .max(offsets[object_index][polygon_index].y);
                        }
                    }
                }
                let checkpoint_offset = offsets[checkpoint_index][checkpoint_polygon_index].y;
                assert!(
                    checkpoint_offset >= highest_overlapping_ground + COPLANAR_LAYER_HEIGHT,
                    "checkpoint {checkpoint_index} ground ({checkpoint_offset}) must be geometrically separated above every overlapping stage polygon ({highest_overlapping_ground})"
                );
            }
        }
        assert!(
            checked > 1,
            "multiple stage 26 checkpoint bars must be checked"
        );
    }

    #[test]
    fn checkpoint_pillar_art_is_separated_toward_its_authored_exterior() {
        use bevy::mesh::VertexAttributeValues;
        let model = nfm_sim::model::Model::parse_object(include_str!(
            "../../../assets/models/checkpoint.rad"
        ))
        .unwrap();
        let offsets = coplanar_offsets(model.polygons());
        for (index, polygon) in model.polygons().iter().enumerate() {
            if super::is_checkpoint_art(polygon) {
                assert!(
                    !super::triangulate_polygon(polygon).is_empty(),
                    "checkpoint art polygon {index} was not triangulated"
                );
            }
        }
        let stripe_offsets = model
            .polygons()
            .iter()
            .zip(offsets)
            .filter(|(polygon, _)| polygon.surface.legacy_shading == -12)
            .map(|(_, offset)| offset)
            .collect::<Vec<_>>();
        assert_ne!(stripe_offsets, []);
        assert!(stripe_offsets.iter().all(|offset| offset.z >= 0.0));
        assert!(stripe_offsets.iter().any(|offset| offset.z > 0.0));

        let material = checkpoint_art_material();
        assert_eq!(
            material.cull_mode,
            Some(bevy::render::render_resource::Face::Back)
        );
        assert!(!material.double_sided);
        let mesh = checkpoint_art_mesh(model.polygons(), [0; 3]);
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(bevy::prelude::Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("checkpoint art needs normals");
        };
        let expected_vertices = model
            .polygons()
            .iter()
            .filter(|polygon| super::is_checkpoint_art(polygon))
            .map(|polygon| super::triangulate_polygon(polygon).len() * 3)
            .sum::<usize>();
        assert_eq!(normals.len(), expected_vertices);
        assert!(normals.iter().all(|normal| normal[2] > 0.0));
    }

    #[test]
    fn synthetic_ground_sorts_behind_coplanar_road_markings() {
        assert!(ground_material([185, 210, 205]).depth_bias < 0.0);
    }

    #[test]
    fn stage_texture_builds_deterministic_ground_vertex_colors() {
        use bevy::mesh::VertexAttributeValues;
        use bevy::prelude::{Mesh, Vec2};
        let track = nfm_sim::race::Track {
            ground: [185, 210, 205],
            scenery: nfm_sim::race::StageScenery {
                texture: [41, 119, 204],
                texture_blend: 20,
                color_snap: [-5, -5, 20],
                mountain_seed: 99_406,
            },
            ..nfm_sim::race::Track::default()
        };
        let first = scenery_ground_mesh(Vec2::ZERO, Vec2::splat(200.0), &track);
        let second = scenery_ground_mesh(Vec2::ZERO, Vec2::splat(200.0), &track);
        let colors = |mesh: &Mesh| match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(values)) => values.clone(),
            other => panic!("unexpected ground color attribute: {other:?}"),
        };
        assert_eq!(colors(&first), colors(&second));
        assert_eq!(colors(&first).len(), 32 * 32 * 6);
    }

    #[test]
    fn viewport_resolution_and_aspect_preserve_vertical_gameplay_framing() {
        use bevy::{camera::CameraProjection, prelude::*};
        let mut projection = PerspectiveProjection {
            fov: super::camera::vertical_fov(1.0),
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
    fn system_scaling_preserves_default_framing_and_scales_projected_size() {
        let base = super::camera::vertical_fov(1.0);
        assert!((base.to_degrees() - 75.0).abs() < 1e-5);
        for scale in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
            let fov = super::camera::vertical_fov(scale);
            assert!(((base / 2.0).tan() / (fov / 2.0).tan() - scale.sqrt()).abs() < 1e-6);
        }
    }
}
