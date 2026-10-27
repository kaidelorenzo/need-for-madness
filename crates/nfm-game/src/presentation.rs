//! Rendering state is disposable; it never feeds back into authoritative physics.
// Bevy system parameters must be passed by value. Model coordinates intentionally
// convert to f32 here; all simulation arithmetic stays in nfm-sim.
#![allow(clippy::needless_pass_by_value, clippy::cast_precision_loss)]
mod camera;
mod car_assets;
mod lights;
pub(super) use car_assets::CarRenderAssets;
mod wheels;
use wheels::{WheelVisual, wheel_rotation};
#[cfg(test)]
mod mesh_audit;
mod road_material;
mod track_geometry;
pub(super) use road_material::StageMaterial;
mod triangulation;
pub(super) use track_geometry::TrackGeometry;
use triangulation::{polygon_normal, triangulate_polygon};
mod camera_shake;
pub(super) use camera::{CameraSettings, RaceCamera, follow_transform};
mod announcements;
mod hud;
mod identity;
mod nameplates;
mod navigation;
mod pause;
mod power;
mod standings;
mod startup;
pub(super) use navigation::NavigationSettings;
#[cfg(test)]
pub(crate) use startup::StartupOverlay;
mod effects;
mod network;
mod repair;
mod result;

use crate::race::{Race, RaceSystems};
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

const LEGACY_SCALE: f32 = 0.01;
// Car/glass and checkpoint-facing artwork retain model-local separation.
// Static opaque/emissive stage artwork uses material depth bias to keep seams flat.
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

#[derive(Resource)]
pub(super) struct RenderingSettings {
    pub(crate) hdr: bool,
}

impl RenderingSettings {
    pub(super) const fn new(hdr: bool) -> Self {
        Self { hdr }
    }
}

impl Default for RenderingSettings {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::input::ControllerInput>();
        app.init_resource::<crate::input::Prompts>()
            .init_resource::<CameraSettings>();
        app.init_resource::<CarRenderAssets>();
        app.init_resource::<Assets<StageMaterial>>();
        app.init_resource::<camera::LookInput>();
        app.init_resource::<effects::EffectObserver>();
        app.init_resource::<network::DisplayOptions>();
        app.init_resource::<NavigationSettings>();
        app.init_resource::<RenderingSettings>();
        app.init_resource::<crate::race::RaceUi>();
        announcements::install(app);
        startup::install(app);
        app.add_systems(Startup, initialize_camera);
        app.add_systems(
            OnEnter(crate::race::RacePhase::Menu),
            cleanup.in_set(crate::menu::MenuSetup::Cleanup),
        );
        app.add_systems(
            Update,
            setup
                .run_if(resource_added::<Race>)
                .after(RaceSystems::Load),
        );
        app.add_systems(
            Update,
            (
                (
                    sync_cars,
                    nameplates::spawn.run_if(resource_added::<Race>),
                    present,
                    wheels::animate,
                )
                    .chain(),
                (effects::emit, effects::animate).chain(),
                animate_finish_overlays,
                result::animate,
                (camera::controls, camera::update).chain().after(present),
                standings::update,
                power::update,
                announcements::update,
                network::toggle,
                network::update,
                pause::update,
                countdown_hud,
            )
                .after(setup)
                .after(RaceSystems::Load)
                .run_if(resource_exists::<Race>),
        );
        app.add_systems(
            PostUpdate,
            (
                repair::animate,
                effects::sky::animate,
                follow_atmosphere,
                lights::update,
            )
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
            (
                navigation::update,
                hud::update.after(navigation::update),
                hud::update_wasted,
                nameplates::update,
            )
                .after(bevy::camera::CameraUpdateSystems)
                .before(bevy::ui::UiSystems::Prepare)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                .run_if(resource_exists::<Race>),
        );
    }
}
/// Disposable scene/UI root. The application camera and display overlays persist.
#[derive(Component)]
pub(super) struct RacePresentation;
#[derive(Component)]
pub(super) struct CarVisual(PlayerId);
#[derive(Component)]
struct FinishOverlay {
    checkpoint: usize,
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
    mut stage_materials: ResMut<Assets<StageMaterial>>,
    race: Res<Race>,
    camera: Single<Entity, With<RaceCamera>>,
) {
    spawn_world(
        &mut commands,
        &mut meshes,
        &mut materials,
        &mut stage_materials,
        &track,
    );
    configure_camera(&mut commands, *camera, &track);
    commands
        .entity(*camera)
        .insert((RaceCamera::default(), ImpactShake::default()));
    effects::prepare(&mut commands, &mut meshes, &mut materials, &race.definition);
    commands.spawn((
        Text::new(""),
        RaceHud,
        RacePresentation,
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
        RacePresentation,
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
    hud::spawn(&mut commands);
    network::spawn(&mut commands);
    announcements::spawn(&mut commands);
    pause::spawn(&mut commands);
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
    stage_materials: &mut Assets<StageMaterial>,
    track: &Track,
) -> Entity {
    spawn_world_with_geometry(commands, meshes, materials, stage_materials, track, None)
}

pub(super) fn spawn_world_with_geometry(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    stage_materials: &mut Assets<StageMaterial>,
    track: &Track,
    geometry: Option<TrackGeometry>,
) -> Entity {
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    commands.insert_resource(ClearColor(Color::srgb_u8(sky[0], sky[1], sky[2])));
    commands
        .spawn((
            StageVisual,
            RacePresentation,
            Name::new("Stage"),
            Transform::default(),
            Visibility::default(),
        ))
        .with_children(|children| {
            spawn_clouds(children, meshes, materials, track);
            effects::sky::spawn(children, meshes, materials, track);
            spawn_track(
                children,
                meshes,
                materials,
                stage_materials,
                track,
                geometry,
            );
            spawn_mountains(children, meshes, materials, track);
            repair::spawn(children, meshes, materials, track);
            children.spawn((
                DirectionalLight {
                    illuminance: 12000.0,
                    shadow_maps_enabled: true,
                    ..default()
                },
                // Only nearby cars cast dynamic shadows. Two cascades retain
                // crisp road contact without rendering four mostly empty maps.
                bevy::light::CascadeShadowConfigBuilder {
                    num_cascades: 2,
                    maximum_distance: 80.0,
                    first_cascade_far_bound: 16.0,
                    ..default()
                }
                .build(),
                Transform::from_xyz(-40.0, 80.0, 30.0).looking_at(Vec3::ZERO, Vec3::Y),
            ));
        })
        .id()
}

fn initialize_camera(mut commands: Commands, rendering: Res<RenderingSettings>) {
    // Camera lifetime belongs to the application, not to any preview or race scene.
    spawn_camera(&mut commands, &Track::default(), rendering.hdr);
}
pub(super) fn configure_camera(commands: &mut Commands, camera: Entity, track: &Track) {
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    commands.entity(camera).insert((
        stage_fog(track),
        AmbientLight {
            color: Color::srgb_u8(sky[0], sky[1], sky[2]),
            brightness: 3000.0,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection::default()),
    ));
}
fn spawn_camera(commands: &mut Commands, track: &Track, hdr: bool) -> Entity {
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    let mut camera = commands.spawn((
        Camera3d::default(),
        IsDefaultUiCamera,
        bevy::camera::visibility::RenderLayers::default(),
        Msaa::Sample4,
        // LDR applies the same display transform inside material shaders;
        // HDR applies it after rendering to its floating-point target.
        Exposure::OVERCAST,
        // Bevy's game-oriented default preserves input colors where highlight
        // compression is unnecessary. AgX washed out the authored car palette.
        Tonemapping::TonyMcMapface,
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
    ));
    if hdr {
        // Keep scene lighting in a floating-point target until the display transform.
        camera.insert(Hdr);
    }
    camera.id()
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
    stage_materials: &mut Assets<StageMaterial>,
    track: &Track,
    geometry: Option<TrackGeometry>,
) {
    if !track.objects.is_empty() {
        geometry
            .unwrap_or_else(|| TrackGeometry::prepare(track))
            .spawn(commands, meshes, materials, stage_materials, track);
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
        // The enclosing ground receives shadows but never contributes a
        // visible one from the above-ground gameplay camera.
        bevy::light::NotShadowCaster,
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
            bevy::light::NotShadowCaster,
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
                bevy::light::NotShadowCaster,
                Transform::from_xyz(x, 0.04, z).with_scale(Vec3::new(0.45, 0.06, 2.5)),
            ));
        }
    }
    // The mesh and the tracker share the same plane: original Y points down.
    let ramp_angle = 15_f32.to_radians();
    commands.spawn((
        Mesh3d(cube.clone()),
        MeshMaterial3d(paint.clone()),
        bevy::light::NotShadowCaster,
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
    mut car_assets: ResMut<CarRenderAssets>,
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
                &mut car_assets,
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
    assets: &mut CarRenderAssets,
) -> Entity {
    let rims = definition.model().rim_style();
    let semantics = definition.model().semantics();
    let maximum_damage = definition.maximum_damage();
    let car_assets::CarMaterials {
        surfaces: surface_materials,
        tire,
        rim,
    } = assets.materials(materials, rims);
    let polygons = snapshot.body.polygons.clone();
    let damage = snapshot.physics.damage_magnitude();
    let wear = damage_fraction(damage, maximum_damage);
    let surface_meshes = car_surface_meshes(meshes, &polygons, Some(paint), wear);
    commands
        .spawn((
            CarVisual(snapshot.id),
            RacePresentation,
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
            lights::spawn(car, definition.model().polygons());
            for (index, wheel) in snapshot.wheels.iter().enumerate() {
                let parts = assets.wheel(meshes, wheel, rims);
                let radius = parts.radius;
                let mut wheel_entity = car.spawn((
                    WheelVisual {
                        car: snapshot.id,
                        index,
                        steering: wheel.steering,
                        radius,
                        roll: 0.0,
                        angular_speed: 0.0,
                    },
                    Mesh3d(parts.tire),
                    MeshMaterial3d(tire.clone()),
                    Transform::from_translation(model_position(wheel.center))
                        .with_rotation(wheel_rotation(0.0, 0.0, wheel.steering)),
                ));
                if !semantics.casts_shadow {
                    wheel_entity.insert(bevy::light::NotShadowCaster);
                }
                wheel_entity.with_children(|assembly| {
                    let mut rim_entity =
                        assembly.spawn((Mesh3d(parts.rim), MeshMaterial3d(rim.clone())));
                    if !semantics.casts_shadow {
                        rim_entity.insert(bevy::light::NotShadowCaster);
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
        materials.add(light_material(nfm_sim::model::LightChannel::Front, false)),
        materials.add(light_material(nfm_sim::model::LightChannel::Rear, false)),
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

fn light_material(channel: nfm_sim::model::LightChannel, night: bool) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        emissive: lights::emission(channel, night),
        // Bevy's unlit path returns base_color directly and skips emissive.
        // Night lighting enables exposure-independent emission. During the
        // day the authored lens colors respond to ordinary scene lighting.
        emissive_exposure_weight: 0.0,
        unlit: false,
        // Real outward mesh offsets keep lamp faces clear of bodywork.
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
    fixed: Res<Time<Fixed>>,
    mut cars: Query<(&CarVisual, &mut Transform, &mut VisualModel), Without<WheelVisual>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: Query<(&Mesh3d, &mut Visibility), With<CarSurface>>,
) {
    for (visual, mut transform, mut model) in &mut cars {
        let id = usize::from(visual.0.0);
        let Some(new) = race.current.cars.get(id) else {
            continue;
        };
        let old = race.previous.cars.get(id).unwrap_or(new);
        let alpha = race.interpolation(fixed.overstep_fraction());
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
}

fn countdown_hud(
    race: Res<Race>,
    session: Option<Res<crate::menu::LobbySession>>,
    mut text: Query<&mut Text, (With<CountdownHud>, Without<RaceHud>)>,
) {
    let label = if session.is_some_and(|s| s.recovering()) {
        "Recovering room · waiting for player majority".to_owned()
    } else {
        race.start_label().unwrap_or_default()
    };
    for mut text in &mut text {
        if text.0 != label {
            text.0.clone_from(&label);
        }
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

fn stage_ground_layers(track: &Track) -> Vec<Vec<u16>> {
    let mut layers = track
        .objects
        .iter()
        .map(|object| coplanar_layers(object.model.polygons()))
        .collect::<Vec<_>>();
    let mut ordered = Vec::new();
    for (object_index, object) in track.objects.iter().enumerate() {
        let polygons = object.model.polygons();
        let local_layers = &layers[object_index];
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
    // ground-shadow artwork therefore follows every supporting surface. Keep
    // each road object together: its asphalt must be able to cover markings
    // on the underlying road, rather than promoting every small marking above
    // every road surface at a junction.
    ordered.sort_by(
        |(a_shadow, a_object, a_polygon, a), (b_shadow, b_object, b_polygon, b)| {
            a_shadow
                .cmp(b_shadow)
                .then_with(|| a_object.cmp(b_object))
                .then_with(|| b.area.total_cmp(&a.area))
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
        layers[object_index][polygon_index] = footprint.layer;
        previous.push(footprint);
    }
    layers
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
        && polygon.vertices.iter().all(|vertex| vertex[1] == first[1])
        && polygon_normal(polygon).is_some_and(|normal| normal.y.abs() > 0.999)
}

fn is_track_surface_polygon(polygon: &nfm_sim::model::Polygon, surface: ModelSurface) -> bool {
    if !surface.includes(polygon) || is_checkpoint_art(polygon) || is_finish_overlay(polygon) {
        return false;
    }

    !is_stage_ground_polygon(polygon)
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

/// Java Medium.newpolys/groundpolys uses irregular octagons at 1200 source
/// units (12 m), with a shaded center and lighter surrounding patch.
/// Here the patches tessellate a single plane: no coplanar overlays, extra
/// materials, or changes to the collision surface.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn scenery_ground_mesh(center: Vec2, size: Vec2, track: &Track) -> Mesh {
    const SPACING: f32 = 12.0;
    let palette = stage_ground_palette(track);
    let min = center - size / 2.0;
    let columns = (size.x / SPACING).ceil().max(1.0) as u32;
    let rows = (size.y / SPACING).ceil().max(1.0) as u32;
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let linear = |rgb: [f32; 3]| {
        Color::srgb(rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0)
            .to_linear()
            .to_f32_array()
    };
    let base = palette.base.map(f32::from);
    // Corners and edge midpoints form a shared boundary between adjacent
    // cells. All boundary vertices use the base color, avoiding grid seams.
    let boundary = [
        Vec2::new(0.0, 0.0),
        Vec2::new(0.0, 0.5),
        Vec2::new(0.0, 1.0),
        Vec2::new(0.5, 1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(1.0, 0.5),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.5, 0.0),
    ];
    for z in 0..rows {
        for x in 0..columns {
            let origin = min + Vec2::new(x as f32, z as f32) * SPACING;
            let noise = |salt| scenery_noise(track.scenery.mountain_seed ^ salt, x, z);
            let patch_center =
                origin + Vec2::new(0.35 + 0.3 * noise(1), 0.35 + 0.3 * noise(2)) * SPACING;
            let edge = boundary.map(|p| origin + p * SPACING);
            let mut outer = edge;
            let mut inner = edge;
            for k in 0..8 {
                let radius = 0.55 + 0.35 * noise(10 + u32::try_from(k).expect("eight corners"));
                outer[k] = patch_center.lerp(edge[k], radius);
                inner[k] = patch_center.lerp(outer[k], 0.6);
            }
            let shade = 0.97 + 0.03 * noise(3);
            let patch = std::array::from_fn(|c| f32::from(palette.patch[c]) * shade);
            let shoulder = std::array::from_fn(|c| f32::midpoint(base[c], patch[c]));
            let mut triangle = |points: [Vec2; 3], rgb: [[f32; 3]; 3]| {
                positions.extend(points.map(|p| [p.x, -0.05, p.y]));
                colors.extend(rgb.map(linear));
            };
            for k in 0..8 {
                let next = (k + 1) % 8;
                for (outside, inside, outside_color, inside_color) in [
                    (edge, outer, base, shoulder),
                    (outer, inner, shoulder, patch),
                ] {
                    triangle(
                        [outside[k], outside[next], inside[next]],
                        [outside_color, outside_color, inside_color],
                    );
                    triangle(
                        [outside[k], inside[next], inside[k]],
                        [outside_color, inside_color, inside_color],
                    );
                }
                triangle([patch_center, inner[k], inner[next]], [patch; 3]);
            }
        }
    }
    // Flat base-colored strips surround the detailed region without
    // stretching its patches or overlapping their coplanar triangles.
    let max = min + Vec2::new(columns as f32, rows as f32) * SPACING;
    let far_min = min - Vec2::splat(20_000.0);
    let far_max = max + Vec2::splat(20_000.0);
    for (lo, hi) in [
        (far_min, Vec2::new(min.x, far_max.y)),
        (Vec2::new(max.x, far_min.y), far_max),
        (Vec2::new(min.x, far_min.y), Vec2::new(max.x, min.y)),
        (Vec2::new(min.x, max.y), Vec2::new(max.x, far_max.y)),
    ] {
        positions.extend([
            [lo.x, -0.05, lo.y],
            [lo.x, -0.05, hi.y],
            [hi.x, -0.05, hi.y],
            [lo.x, -0.05, lo.y],
            [hi.x, -0.05, hi.y],
            [hi.x, -0.05, lo.y],
        ]);
        colors.extend([linear(base); 6]);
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
        // The ridge backdrop is outside gameplay and should not enter every
        // moving-camera shadow cascade.
        bevy::light::NotShadowCaster,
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

fn cleanup(
    mut commands: Commands,
    roots: Query<Entity, (With<RacePresentation>, Without<ChildOf>)>,
    mut camera: ResMut<CameraSettings>,
    mut navigation: ResMut<NavigationSettings>,
) {
    for entity in &roots {
        commands.entity(entity).despawn();
    }
    *camera = CameraSettings::new(camera.view);
    navigation.reset();
    commands.insert_resource(camera::LookInput::default());
    commands.insert_resource(effects::EffectObserver::default());
    commands.remove_resource::<effects::EffectAssets>();
    commands.remove_resource::<announcements::Announcements>();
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
        stage_ground_layers, stage_ground_shadow_color, stage_polygon_footprint, track_mesh,
        weathered_color, wheel_rotation, world_position,
    };

    #[test]
    fn presentation_schedule_initializes_without_a_renderer() {
        let mut app = bevy::prelude::App::new();
        app.add_plugins((bevy::prelude::MinimalPlugins, super::PresentationPlugin));
        app.update();
        let mut cameras = app.world_mut().query_filtered::<(
            &bevy::prelude::Msaa,
            bevy::prelude::Has<bevy::prelude::IsDefaultUiCamera>,
        ), bevy::prelude::With<bevy::prelude::Camera3d>>();
        let (msaa, default_ui) = cameras.single(app.world()).unwrap();
        assert_eq!(*msaa, bevy::prelude::Msaa::Sample4);
        assert!(default_ui);
    }

    #[test]
    fn ldr_camera_keeps_pbr_exposure_without_hdr_postprocessing() {
        let mut app = bevy::prelude::App::new();
        app.insert_resource(super::RenderingSettings::new(false));
        app.add_plugins((bevy::prelude::MinimalPlugins, super::PresentationPlugin));
        app.update();
        let mut cameras = app.world_mut().query_filtered::<(
            bevy::prelude::Has<bevy::camera::Hdr>,
            bevy::prelude::Has<bevy::camera::Exposure>,
            bevy::prelude::Has<bevy::core_pipeline::tonemapping::Tonemapping>,
        ), bevy::prelude::With<bevy::prelude::Camera3d>>();
        let (hdr, exposure, tonemapping) = cameras.single(app.world()).unwrap();
        assert!(!hdr);
        assert!(exposure);
        assert!(tonemapping);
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

        // Tessellators may reorder triangle corners. Inspect the uniquely
        // leftmost authored vertex rather than a particular buffer slot.
        let leftmost = |vertices: Vec<[f32; 3]>| {
            vertices
                .into_iter()
                .min_by(|a, b| a[0].total_cmp(&b[0]))
                .unwrap()
        };
        let before = leftmost(positions(&before));
        let after = leftmost(positions(&after));
        for (actual, expected) in before.into_iter().zip([-1.0, 0.5, -2.0]) {
            assert!((actual - expected).abs() < f32::EPSILON);
        }
        for (actual, expected) in after.into_iter().zip([-0.4, 0.5, -2.0]) {
            assert!((actual - expected).abs() < 1e-6);
        }
        assert!((before[0] - after[0]).abs() > 0.5);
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
        world.init_resource::<super::CarRenderAssets>();
        let car = snapshot.cars[0].clone();
        let model = definition.cars()[0].clone();
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>,
                      mut car_assets: ResMut<super::CarRenderAssets>| {
                    super::spawn_car(
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                        &car,
                        &model,
                        CarPaint::default(),
                        &mut car_assets,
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
        let front = light_material(nfm_sim::model::LightChannel::Front, false);
        let rear = light_material(nfm_sim::model::LightChannel::Rear, false);
        assert_eq!(front.emissive, bevy::color::LinearRgba::BLACK);
        assert_eq!(front.emissive, rear.emissive);
        assert!(
            !front.unlit && !rear.unlit,
            "unlit shaders bypass emissive lighting"
        );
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
        let mesh = super::stage_polygon_mesh_selected(
            model.polygons(),
            None,
            shadow_color,
            None,
            is_stage_ground_polygon,
        );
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
    fn road_artwork_does_not_share_depth_across_materials() {
        use bevy::prelude::Quat;
        for stage in ["1", "2", "3", "16", "26"] {
            let track = nfm_content::Catalog::embedded().stage(stage).unwrap();
            let layers = stage_ground_layers(&track);
            let mut footprints = Vec::new();
            for (object_index, object) in track.objects.iter().enumerate() {
                for (polygon_index, polygon) in object.model.polygons().iter().enumerate() {
                    let horizontal_light = polygon.light != nfm_sim::model::LightChannel::None
                        && polygon
                            .vertices
                            .iter()
                            .all(|v| v[1] == polygon.vertices[0][1]);
                    if !is_stage_ground_polygon(polygon) && !horizontal_light {
                        continue;
                    }
                    let footprint = stage_polygon_footprint(
                        polygon,
                        world_position(object.position),
                        Quat::from_rotation_y((object.yaw as f32).to_radians()),
                        0,
                    );
                    let layer = layers[object_index][polygon_index];
                    footprints.push((object_index, polygon_index, footprint, layer));
                }
            }
            let mut conflicts = 0;
            for (index, (object_a, polygon_a, a, rendered_a)) in footprints.iter().enumerate() {
                for (object_b, polygon_b, b, rendered_b) in &footprints[..index] {
                    if rendered_a == rendered_b && ground_footprints_overlap(a, b) {
                        conflicts += 1;
                        if conflicts <= 5 {
                            println!(
                                "GROUND_CONFLICT stage={stage} a={object_a}/{polygon_a} b={object_b}/{polygon_b} source_heights={}/{} rendered={rendered_a}/{rendered_b}",
                                a.elevation, b.elevation
                            );
                        }
                    }
                }
            }
            println!(
                "GROUND_SUMMARY stage={stage} polygons={} conflicts={conflicts}",
                footprints.len()
            );
            assert_eq!(
                conflicts, 0,
                "stage {stage} has road artwork sharing its support's depth"
            );
        }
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
        let layers = stage_ground_layers(&track);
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
                let mut highest_overlapping_ground = None::<u16>;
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
                            let layer = layers[object_index][polygon_index];
                            highest_overlapping_ground = Some(
                                highest_overlapping_ground
                                    .map_or(layer, |previous| previous.max(layer)),
                            );
                        }
                    }
                }
                let checkpoint_offset = layers[checkpoint_index][checkpoint_polygon_index];
                assert!(
                    highest_overlapping_ground.is_none_or(|layer| checkpoint_offset > layer),
                    "checkpoint {checkpoint_index} ground layer ({checkpoint_offset}) must sort above overlapping stage layers ({highest_overlapping_ground:?})"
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
        let Some(VertexAttributeValues::Float32x3(positions)) =
            first.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("ground needs positions");
        };
        let mut area = 0.0_f64;
        for triangle in positions.as_chunks::<3>().0 {
            let [a, b, c] =
                [triangle[0], triangle[1], triangle[2]].map(bevy::prelude::Vec3::from_array);
            assert!((a.y + 0.05).abs() < 1e-6);
            let normal = (b - a).cross(c - a);
            assert!(
                normal.y > 0.0,
                "all patches face upward without folded triangles"
            );
            area += f64::from(normal.y) / 2.0;
        }
        let side = 17.0_f64 * 12.0 + 40_000.0;
        assert!(
            (area / (side * side) - 1.0).abs() < 1e-6,
            "patch triangles tile the ground without gaps or overlapping layers"
        );
        let values = colors(&first);
        assert!(values.iter().any(|color| {
            color
                .iter()
                .zip(values[0])
                .any(|(a, b)| (a - b).abs() > 1e-6)
        }));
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
