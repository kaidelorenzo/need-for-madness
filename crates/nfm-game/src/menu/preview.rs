//! Asset loading and disposable scene ownership; no simulation is advanced here.
// Renderer coordinates intentionally convert authored integer units to f32.
#![allow(clippy::cast_precision_loss)]
pub(super) mod roster;

use super::{
    PreviewStatus, Selection,
    camera::{Framing, PreviewCamera},
};
use crate::{
    content::{CarAsset, StageAsset},
    presentation,
    race::startup::{GridPreparation, OfflinePreload},
};
use bevy::{
    asset::{DependencyLoadState, LoadState, RecursiveDependencyLoadState},
    ecs::system::SystemParam,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use nfm_sim::{
    race::{CarSnapshot, PlayerId, Track},
    roster::PlayerCount,
};
use std::sync::Arc;

#[derive(Resource)]
pub(super) struct PreloadedCars(Vec<Handle<CarAsset>>);

pub(super) fn preload_cars(
    mut commands: Commands,
    server: Res<AssetServer>,
    library: Res<super::library::Library>,
    page: Res<super::Page>,
    preloaded: Option<Res<PreloadedCars>>,
) {
    if (preloaded.is_some() && !library.is_changed())
        || (preloaded.is_none()
            && !matches!(
                *page,
                super::Page::Tracks
                    | super::Page::Cars
                    | super::Page::Lobby
                    | super::Page::Starting
            ))
    {
        return;
    }
    commands.insert_resource(PreloadedCars(
        (0..library.cars.len())
            .map(|index| server.load(library.car_path(index)))
            .collect(),
    ));
}

#[derive(Resource)]
pub(super) struct Pending {
    selection: Selection,
    stage: Handle<StageAsset>,
    car: Handle<CarAsset>,
}
/// One worker at a time: rapid browsing coalesces to the newest Pending selection.
#[derive(Resource)]
pub(super) struct Building {
    selection: Selection,
    task: Task<Result<Prepared, String>>,
}

#[cfg(test)]
impl Building {
    pub(super) fn finished(&self) -> bool {
        self.task.is_finished()
    }
}

struct Prepared {
    track: Track,
    revision: Arc<()>,
    car: Arc<nfm_sim::car::CarDefinition>,
    snapshot: nfm_sim::race::CarSnapshot,
    geometry: StageGeometry,
}

enum StageGeometry {
    Installed,
    Retained(Entity),
    New(Box<presentation::TrackGeometry>),
}

fn prepare(
    selection: Selection,
    track: Track,
    revision: Arc<()>,
    car: Arc<nfm_sim::car::CarDefinition>,
) -> Result<Prepared, String> {
    let options = nfm_content::RaceOptions {
        stage: (selection.stage + 1).to_string(),
        ..default()
    };
    let definition = options
        .assemble(track, vec![car.clone()], PlayerCount::default())
        .map_err(|error| error.to_string())?;
    // Construct the seeded grid pose only; browsing never steps physics.
    let snapshot = CarSnapshot::on_grid(
        definition.track(),
        &car,
        PlayerId(0),
        PlayerCount::default(),
    );
    let track = definition.track().clone();
    let geometry = StageGeometry::New(Box::new(presentation::TrackGeometry::prepare_preview(
        &track,
    )));
    Ok(Prepared {
        track,
        revision,
        car,
        snapshot,
        geometry,
    })
}
#[derive(Resource)]
pub(super) struct Scene {
    pub(super) selection: Selection,
    pub(super) original_paint: nfm_sim::definition::CarPaint,
    stage_asset: Handle<StageAsset>,
    stage_revision: Arc<()>,
    pub(super) root: Entity,
    pub(super) car: Entity,
    pub(super) camera: Entity,
    pub framing: Framing,
    pub(super) lineup: bool,
    pub(super) grid: Option<[u8; 32]>,
    other_cars: Vec<Entity>,
    roster: Option<Vec<(u64, nfm_sim::player::PlayerSelection)>>,
}

/// The offline race uses this preview's stage until the menu reclaims or discards it.
#[derive(Resource)]
pub(crate) struct RetainedStage {
    pub(crate) root: Entity,
    asset: Handle<StageAsset>,
    revision: Arc<()>,
}

impl RetainedStage {
    pub(super) fn discard(&self, commands: &mut Commands) {
        commands.entity(self.root).despawn();
        commands.remove_resource::<Self>();
    }
}

#[derive(SystemParam)]
pub(super) struct RequestContext<'w, 's> {
    graphics: Option<Res<'w, presentation::PreviewGraphics>>,
    retained: Option<Res<'w, RetainedStage>>,
    library: Res<'w, super::library::Library>,
    browser: Res<'w, super::browse::Browser>,
    campaigns: Res<'w, super::campaign::Campaigns>,
    network: Res<'w, super::network::NetworkMenu>,
    page: Res<'w, super::Page>,
    previous: Local<
        's,
        Option<(
            super::Page,
            super::browse::TrackGroup,
            super::browse::CarGroup,
        )>,
    >,
}
pub(super) fn request(
    mut commands: Commands,
    selection: Res<Selection>,
    server: Res<AssetServer>,
    scene: Option<Res<Scene>>,
    pending: Option<Res<Pending>>,
    mut status: ResMut<PreviewStatus>,
    context: RequestContext,
) {
    let RequestContext {
        library,
        browser,
        campaigns,
        network,
        page,
        mut previous,
        graphics,
        retained,
    } = context;
    let (track, car) = browser.groups();
    let key = (*page, track, car);
    let changed = *previous != Some(key);
    *previous = Some(key);
    if browser.empty(*page, &library, &campaigns, network.choice) {
        if let Some(retained) = retained {
            retained.discard(&mut commands);
        }
        if let Some(scene) = &scene {
            commands.entity(scene.root).insert(Visibility::Hidden);
        }
        commands.remove_resource::<Pending>();
        commands.remove_resource::<Building>();
        *status = PreviewStatus::Failed(
            if *page == super::Page::Cars {
                "No custom cars found"
            } else {
                "No custom tracks found"
            }
            .into(),
        );
        return;
    }
    if !selection.is_changed() && !changed {
        return;
    }
    if selection.stage >= library.stages.len() || selection.car >= library.cars.len() {
        *status = PreviewStatus::Failed("Unknown track or car".into());
        return;
    }
    if let Some(scene) = &scene {
        if scene.selection == *selection {
            // Returning to the installed preview cancels obsolete background work.
            commands.entity(scene.root).insert(Visibility::Inherited);
            commands.remove_resource::<Pending>();
            commands.remove_resource::<Building>();
            *status = if graphics.is_some() {
                PreviewStatus::Loading
            } else {
                PreviewStatus::Ready
            };
            return;
        }
        // A new track needs a placeholder. Car/paint changes retain the stage
        // and old car until their replacement is ready to install atomically.
        commands
            .entity(scene.root)
            .insert(if scene.selection.stage == selection.stage {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
    }
    if pending.is_some_and(|pending| pending.selection == *selection) {
        return;
    }
    let stage = scene
        .as_ref()
        .filter(|scene| scene.selection.stage == selection.stage)
        .map_or_else(
            || server.load(library.stage_path(selection.stage)),
            |scene| scene.stage_asset.clone(),
        );
    if let Some(retained) = retained
        && retained.asset != stage
    {
        retained.discard(&mut commands);
    }
    let car = server.load(library.car_path(selection.car));
    debug!(stage = ?stage.path(), car = ?car.path(), "Track preview requested");
    commands.insert_resource(Pending {
        selection: *selection,
        stage,
        car,
    });
    *status = PreviewStatus::Loading;
}
#[derive(SystemParam)]
pub(super) struct PreviewRender<'w, 's> {
    first_frame: Option<Res<'w, super::preview_boot::FirstMenuFrame>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    car_materials: ResMut<'w, Assets<presentation::CarMaterial>>,
    stage_materials: ResMut<'w, Assets<presentation::StageMaterial>>,
    backdrop_materials: ResMut<'w, Assets<presentation::BackdropMaterial>>,
    car_assets: ResMut<'w, presentation::CarRenderAssets>,
    camera: Single<'w, 's, Entity, With<presentation::RaceCamera>>,
    ground: Query<'w, 's, &'static presentation::PreviewGround>,
}
#[derive(SystemParam)]
pub(super) struct LoadWork<'w> {
    pending: Option<Res<'w, Pending>>,
    building: Option<ResMut<'w, Building>>,
    existing: Option<Res<'w, Scene>>,
    retained: Option<Res<'w, RetainedStage>>,
    wait_for_renderer: Option<Res<'w, presentation::WaitForPreviewRenderer>>,
    graphics: Option<Res<'w, presentation::PreviewGraphics>>,
}

pub(super) fn load(
    mut commands: Commands,
    work: LoadWork,
    server: Res<AssetServer>,
    assets: (Res<Assets<StageAsset>>, Res<Assets<CarAsset>>),
    mut render: PreviewRender,
    mut status: ResMut<PreviewStatus>,
) {
    let LoadWork {
        pending,
        building,
        existing,
        retained,
        wait_for_renderer,
        graphics,
    } = work;
    let Some(pending) = pending else {
        return;
    };
    let stage = assets.0.get(&pending.stage);
    let car = assets.1.get(&pending.car);
    if let Some(stage) = stage {
        commands.insert_resource(crate::audio::StageSong(stage.music.clone()));
        let installed = existing.as_ref().is_some_and(|scene| {
            scene.stage_asset == pending.stage
                && Arc::ptr_eq(&scene.stage_revision, &stage.revision)
        });
        let retained_root = retained.and_then(|retained| {
            if retained.asset == pending.stage && Arc::ptr_eq(&retained.revision, &stage.revision) {
                Some(retained.root)
            } else {
                retained.discard(&mut commands);
                None
            }
        });
        // A prepared stage only needs a fresh car and grid pose.
        if let Some(car) = car
            && (installed || retained_root.is_some())
        {
            let geometry = retained_root.map_or(StageGeometry::Installed, StageGeometry::Retained);
            let root = install(
                &mut commands,
                &mut render,
                existing.as_deref(),
                pending.selection,
                pending.stage.clone(),
                Prepared {
                    track: stage.track.clone(),
                    revision: stage.revision.clone(),
                    car: car.0.clone(),
                    snapshot: CarSnapshot::on_grid(
                        &stage.track,
                        &car.0,
                        PlayerId(0),
                        PlayerCount::default(),
                    ),
                    geometry,
                },
            );
            commands.remove_resource::<Building>();
            if retained_root.is_some() {
                commands.remove_resource::<RetainedStage>();
            }
            let wait = if installed {
                graphics.is_some()
            } else {
                wait_for_renderer.is_some()
            };
            finish_install(&mut commands, &mut status, wait, root);
            return;
        }
    }
    let Some(mut building) = building else {
        start_build(
            &mut commands,
            &server,
            &pending,
            stage.zip(car),
            &mut status,
        );
        return;
    };
    // The worker can build geometry during the first draw, but publishing it
    // would put all of its renderer uploads ahead of the loading UI.
    if render
        .first_frame
        .as_ref()
        .is_some_and(|frame| !frame.submitted())
    {
        return;
    }
    let Some(prepared) = finished_build(&mut commands, &mut building, &pending, stage, &mut status)
    else {
        return;
    };
    let root = install(
        &mut commands,
        &mut render,
        existing.as_deref(),
        pending.selection,
        pending.stage.clone(),
        prepared,
    );
    finish_install(
        &mut commands,
        &mut status,
        wait_for_renderer.is_some(),
        root,
    );
}

fn finished_build(
    commands: &mut Commands,
    building: &mut Building,
    pending: &Pending,
    stage: Option<&StageAsset>,
    status: &mut PreviewStatus,
) -> Option<Prepared> {
    let result = check_ready(&mut building.task)?;
    commands.remove_resource::<Building>();
    if building.selection != pending.selection {
        // A newer selection arrived while this worker ran. Never install stale geometry.
        return None;
    }
    let prepared = match result {
        Ok(prepared) => prepared,
        Err(error) => {
            *status = PreviewStatus::Failed(error);
            commands.remove_resource::<Pending>();
            return None;
        }
    };
    if stage.is_none_or(|stage| !Arc::ptr_eq(&prepared.revision, &stage.revision)) {
        return None;
    }
    Some(prepared)
}

fn start_build(
    commands: &mut Commands,
    server: &AssetServer,
    pending: &Pending,
    assets: Option<(&StageAsset, &CarAsset)>,
    status: &mut PreviewStatus,
) {
    for id in [pending.stage.id().untyped(), pending.car.id().untyped()] {
        let Some(load_states) = server.get_load_states(id) else {
            return;
        };
        let error = match load_states {
            (LoadState::Failed(error), _, _)
            | (_, DependencyLoadState::Failed(error), _)
            | (_, _, RecursiveDependencyLoadState::Failed(error)) => error,
            (
                LoadState::Loaded,
                DependencyLoadState::Loaded,
                RecursiveDependencyLoadState::Loaded,
            ) => {
                continue;
            }
            _ => return,
        };
        *status = PreviewStatus::Failed(error.to_string());
        commands.remove_resource::<Pending>();
        return;
    }
    let Some((stage, car)) = assets else {
        return;
    };
    debug!(stage = ?pending.stage.path(), "Track preview assets loaded, preparing geometry");
    let selection = pending.selection;
    let track = stage.track.clone();
    let revision = stage.revision.clone();
    let car = car.0.clone();
    commands.insert_resource(Building {
        selection,
        task: AsyncComputeTaskPool::get()
            .spawn(async move { prepare(selection, track, revision, car) }),
    });
}

fn finish_install(commands: &mut Commands, status: &mut PreviewStatus, wait: bool, root: Entity) {
    debug!(wait_for_renderer = wait, "Track preview scene installed");
    if wait {
        commands.insert_resource(presentation::PreviewGraphics(
            presentation::PendingPresentation::default(),
            root,
        ));
    } else {
        *status = PreviewStatus::Ready;
    }
}

pub(super) fn finish_graphics(
    mut commands: Commands,
    graphics: Res<presentation::PreviewGraphics>,
    scene: Res<Scene>,
    selection: Res<Selection>,
    visibility: Query<&Visibility>,
    mut status: ResMut<PreviewStatus>,
) {
    if scene.selection.stage != selection.stage
        || visibility
            .get(scene.root)
            .is_ok_and(|visibility| *visibility == Visibility::Hidden)
    {
        return;
    }
    if let Some(error) = graphics.error() {
        warn!(%error, "Track preview graphics failed");
        *status = PreviewStatus::Failed(error);
        commands.entity(scene.root).despawn();
        commands.remove_resource::<Scene>();
    } else if graphics.0.ready() {
        debug!("Track preview graphics ready");
        *status = PreviewStatus::Ready;
    } else {
        return;
    }
    commands.remove_resource::<presentation::PreviewGraphics>();
}
fn install(
    commands: &mut Commands,
    render: &mut PreviewRender,
    existing: Option<&Scene>,
    selection: Selection,
    stage_asset: Handle<StageAsset>,
    prepared: Prepared,
) -> Entity {
    let PreviewRender {
        meshes,
        images,
        materials,
        stage_materials,
        backdrop_materials,
        car_materials,
        car_assets,
        camera,
        ground,
        ..
    } = render;
    let camera = **camera;
    let Prepared {
        track,
        revision,
        car,
        snapshot,
        geometry,
    } = prepared;
    let track = &track;
    let snapshot = &snapshot;
    let reuse_track = matches!(geometry, StageGeometry::Installed);
    let root = match geometry {
        StageGeometry::Installed => {
            let scene = existing.expect("car changes reuse an installed track");
            commands.entity(scene.car).despawn();
            for &entity in &scene.other_cars {
                commands.entity(entity).despawn();
            }
            scene.root
        }
        StageGeometry::Retained(root) => {
            presentation::set_stage_sky(commands, track);
            if let Ok(ground) = ground.get(root) {
                ground.show_preview(commands);
            }
            root
        }
        StageGeometry::New(geometry) => {
            if let Some(scene) = existing {
                commands.entity(scene.root).despawn();
            }
            presentation::spawn_world_with_geometry(
                commands,
                meshes,
                images,
                materials,
                stage_materials,
                backdrop_materials,
                track,
                Some(*geometry),
            )
        }
    };
    if !reuse_track {
        presentation::configure_camera(commands, camera, track);
        // The same camera survives track changes and the transition into the race.
        commands.entity(camera).insert((
            PreviewCamera,
            Projection::Perspective(PerspectiveProjection {
                far: presentation::SCENERY_FAR_PLANE,
                ..default()
            }),
        ));
        commands.insert_resource(track.clone());
    }
    let car_entity = presentation::spawn_car(
        commands,
        meshes,
        (materials, car_materials),
        snapshot,
        &car,
        selection.paint.unwrap_or_default(),
        car_assets,
    );
    commands.entity(car_entity).insert(ChildOf(root));
    commands.entity(root).insert(Visibility::Inherited);
    commands.insert_resource(Scene {
        selection,
        original_paint: super::paint::original(&car),
        stage_asset,
        stage_revision: revision,
        root,
        camera,
        car: car_entity,
        framing: framing(track, snapshot),
        lineup: false,
        grid: None,
        other_cars: Vec::new(),
        roster: None,
    });
    commands.insert_resource(crate::audio::MenuMusic {
        stage: (selection.stage + 1).to_string(),
        starting: false,
    });
    commands.remove_resource::<Pending>();
    root
}

#[derive(SystemParam)]
pub(super) struct LineupWork<'w> {
    plan: Option<Res<'w, super::LaunchPlan>>,
    network: Res<'w, super::network::NetworkMenu>,
    offline: Option<ResMut<'w, OfflinePreload>>,
    preloaded: Option<Res<'w, PreloadedCars>>,
    track: Option<Res<'w, Track>>,
    scene: Option<ResMut<'w, Scene>>,
}
#[derive(SystemParam)]
pub(super) struct LineupRender<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    car_materials: ResMut<'w, Assets<presentation::CarMaterial>>,
    car_assets: ResMut<'w, presentation::CarRenderAssets>,
    library: Res<'w, super::library::Library>,
}
pub(super) fn spawn_lineup(
    page: Res<super::Page>,
    mut work: LineupWork,
    cars: Res<Assets<CarAsset>>,
    server: Res<AssetServer>,
    mut commands: Commands,
    mut render: LineupRender,
) {
    let (Some(plan), Some(preloaded), Some(track), Some(scene)) = (
        work.plan.as_deref(),
        work.preloaded.as_deref(),
        work.track.as_deref(),
        work.scene.as_deref_mut(),
    ) else {
        return;
    };
    if *page != super::Page::Starting || scene.lineup {
        return;
    }
    let grid = if work.network.launch.is_some() {
        network_grid(plan, preloaded, track, &render.library, &cars, &server)
            .map(|definition| (definition, None))
    } else {
        work.offline
            .as_deref_mut()
            .map_or(GridPreparation::Waiting, OfflinePreload::take_menu_grid)
            .map(|(definition, prepared)| (definition, Some(prepared)))
    };
    let (definition, prepared) = match grid {
        GridPreparation::Waiting => return,
        GridPreparation::Unavailable => {
            scene.lineup = true;
            return;
        }
        GridPreparation::Ready(grid) => grid,
    };
    let mut prepared_cars =
        prepared.map(|grid| grid.install(&mut render.car_assets, &mut render.meshes));
    let animate = scene.roster.is_none();
    commands.entity(scene.car).despawn();
    for entity in scene.other_cars.drain(..) {
        commands.entity(entity).despawn();
    }
    for (slot, model) in definition.cars().iter().enumerate() {
        let id = PlayerId(u8::try_from(slot).expect("validated roster"));
        let (car, prepared) = match &mut prepared_cars {
            Some(cars) => {
                let (car, prepared) = cars.next().expect("prepared geometry for each car");
                (car, Some(prepared))
            }
            None => (
                CarSnapshot::on_grid(definition.track(), model, id, definition.players()),
                None,
            ),
        };
        let entity = presentation::spawn_prepared_car(
            &mut commands,
            &mut render.meshes,
            (&mut render.materials, &mut render.car_materials),
            &car,
            model,
            definition.paint(id),
            &mut render.car_assets,
            prepared,
        );
        commands.entity(entity).insert(ChildOf(scene.root));
        if slot == plan.2 {
            scene.framing = framing(track, &car);
            scene.car = entity;
        } else {
            if animate {
                commands.entity(entity).insert(GridArrival::default());
            }
            scene.other_cars.push(entity);
        }
    }
    scene.lineup = true;
    scene.grid = Some(definition.fingerprint());
}

fn network_grid(
    plan: &super::LaunchPlan,
    preloaded: &PreloadedCars,
    track: &Track,
    library: &super::library::Library,
    cars: &Assets<CarAsset>,
    server: &AssetServer,
) -> GridPreparation<Arc<nfm_sim::definition::RaceDefinition>> {
    let handles = plan
        .0
        .cars
        .iter()
        .map(|key| {
            library
                .cars
                .iter()
                .position(|entry| &entry.key == key)
                .and_then(|index| preloaded.0.get(index))
        })
        .collect::<Option<Vec<_>>>();
    let Some(handles) = handles else {
        // The race loader owns errors and works with content outside the menu
        // index. Skip the preview lineup if it cannot represent that roster.
        return GridPreparation::Unavailable;
    };
    if handles.iter().any(|handle| {
        matches!(
            server.get_load_state(handle.id()),
            Some(LoadState::Failed(_))
        )
    }) {
        return GridPreparation::Unavailable;
    }
    let Some(definitions) = handles
        .iter()
        .map(|handle| cars.get(*handle).map(|car| car.0.clone()))
        .collect::<Option<Vec<_>>>()
    else {
        return GridPreparation::Waiting;
    };
    match plan.0.assemble(track.clone(), definitions, plan.1) {
        Ok(definition) => GridPreparation::Ready(definition),
        Err(_) => GridPreparation::Unavailable,
    }
}

/// Presentation-only settle onto the grid while the menu camera descends.
#[derive(Component, Default)]
pub(super) struct GridArrival {
    rest_height: Option<f32>,
    elapsed: f32,
}

pub(super) fn animate_arrival(
    time: Res<Time>,
    mut cars: Query<(Entity, &mut Transform, &mut GridArrival)>,
    mut commands: Commands,
) {
    const SECONDS: f32 = 0.45;
    const HEIGHT: f32 = 1.15;
    for (entity, mut transform, mut arrival) in &mut cars {
        let base = *arrival.rest_height.get_or_insert(transform.translation.y);
        // First rendered pose starts at the top even if model loading was late.
        let progress = (arrival.elapsed / SECONDS).min(1.0);
        let smooth = progress * progress * (3.0 - 2.0 * progress);
        transform.translation.y = base + HEIGHT * (1.0 - smooth);
        arrival.elapsed += time.delta_secs();
        if progress >= 1.0 {
            commands.entity(entity).remove::<GridArrival>();
        }
    }
}
fn framing(track: &Track, car: &nfm_sim::race::CarSnapshot) -> Framing {
    let points = track.route.iter().map(|point| {
        let [x, y, z] = nfm_sim::world::position(point.position);
        Vec3::new(x as f32, y as f32, z as f32) * 0.01
    });
    let (min, max) = points.fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(min, max), point| (min.min(point), max.max(point)),
    );
    let pose = car.world_pose();
    let position = Vec3::from_array(pose.position) * 0.01;
    let heading = Quat::from_rotation_y(pose.yaw.to_radians());
    // A fixed grid anchor and orbit fit all built-in cars. Model suspension
    // heights and bounding radii must not move the selection camera.
    let distance = 9.0;
    Framing {
        center: if min.is_finite() {
            (min + max) * 0.5
        } else {
            position
        },
        radius: if min.is_finite() {
            ((max - min).length() * 0.85).max(35.0)
        } else {
            35.0
        },
        car_focus: Vec3::new(position.x, 0.7, position.z),
        start: presentation::follow_transform(position, car.world_motion_yaw().to_radians()),
        car_offset: heading * Vec3::new(-distance * 0.65, distance * 0.4 + 0.5, -distance),
    }
}

/// Transfer the completed grid to the race if it represents the same launch.
pub(super) fn handoff(
    mut commands: Commands,
    scene: Option<Res<Scene>>,
    race: Res<crate::race::Race>,
    grid: Option<Res<presentation::GridHandoff>>,
    ground: Query<&presentation::PreviewGround>,
) {
    if let Some(scene) = scene {
        if grid.is_none_or(|grid| grid.0 != race.definition.fingerprint()) {
            commands.entity(scene.root).despawn();
            commands.remove_resource::<presentation::GridHandoff>();
        } else {
            if let Ok(ground) = ground.get(scene.root) {
                ground.show_race(&mut commands);
            }
            commands.insert_resource(RetainedStage {
                root: scene.root,
                asset: scene.stage_asset.clone(),
                revision: scene.stage_revision.clone(),
            });
        }
        commands.entity(scene.camera).remove::<PreviewCamera>();
        commands.remove_resource::<Scene>();
        commands.remove_resource::<crate::audio::MenuMusic>();
    }
}
