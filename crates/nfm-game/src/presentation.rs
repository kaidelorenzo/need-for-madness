//! Rendering state is disposable; it never feeds back into authoritative physics.
// Bevy system parameters must be passed by value. Model coordinates intentionally
// convert to f32 here; all simulation arithmetic stays in nfm-sim.
#![allow(clippy::needless_pass_by_value, clippy::cast_precision_loss)]
mod camera;
mod car_assets;
mod car_outline;
mod damage_geometry;
pub(crate) use car_outline::CarMaterial;
mod backdrop;
pub(crate) use backdrop::BackdropMaterial;
mod ground;
mod lighting;
mod lights;
mod projected_shadow;
pub(super) use car_assets::CarRenderAssets;
pub(crate) use ground::PreviewGround;
use ground::scenery_ground;
mod wheels;
use wheels::{WheelVisual, wheel_rotation};
mod body_clearance;
mod ground_art;
mod ground_relief;
#[cfg(test)]
mod mesh_audit;
mod model_mesh;
#[cfg(test)]
pub(crate) mod render_test_support;
mod road_material;
use model_mesh::{ModelSurface, car_mesh, has_surface};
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
pub(super) use startup::{PendingPresentation, WaitForRenderer};
pub(crate) use startup::{PreviewGraphics, WaitForPreviewRenderer};
mod effects;
mod network;
mod notices;
pub(crate) use notices::show as show_notice;
mod repair;
mod result;

use crate::race::{Race, RaceSystems};
use bevy::prelude::*;
use bevy::{
    camera::{Exposure, Hdr},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
};
use camera_shake::ImpactShake;
use nfm_sim::{
    definition::CarPaint,
    race::{PlayerId, Track},
};
use std::sync::Arc;

const LEGACY_SCALE: f32 = 0.01;
/// Includes the source backdrop expanded into real world coordinates.
pub(super) const SCENERY_FAR_PLANE: f32 = 20_000.0;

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

#[derive(Resource, PartialEq)]
pub(super) struct RenderingSettings {
    pub(crate) hdr: bool,
    pub(crate) msaa: nfm_config::MsaaSamples,
}

impl RenderingSettings {
    pub(super) const fn new(hdr: bool, msaa: nfm_config::MsaaSamples) -> Self {
        Self { hdr, msaa }
    }
}

impl Default for RenderingSettings {
    fn default() -> Self {
        Self::new(true, nfm_config::MsaaSamples::Two)
    }
}

pub(crate) const fn multisampling(samples: nfm_config::MsaaSamples) -> Msaa {
    match samples {
        nfm_config::MsaaSamples::Off => Msaa::Off,
        nfm_config::MsaaSamples::Two => Msaa::Sample2,
        nfm_config::MsaaSamples::Four => Msaa::Sample4,
    }
}

pub(crate) fn shadow_filter(hdr: bool, samples: Msaa) -> bevy::light::ShadowFilteringMethod {
    // The nearby car shadow cascade covers most road pixels. Use a single
    // hardware-filtered lookup in the lowest-cost display configuration.
    if !hdr && samples == Msaa::Off {
        bevy::light::ShadowFilteringMethod::Hardware2x2
    } else {
        bevy::light::ShadowFilteringMethod::default()
    }
}

impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::menu::theme::Theme>();
        app.init_resource::<crate::input::ControllerInput>();
        app.init_resource::<crate::input::Prompts>()
            .init_resource::<CameraSettings>();
        app.init_resource::<CarRenderAssets>();
        car_outline::install(app);
        navigation::install(app);
        ground_relief::install(app);
        app.add_systems(
            PostUpdate,
            projected_shadow::update
                .before(TransformSystems::Propagate)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
        backdrop::install(app);
        app.init_resource::<Assets<Image>>();
        app.init_resource::<Assets<StageMaterial>>();
        app.init_resource::<camera::LookInput>();
        app.init_resource::<effects::EffectObserver>();
        app.init_resource::<network::DisplayOptions>();
        app.init_resource::<NavigationSettings>();
        app.init_resource::<RenderingSettings>();
        app.add_systems(
            PostUpdate,
            apply_stage_detail
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
        app.init_resource::<crate::race::RaceUi>();
        announcements::install(app);
        startup::install(app);
        install_hud_lifecycle(app);
        app.add_systems(
            Update,
            setup
                .run_if(resource_added::<Race>)
                .after(RaceSystems::Load),
        );
        app.add_systems(
            Update,
            (
                (sync_cars, present, wheels::animate).chain(),
                (effects::emit, effects::animate.after(camera::update)).chain(),
                animate_finish_overlays,
                (camera::controls, camera::update).chain().after(present),
                network::toggle,
                (
                    result::animate.after(crate::menu::theme::apply),
                    standings::update,
                    power::update,
                    announcements::update.run_if(resource_exists::<announcements::Announcements>),
                    network::update,
                    pause::update,
                    countdown_hud,
                )
                    .after(sync_cars)
                    .run_if(hud_visible),
            )
                .after(setup)
                .after(RaceSystems::Load)
                .run_if(resource_exists::<Race>),
        );
        app.add_systems(
            Update,
            (
                show_hud,
                nameplates::spawn.after(sync_cars).run_if(
                    bevy::ecs::schedule::common_conditions::condition_changed_to(true, hud_visible),
                ),
            )
                .after(RaceSystems::Load),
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
                .before(crate::input::PromptFonts)
                .before(bevy::ui::UiSystems::Prepare)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                .run_if(hud_visible),
        );
    }
}

fn install_hud_lifecycle(app: &mut App) {
    // Let Bevy lay out the fixed HUD on the first frame and reuse it at each reveal.
    app.add_systems(
        Startup,
        (
            initialize_camera,
            setup_hud,
            car_assets::setup_tire.run_if(resource_exists::<Assets<StandardMaterial>>),
        ),
    );
    app.add_systems(
        OnEnter(crate::race::RacePhase::Menu),
        (cleanup, network::reset_notice, result::reset).in_set(crate::menu::MenuSetup::Cleanup),
    );
    app.add_systems(PostStartup, (pause::spawn, result::warm_detail));
    // Sample the backlog before this frame submits its batch of physics ticks.
    app.add_systems(PreUpdate, notices::simulation.after(RaceSystems::Network));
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
    wreck: bool,
    polygons: std::sync::Arc<[nfm_sim::model::Polygon]>,
    wear: std::sync::Arc<Vec<nfm_sim::legacy_physics::FaceWear>>,
    meshes: [Option<Handle<Mesh>>; ModelSurface::COUNT],
    pending: Option<bevy::tasks::Task<damage_geometry::Prepared>>,
}

#[derive(Component)]
pub(super) struct RaceHud;
/// Additional UI roots hidden by the minimum-window-size policy.
#[derive(Component)]
pub(super) struct AuxiliaryHud;
#[derive(Component)]
pub(super) struct CountdownHud;
#[derive(Component)]
pub(crate) struct RaceHudLayer;
/// The menu has already drawn the complete offline grid for this definition.
#[derive(Resource)]
pub(crate) struct GridHandoff(pub [u8; 32]);
/// Camera-relative stars; cloud and mountain geometry stays in world space.
#[derive(Component)]
struct AtmosphereAnchor;

#[allow(clippy::too_many_arguments, reason = "Bevy system resources")]
pub(super) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    track: Res<Track>,
    mut stage_materials: ResMut<Assets<StageMaterial>>,
    mut backdrop_materials: ResMut<Assets<BackdropMaterial>>,
    race: Res<Race>,
    camera: Single<Entity, With<RaceCamera>>,
    (mut prepared, grid): (Option<ResMut<PreparedRace>>, Option<Res<GridHandoff>>),
) {
    if grid.is_none() {
        spawn_world_with_geometry(
            &mut commands,
            &mut meshes,
            &mut images,
            &mut materials,
            &mut stage_materials,
            &mut backdrop_materials,
            &track,
            prepared.as_mut().and_then(|prepared| prepared.track.take()),
        );
    }
    configure_camera(&mut commands, *camera, &track);
    commands
        .entity(*camera)
        .insert((RaceCamera::default(), ImpactShake::default()));
    effects::prepare(&mut commands, &mut meshes, &mut materials, &race.definition);
    commands.init_resource::<announcements::Announcements>();
}

fn hud_visible(
    race: Option<Res<Race>>,
    grid: Option<Res<GridHandoff>>,
    phase: Option<Res<State<crate::race::RacePhase>>>,
) -> bool {
    race.is_some()
        && (grid.is_none()
            || phase.is_some_and(|phase| *phase.get() == crate::race::RacePhase::Racing))
}

fn show_hud(
    race: Option<Res<Race>>,
    grid: Option<Res<GridHandoff>>,
    phase: Option<Res<State<crate::race::RacePhase>>>,
    mut layers: Query<&mut Visibility, With<RaceHudLayer>>,
) {
    let visibility = if hud_visible(race, grid, phase) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut layer in &mut layers {
        layer.set_if_neq(visibility);
    }
}

fn setup_hud(mut commands: Commands, mut arrows: ResMut<Assets<navigation::ArrowMaterial>>) {
    commands
        .spawn((
            RaceHudLayer,
            Visibility::Hidden,
            bevy::picking::Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Text::new(""),
                CountdownHud,
                TextFont::from_font_size(startup::glyphs::COUNTDOWN_SIZE),
                startup::glyphs::HINTING,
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
            hud::spawn(root);
            notices::spawn(root);
            announcements::spawn(root);
            navigation::spawn(root, &mut arrows);
            power::spawn(root);
            result::prepare(root);
        });
}

#[derive(Component)]
struct StageVisual;

/// Groups perimeter and decorative scenery, including the relief batch's overview faces.
#[derive(Component)]
pub(super) struct OverviewScenery;

#[derive(Component)]
struct SkyScenery;

#[derive(Component)]
struct StageSun;

fn apply_stage_detail(
    settings: Option<Res<crate::menu::settings::Values>>,
    mut suns: Query<&mut DirectionalLight, With<StageSun>>,
    mut scenery: Query<&mut Visibility, With<SkyScenery>>,
) {
    let Some(settings) = settings else { return };
    let maps = settings.display.car_shadows
        && settings.display.track_lighting == nfm_config::TrackLighting::Full;
    for mut sun in &mut suns {
        if sun.shadow_maps_enabled != maps {
            sun.shadow_maps_enabled = maps;
        }
    }
    let visibility = if settings.display.backdrop {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut item in &mut scenery {
        item.set_if_neq(visibility);
    }
}

#[expect(clippy::too_many_arguments, reason = "shared render asset collections")]
pub(super) fn spawn_world_with_geometry(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    stage_materials: &mut Assets<StageMaterial>,
    backdrop_materials: &mut Assets<BackdropMaterial>,
    track: &Track,
    geometry: Option<TrackGeometry>,
) -> Entity {
    let mut geometry = geometry.unwrap_or_else(|| TrackGeometry::prepare(track));
    let backdrop = geometry.backdrop.take().expect("prepared backdrop");
    set_stage_sky(commands, track);
    commands
        .spawn((
            StageVisual,
            projected_shadow::Receivers::new(track),
            RacePresentation,
            Name::new("Stage"),
            Transform::default(),
            Visibility::default(),
        ))
        .with_children(|children| {
            backdrop.spawn(children, meshes, backdrop_materials);
            effects::sky::spawn(children, meshes, stage_materials, track);
            spawn_track(
                children,
                meshes,
                images,
                materials,
                stage_materials,
                track,
                Some(geometry),
            );

            repair::spawn(children, meshes, materials, track);
            children.spawn((
                StageSun,
                DirectionalLight {
                    illuminance: lighting::SUN_LUX,
                    shadow_maps_enabled: true,
                    ..default()
                },
                // Static scenery never casts into this map; one nearby cascade
                // is enough for the seven cars and avoids rendering the same
                // dynamic geometry into several long-distance cascades.
                bevy::light::CascadeShadowConfigBuilder {
                    num_cascades: 1,
                    maximum_distance: 60.0,
                    ..default()
                }
                .build(),
                Transform::from_translation(lighting::SUN).looking_at(Vec3::ZERO, Vec3::Y),
            ));
        })
        .id()
}

pub(super) fn set_stage_sky(commands: &mut Commands, track: &Track) {
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    commands.insert_resource(ClearColor(Color::srgb_u8(sky[0], sky[1], sky[2])));
}

fn initialize_camera(mut commands: Commands, rendering: Res<RenderingSettings>) {
    // Camera lifetime belongs to the application, not to any preview or race scene.
    spawn_camera(
        &mut commands,
        &Track::default(),
        rendering.hdr,
        rendering.msaa,
    );
}
pub(super) fn configure_camera(commands: &mut Commands, camera: Entity, track: &Track) {
    commands.entity(camera).insert((
        stage_fog(track),
        stage_ambient_light(track),
        Projection::Perspective(PerspectiveProjection {
            far: SCENERY_FAR_PLANE,
            ..default()
        }),
    ));
}
fn stage_ambient_light(track: &Track) -> AmbientLight {
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    AmbientLight {
        color: Color::srgb_u8(sky[0], sky[1], sky[2]),
        // Balance sky fill against the reduced sun to soften face contrast.
        brightness: 5000.0,
        ..default()
    }
}
fn spawn_camera(
    commands: &mut Commands,
    track: &Track,
    hdr: bool,
    msaa: nfm_config::MsaaSamples,
) -> Entity {
    let mut camera = commands.spawn((
        Camera3d::default(),
        IsDefaultUiCamera,
        bevy::camera::visibility::RenderLayers::default(),
        // Native 2880x1920 already provides dense edge sampling. Four samples
        // multiplied the full HDR scene/resolve cost enough to miss 120 Hz;
        // two retain multisample smoothing with measured frame-time headroom.
        multisampling(msaa),
        // LDR applies the same display transform inside material shaders;
        // HDR applies it after rendering to its floating-point target.
        Exposure::OVERCAST,
        // Bevy's game-oriented default preserves input colors where highlight
        // compression is unnecessary. AgX washed out the authored car palette.
        Tonemapping::TonyMcMapface,
        DebandDither::Enabled,
        // Sky-tinted fill keeps shadow detail visible at the outdoor exposure.
        stage_ambient_light(track),
        stage_fog(track),
        RaceCamera::default(),
        bevy::audio::SpatialListener::new(0.4),
        ImpactShake::default(),
        Transform::from_xyz(-3.0, 6.0, -12.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    camera.insert(shadow_filter(hdr, multisampling(msaa)));
    if hdr {
        // Keep scene lighting in a floating-point target until the display transform.
        camera.insert(Hdr);
    }
    camera.id()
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
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    stage_materials: &mut Assets<StageMaterial>,
    track: &Track,
    geometry: Option<TrackGeometry>,
) {
    if !track.objects.is_empty() {
        geometry
            .unwrap_or_else(|| TrackGeometry::prepare(track))
            .spawn(commands, meshes, images, materials, stage_materials);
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
    mut materials: (
        ResMut<Assets<StandardMaterial>>,
        ResMut<Assets<CarMaterial>>,
    ),
    mut prepared: Option<ResMut<PreparedRace>>,
) {
    if let Some(prepared) = &mut prepared {
        car_assets.install_wheels(&mut meshes, std::mem::take(&mut prepared.wheels));
    }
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
            spawn_prepared_car(
                &mut commands,
                &mut meshes,
                (&mut materials.0, &mut materials.1),
                car,
                &race.definition.cars()[usize::from(car.id.0)],
                race.definition.paint(car.id),
                &mut car_assets,
                prepared.as_mut().and_then(|prepared| {
                    prepared
                        .cars
                        .get_mut(usize::from(car.id.0))
                        .and_then(Option::take)
                }),
            );
        }
    }
    if prepared.is_some() {
        commands.remove_resource::<PreparedRace>();
    }
}

/// Geometry generated alongside the simulation on the existing loading worker.
#[derive(Resource)]
pub(super) struct PreparedRace {
    track: Option<TrackGeometry>,
    cars: Vec<Option<PreparedCar>>,
    wheels: car_assets::PreparedWheels,
}

impl PreparedRace {
    pub(super) fn new(track: TrackGeometry, race: &Race) -> Self {
        let mut wheels = car_assets::PreparedWheels::default();
        let cars = race
            .current
            .cars
            .iter()
            .map(|car| {
                let slot = usize::from(car.id.0);
                let rims = race.definition.cars()[slot].model().rim_style();
                for wheel in car.wheels.iter() {
                    wheels.add(wheel, rims);
                }
                Some(PreparedCar::new(car, race.definition.paint(car.id)))
            })
            .collect();
        Self {
            track: Some(track),
            cars,
            wheels,
        }
    }
}

/// Render data for the complete offline preview lineup, built with its roster.
pub(super) struct PreparedGrid {
    cars: Vec<(nfm_sim::race::CarSnapshot, PreparedCar)>,
    wheels: car_assets::PreparedWheels,
}

impl PreparedGrid {
    pub(super) fn new(definition: &nfm_sim::definition::RaceDefinition) -> Self {
        let mut wheels = car_assets::PreparedWheels::default();
        let cars = definition
            .cars()
            .iter()
            .enumerate()
            .map(|(slot, model)| {
                let id = PlayerId(u8::try_from(slot).expect("validated roster"));
                let car = nfm_sim::race::CarSnapshot::on_grid(
                    definition.track(),
                    model,
                    id,
                    definition.players(),
                );
                for wheel in car.wheels.iter() {
                    wheels.add(wheel, model.model().rim_style());
                }
                let prepared = PreparedCar::new(&car, definition.paint(id));
                (car, prepared)
            })
            .collect();
        Self { cars, wheels }
    }

    pub(super) fn install(
        self,
        assets: &mut CarRenderAssets,
        meshes: &mut Assets<Mesh>,
    ) -> std::vec::IntoIter<(nfm_sim::race::CarSnapshot, PreparedCar)> {
        assets.install_wheels(meshes, self.wheels);
        self.cars.into_iter()
    }
}

pub(super) struct PreparedCar {
    polygons: Arc<[nfm_sim::model::Polygon]>,
    wear: Arc<Vec<nfm_sim::legacy_physics::FaceWear>>,
    surfaces: [Option<Mesh>; ModelSurface::COUNT],
}

impl PreparedCar {
    fn new(car: &nfm_sim::race::CarSnapshot, paint: CarPaint) -> Self {
        Self {
            polygons: car.body.polygons.clone(),
            wear: car.physics.face_wear.clone(),
            surfaces: build_car_surfaces(&car.body.polygons, Some(paint), &car.physics.face_wear),
        }
    }
}

pub(super) fn spawn_car(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: (&mut Assets<StandardMaterial>, &mut Assets<CarMaterial>),
    snapshot: &nfm_sim::race::CarSnapshot,
    definition: &nfm_sim::car::CarDefinition,
    paint: CarPaint,
    assets: &mut CarRenderAssets,
) -> Entity {
    spawn_prepared_car(
        commands, meshes, materials, snapshot, definition, paint, assets, None,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "car scene installation uses shared asset collections"
)]
pub(super) fn spawn_prepared_car(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: (&mut Assets<StandardMaterial>, &mut Assets<CarMaterial>),
    snapshot: &nfm_sim::race::CarSnapshot,
    definition: &nfm_sim::car::CarDefinition,
    paint: CarPaint,
    assets: &mut CarRenderAssets,
    prepared: Option<PreparedCar>,
) -> Entity {
    let rims = definition.model().rim_style();
    let semantics = definition.model().semantics();
    let car_assets::CarMaterials {
        surfaces: surface_materials,
        tire,
        rim,
    } = assets.materials((materials.0, materials.1), rims);
    let shadow = semantics.casts_shadow.then(|| {
        assets
            .shadow
            .get_or_insert_with(|| projected_shadow::AssetsCache::new(meshes, materials.0))
            .clone()
    });
    let polygons = snapshot.body.polygons.clone();
    let surfaces = prepared
        .filter(|prepared| {
            Arc::ptr_eq(&prepared.polygons, &polygons)
                && Arc::ptr_eq(&prepared.wear, &snapshot.physics.face_wear)
        })
        .map_or_else(
            || build_car_surfaces(&polygons, Some(paint), &snapshot.physics.face_wear),
            |prepared| prepared.surfaces,
        );
    let surface_meshes = surfaces.map(|mesh| mesh.map(|mesh| meshes.add(mesh)));
    commands
        .spawn((
            CarVisual(snapshot.id),
            RacePresentation,
            VisualModel {
                wreck: false,
                polygons,
                wear: snapshot.physics.face_wear.clone(),
                meshes: surface_meshes.clone(),
                pending: None,
            },
            interpolated_transform(snapshot, snapshot, 1.0),
            Visibility::default(),
        ))
        .with_children(|car| {
            if let Some(shadow) = shadow {
                shadow.spawn(car, &snapshot.wheels);
            }
            spawn_car_surfaces(
                car,
                surface_meshes,
                surface_materials,
                semantics.casts_shadow,
            );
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
    surface_materials: [Handle<CarMaterial>; ModelSurface::COUNT],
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

fn build_car_surfaces(
    polygons: &[nfm_sim::model::Polygon],
    paint: Option<CarPaint>,
    wear: &[nfm_sim::legacy_physics::FaceWear],
) -> [Option<Mesh>; ModelSurface::COUNT] {
    ModelSurface::ALL.map(|surface| {
        has_surface(polygons, surface).then(|| car_mesh(polygons, paint, surface, wear))
    })
}

fn car_surface_materials(
    materials: &mut Assets<CarMaterial>,
) -> [Handle<CarMaterial>; ModelSurface::COUNT] {
    [
        car_material(),
        glass_material(),
        light_material(nfm_sim::model::LightChannel::Front, false),
        light_material(nfm_sim::model::LightChannel::Rear, false),
    ]
    .map(|base| {
        materials.add(CarMaterial {
            base,
            extension: default(),
        })
    })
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

fn physical_position(car: &nfm_sim::race::CarSnapshot) -> Vec3 {
    Vec3::from_array(car.continuous_world_position()) * LEGACY_SCALE
}
fn position(car: &nfm_sim::race::CarSnapshot) -> Vec3 {
    physical_position(car) + Vec3::Y * body_clearance::contact_offset(car)
}
// Camera tracking retains its existing interpolated chassis/rocking position.
// The extra floor clearance below belongs to the rendered model pose.
fn interpolated_position(
    previous: &nfm_sim::race::CarSnapshot,
    current: &nfm_sim::race::CarSnapshot,
    alpha: f32,
) -> Vec3 {
    position(previous).lerp(position(current), alpha)
}
fn interpolated_transform(
    previous: &nfm_sim::race::CarSnapshot,
    current: &nfm_sim::race::CarSnapshot,
    alpha: f32,
) -> Transform {
    let mut visual = Transform::from_translation(interpolated_position(previous, current, alpha))
        .with_rotation(rotation(previous).slerp(rotation(current), alpha));
    let physical = Transform::from_translation(
        physical_position(previous).lerp(physical_position(current), alpha),
    )
    .with_rotation(physical_rotation(previous).slerp(physical_rotation(current), alpha));
    let steering = previous.body.wxz + (current.body.wxz - previous.body.wxz) * alpha;
    let body_lift = body_clearance::floor_offset(&current.body.polygons, &physical, &visual);
    let tire_lift =
        body_clearance::tire_floor_offset(&current.wheels, steering, &physical, &visual);
    visual.translation.y += body_lift.max(tire_lift);
    visual
}

fn physical_rotation(car: &nfm_sim::race::CarSnapshot) -> Quat {
    Quat::from_rotation_y(car.body.xz.to_radians())
        * Quat::from_rotation_x(car.physics.pzy.to_radians())
        * Quat::from_rotation_z((-car.physics.pxy).to_radians())
}
fn rotation(car: &nfm_sim::race::CarSnapshot) -> Quat {
    let [yaw, pitch, roll] = car.continuous_world_angles();
    Quat::from_rotation_y(yaw.to_radians())
        * Quat::from_rotation_x(pitch.to_radians())
        * Quat::from_rotation_z(roll.to_radians())
}
pub(super) fn present(
    race: Res<Race>,
    mut cars: Query<(&CarVisual, &mut Transform, &mut VisualModel), Without<WheelVisual>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: Query<
        (&Mesh3d, &mut Visibility, &mut MeshMaterial3d<CarMaterial>),
        With<CarSurface>,
    >,
    mut cache: ResMut<CarRenderAssets>,
    mut materials: ResMut<Assets<CarMaterial>>,
) {
    for (visual, mut transform, mut model) in &mut cars {
        let id = usize::from(visual.0.0);
        let Some(new) = race.current.cars.get(id) else {
            continue;
        };
        let old = race.previous.cars.get(id).unwrap_or(new);
        let alpha = race.interpolation();
        let pose = interpolated_transform(old, new, alpha);
        transform.translation = pose.translation;
        transform.rotation = pose.rotation;
        damage_geometry::update(
            &mut model,
            new,
            &race.definition,
            &mut meshes,
            &mut surfaces,
            &mut cache,
            &mut materials,
        );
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
    stage_cars: Query<(Entity, &ChildOf), With<CarVisual>>,
    mut finish_overlays: Query<&mut Visibility, With<FinishOverlay>>,
    retained: Option<Res<crate::menu::RetainedStage>>,
    mut camera: ResMut<CameraSettings>,
    mut navigation: ResMut<NavigationSettings>,
) {
    for entity in &roots {
        if retained
            .as_ref()
            .is_some_and(|retained| retained.root == entity)
        {
            commands.entity(entity).insert(Visibility::Hidden);
            for (car, parent) in &stage_cars {
                if parent.parent() == entity {
                    commands.entity(car).despawn();
                }
            }
            for mut overlay in &mut finish_overlays {
                overlay.set_if_neq(Visibility::Hidden);
            }
        } else {
            commands.entity(entity).despawn();
        }
    }
    *camera = CameraSettings::new(camera.view);
    navigation.reset();
    commands.insert_resource(camera::LookInput::default());
    commands.insert_resource(effects::EffectObserver::default());
    commands.remove_resource::<effects::EffectAssets>();
    commands.remove_resource::<announcements::Announcements>();
}

#[cfg(test)]
mod tests;
