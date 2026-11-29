//! Experimental native HDR handoff for the persistent game camera.
mod cover;
mod spinner;
use bevy::{
    camera::{CameraMainTextureUsages, CameraOutputMode},
    ecs::schedule::ScheduleCleanupPolicy,
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        camera::{ExtractedCamera, SortedCameras},
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_resource::{
            BufferDescriptor, BufferUsages, COPY_BUFFER_ALIGNMENT, CommandEncoderDescriptor,
            Extent3d, PipelineCache, PollType, TextureDescriptor, TextureDimension, TextureFormat,
            TextureUsages,
        },
        renderer::{RenderAdapterInfo, RenderDevice, RenderQueue},
        settings::Backends,
        texture::TextureCache,
        view::{ExtractedView, ViewTarget, prepare_view_targets},
    },
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(super) struct Request {
    pub(super) hdr: bool,
    pub(super) size: UVec2,
    pub(super) samples: Msaa,
    stage: Arc<AtomicU8>,
}

impl Request {
    pub(super) fn new(hdr: bool, size: UVec2, samples: Msaa) -> Self {
        Self {
            hdr,
            size,
            samples,
            stage: Arc::default(),
        }
    }

    pub(super) fn allocated(&self) -> bool {
        self.stage.load(Ordering::Acquire) >= 1
    }

    pub(super) fn configured(&self) -> bool {
        self.stage.load(Ordering::Acquire) >= 2
    }

    pub(super) fn finished(&self) -> bool {
        self.stage.load(Ordering::Acquire) == 3
    }

    pub(super) fn targets(&self, hdr: bool, size: UVec2, samples: Msaa) -> bool {
        self.hdr == hdr && self.size == size && self.samples == samples
    }

    fn matches(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.stage, &other.stage)
    }
}

#[derive(Resource, Default, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub(in crate::menu) struct Transition {
    pub(super) request: Option<Request>,
    pub(super) warm_scene: bool,
    pub(super) early_release: bool,
    cover_required: Arc<AtomicBool>,
}

impl Transition {
    pub(super) fn needs_cover(&self) -> bool {
        self.cover_required.load(Ordering::Acquire)
    }

    pub(super) fn release_cover(&self) {
        self.cover_required.store(false, Ordering::Release);
    }
}

struct Prepared {
    request: Request,
    device: RenderDevice,
    format: TextureFormat,
    cache: TextureCache,
}

#[derive(Resource, Default)]
struct ColorTargets {
    active: TextureCache,
    cover: TextureCache,
    prepared_cover: Option<(UVec2, TextureFormat, RenderDevice)>,
    cover_task: Option<Task<Prepared>>,
    spare: Option<Prepared>,
    task: Option<Task<Prepared>>,
    presented_cover: Option<(UVec2, RenderDevice)>,
    installed: Option<(UVec2, TextureFormat, Msaa, RenderDevice)>,
}

pub(super) fn install(app: &mut App) {
    if !crate::display::experimental_hdr_handoff_enabled() {
        return;
    }
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render.init_resource::<ColorTargets>();
    render.add_systems(RenderStartup, warm_command_pools);
    // Bevy 0.20 exposes the target preparation system and the texture cache separately.
    // Run the same system with a private color cache, leaving the shared cache available
    // to all other render passes. Ordering after the original set retains its prerequisites.
    render
        .world_mut()
        .schedule_scope(Render, |world, schedule| {
            let removed = schedule
                .remove_systems_in_set(
                    prepare_view_targets,
                    world,
                    ScheduleCleanupPolicy::RemoveSystemsOnly,
                )
                .expect("Bevy view target render system");
            assert_eq!(removed, 1);
            schedule.add_systems(
                prepare
                    .in_set(RenderSystems::PrepareViews)
                    .after(prepare_view_targets),
            );
        });
    render.add_systems(Render, progress.after(RenderSystems::Render));
    let early_release = crate::display::experimental_hdr_cover_enabled();
    app.insert_resource(Transition {
        early_release,
        ..default()
    })
    .add_plugins(ExtractResourcePlugin::<Transition>::default());
    if early_release {
        cover::install(app);
        spinner::install(app);
    }
}

fn warm_command_pools(
    adapter: Res<RenderAdapterInfo>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    if Backends::from(adapter.backend) != Backends::VULKAN {
        return;
    }
    // Size the reserve for the measured full-resolution 4× MSAA handoff.
    const POOLS: u64 = 80;
    let started = Instant::now();
    let scratch = device.create_buffer(&BufferDescriptor {
        label: Some("HDR command pool warmup"),
        size: POOLS * COPY_BUFFER_ALIGNMENT,
        usage: BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // Keep the finished commands alive together to fill distinct pools. Wait
    // for this submission before the first frame so wgpu can recycle them.
    let commands: Vec<_> = (0..POOLS)
        .map(|index| {
            let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("HDR command pool warmup"),
            });
            encoder.clear_buffer(
                &scratch,
                index * COPY_BUFFER_ALIGNMENT,
                Some(COPY_BUFFER_ALIGNMENT),
            );
            encoder.finish()
        })
        .collect();
    let submission = queue.submit(commands);
    match device.poll(PollType::Wait {
        submission_index: Some(submission),
        timeout: Some(Duration::from_millis(250)),
    }) {
        Ok(_) => debug!(pools = POOLS, elapsed = ?started.elapsed(), "Warmed HDR command pools"),
        Err(error) => warn!(
            ?error,
            "HDR command pool warmup did not complete at startup"
        ),
    }
}

fn prepare(world: &mut World) {
    let mut cameras = world.query::<(Entity, &ExtractedCamera, &ExtractedView, &Msaa)>();
    let mut views = cameras.iter(world);
    let ui = views
        .find(|(_, camera, ..)| camera.order == cover::ORDER)
        .map(|(entity, ..)| entity);
    let scene = cameras
        .iter(world)
        .find(|(_, camera, ..)| camera.order != cover::ORDER);
    let actual = scene.map(|(_, camera, view, samples)| {
        (
            camera.hdr,
            camera.physical_target_size,
            view.target_format,
            *samples,
        )
    });
    let scene_entity = scene.map(|(entity, ..)| entity);
    let scene_skips_window =
        scene.is_some_and(|(_, camera, ..)| matches!(camera.output_mode, CameraOutputMode::Skip));
    let transition = world.get_resource::<Transition>().cloned();
    let desired = transition.as_ref().and_then(|t| t.request.as_ref());
    let device = world.resource::<RenderDevice>().clone();
    world.resource_scope(|world, mut targets: Mut<ColorTargets>| {
        if let (Some(transition), Some(request), Some(scene)) = (&transition, desired, scene_entity)
            && transition.early_release
            && !transition.needs_cover()
            && scene_skips_window
            && ui.is_some()
            && targets.task.is_none()
            && targets.spare.is_none()
            && wants_early_release(actual.is_some_and(|(hdr, ..)| hdr), request)
            && actual.is_some_and(|(_, size, ..)| size == Some(request.size))
            && targets
                .presented_cover
                .as_ref()
                .is_some_and(|(size, owner)| {
                    *size == request.size && owner.wgpu_device() == device.wgpu_device()
                })
        {
            transition.cover_required.store(true, Ordering::Release);
            retire(world, scene, &device, &mut targets);
        }
        if let (Some(request), Some(spare)) = (desired, targets.spare.as_ref())
            && request.matches(&spare.request)
            && actual.is_some_and(|(hdr, size, _, samples)| {
                size.is_some_and(|size| request.targets(hdr, size, samples))
            })
        {
            let spare = targets.spare.take().expect("matching allocation");
            if actual.is_some_and(|(_, _, format, _)| format == spare.format)
                && spare.device.wgpu_device() == device.wgpu_device()
            {
                discard(std::mem::replace(&mut targets.active, spare.cache));
                targets.installed =
                    Some((request.size, spare.format, request.samples, spare.device));
                debug!(hdr = request.hdr, size = ?request.size, "Installed prepared color targets");
            } else {
                request.stage.store(0, Ordering::Release);
                discard(spare.cache);
            }
        }
        let normal = world
            .remove_resource::<TextureCache>()
            .expect("Bevy texture cache");
        // Bevy's preparation query requires the usage component. Partition its
        // input so an HDR cache swap cannot evict the visible cover's textures.
        let ui_usage = ui.and_then(|entity| {
            world
                .entity_mut(entity)
                .take::<CameraMainTextureUsages>()
                .map(|usage| (entity, usage))
        });
        let covered = transition.as_ref().is_some_and(Transition::needs_cover);
        let installed = targets
            .installed
            .as_ref()
            .is_some_and(|(size, format, samples, owner)| {
                actual.is_some_and(|(_, extent, encoding, msaa)| {
                    extent == Some(*size) && encoding == *format && msaa == *samples
                }) && owner.wgpu_device() == device.wgpu_device()
            });
        if !covered || installed {
            prepare_with_cache(world, &mut targets.active);
        } else if let Some(scene) = scene_entity {
            // The previous ViewTarget must not be queued or drawn through a resize.
            world.entity_mut(scene).remove::<ViewTarget>();
        }
        if let Some((entity, usage)) = ui_usage {
            world.entity_mut(entity).insert(usage);
            let scene_usage = scene_entity.and_then(|scene| {
                world
                    .entity_mut(scene)
                    .take::<CameraMainTextureUsages>()
                    .map(|usage| (scene, usage))
            });
            prepare_with_cache(world, &mut targets.cover);
            if let Some(size) = world
                .get::<ExtractedCamera>(entity)
                .and_then(|camera| camera.physical_target_size)
                && let Some(output) = world
                    .get::<ViewTarget>(entity)
                    .and_then(ViewTarget::out_texture_view_format)
            {
                targets.prepared_cover = Some((size, output, device.clone()));
            }
            if let Some((scene, usage)) = scene_usage {
                world.entity_mut(scene).insert(usage);
            }
        }
        world.insert_resource(normal);
        if ui.is_none()
            && transition.as_ref().is_some_and(|t| t.early_release)
            && let Some((_, Some(size), _, _)) = actual
            && let Some(output) = scene_entity
                .and_then(|scene| world.get::<ViewTarget>(scene))
                .and_then(ViewTarget::out_texture_view_format)
        {
            warm_cover(world, &mut targets, &device, size, output);
        }
    });
}

fn warm_cover(
    world: &mut World,
    targets: &mut ColorTargets,
    device: &RenderDevice,
    size: UVec2,
    output: TextureFormat,
) {
    let format = sdr_view_format(output);
    let usage = CameraMainTextureUsages::default().0;
    if targets.prepared_cover.is_none() {
        // The first output format is available during view preparation, before the first draw.
        targets.cover = allocate(
            Request::new(false, size, Msaa::Off),
            device.clone(),
            format,
            usage,
        )
        .cache;
        cover::warm_pipelines(world, format, output, true);
        targets.prepared_cover = Some((size, output, device.clone()));
        debug!(?size, "Prepared Settings cover before first draw");
        return;
    }
    let current = targets
        .prepared_cover
        .as_ref()
        .is_some_and(|(extent, color, owner)| {
            *extent == size && *color == output && owner.wgpu_device() == device.wgpu_device()
        });
    if let Some(prepared) = targets.cover_task.as_mut().and_then(check_ready) {
        targets.cover_task = None;
        if !current
            && prepared.request.size == size
            && prepared.format == format
            && prepared.device.wgpu_device() == device.wgpu_device()
        {
            discard(std::mem::replace(&mut targets.cover, prepared.cache));
            cover::warm_pipelines(world, format, output, false);
            targets.prepared_cover = Some((size, output, device.clone()));
            debug!(?size, "Prepared resized Settings cover");
            return;
        }
        discard(prepared.cache);
    }
    if !current && targets.cover_task.is_none() {
        let device = device.clone();
        targets.cover_task = Some(AsyncComputeTaskPool::get().spawn(async move {
            allocate(Request::new(false, size, Msaa::Off), device, format, usage)
        }));
    }
}

fn wants_early_release(camera_hdr: bool, request: &Request) -> bool {
    camera_hdr && !request.hdr
}

fn retire(world: &mut World, scene: Entity, device: &RenderDevice, targets: &mut ColorTargets) {
    // The cover was submitted using its own textures. Explicit destruction also
    // releases allocations that old post-process bind groups still reference.
    if let Some(view) = world.get::<ViewTarget>(scene) {
        for texture in [
            Some(view.main_texture()),
            Some(view.main_texture_other()),
            view.sampled_main_texture(),
        ]
        .into_iter()
        .flatten()
        {
            texture.destroy();
        }
    }
    world.entity_mut(scene).remove::<ViewTarget>();
    drop(std::mem::take(&mut targets.active));
    targets.installed = None;
    if let Err(error) = device.poll(PollType::Poll) {
        debug!(?error, "Could not poll retired color targets");
    }
    debug!("Retired HDR color targets under the 2D cover");
}

fn prepare_with_cache(world: &mut World, cache: &mut TextureCache) {
    world.insert_resource(std::mem::take(cache));
    world
        .run_system_cached(prepare_view_targets)
        .expect("Bevy view target preparation");
    *cache = world
        .remove_resource::<TextureCache>()
        .expect("camera color cache");
    cache.update();
}

fn discard(cache: TextureCache) {
    if !cache.is_empty() {
        AsyncComputeTaskPool::get()
            .spawn(async move { drop(cache) })
            .detach();
    }
}

fn progress(
    transition: Option<Res<Transition>>,
    device: Res<RenderDevice>,
    spinner: Option<Res<spinner::Spinner>>,
    pipelines: Res<PipelineCache>,
    cameras: Res<SortedCameras>,
    views: Query<(
        &ExtractedCamera,
        &CameraMainTextureUsages,
        Option<&ViewTarget>,
        &Msaa,
    )>,
    mut targets: ResMut<ColorTargets>,
) {
    let desired = transition
        .as_deref()
        .and_then(|transition| transition.request.as_ref());
    if let Some(prepared) = targets.task.as_mut().and_then(check_ready) {
        targets.task = None;
        if desired.is_some_and(|request| request.matches(&prepared.request))
            && prepared.device.wgpu_device() == device.wgpu_device()
        {
            prepared.request.stage.store(1, Ordering::Release);
            debug!(
                hdr = prepared.request.hdr,
                "Prepared replacement color targets"
            );
            targets.spare = Some(prepared);
        } else {
            discard(prepared.cache);
        }
    }
    if targets
        .spare
        .as_ref()
        .is_some_and(|spare| !desired.is_some_and(|r| r.matches(&spare.request)))
        && let Some(obsolete) = targets.spare.take()
    {
        discard(obsolete.cache);
    }
    // The spinner does not render either camera. Resume checking view readiness
    // when the normal render graph runs again.
    if spinner.is_some_and(|spinner| spinner.active) {
        return;
    }
    let ui = views
        .iter()
        .find_map(|(camera, _, view, _)| (camera.order == cover::ORDER).then_some((camera, view?)));
    targets.presented_cover = ui.and_then(|(camera, view)| {
        view.needs_present()
            .then_some((camera.physical_target_size?, device.clone()))
    });
    let Some(request) = desired else { return };
    let Some((camera, usage, view, samples)) = views
        .iter()
        .find(|(camera, ..)| camera.order != cover::ORDER)
    else {
        return;
    };
    let output = view.or_else(|| ui.map(|(_, view)| view));
    if camera.physical_target_size != Some(request.size)
        || output.is_none_or(|view| view.out_texture().is_none())
    {
        return;
    }
    if request.targets(camera.hdr, request.size, *samples) && view.is_some() {
        if pipelines.waiting_pipelines().next().is_none() {
            if !request.configured() {
                request.stage.store(2, Ordering::Release);
                debug!(hdr = request.hdr, "Replacement frame rendered");
            } else if !request.finished()
                && transition.as_ref().is_some_and(|t| t.warm_scene)
                && cameras.0.iter().any(|camera| camera.order != cover::ORDER)
            {
                request.stage.store(3, Ordering::Release);
                debug!(hdr = request.hdr, "Destination scene rendered");
            }
        }
        return;
    }
    if request.allocated() || targets.task.is_some() {
        return;
    }
    if transition
        .as_ref()
        .is_some_and(|t| t.early_release && !t.needs_cover())
        && ui.is_some()
        && wants_early_release(camera.hdr, request)
    {
        // Let the next prepare pass retire the old view after this cover submission.
        return;
    }
    let format = if request.hdr {
        TextureFormat::Rgba16Float
    } else {
        let Some(format) = output.and_then(ViewTarget::out_texture_view_format) else {
            return;
        };
        sdr_view_format(format)
    };
    let (request, device, usage) = (request.clone(), device.clone(), usage.0);
    targets.task = Some(
        AsyncComputeTaskPool::get().spawn(async move { allocate(request, device, format, usage) }),
    );
}

fn sdr_view_format(output: TextureFormat) -> TextureFormat {
    match output {
        TextureFormat::Bgra8UnormSrgb => TextureFormat::Rgba8UnormSrgb,
        other => other,
    }
}

fn allocate(
    request: Request,
    device: RenderDevice,
    format: TextureFormat,
    usage: TextureUsages,
) -> Prepared {
    let mut cache = TextureCache::default();
    let view_formats: &'static [TextureFormat] = match format {
        TextureFormat::Bgra8Unorm => &[TextureFormat::Bgra8UnormSrgb],
        TextureFormat::Rgba8Unorm => &[TextureFormat::Rgba8UnormSrgb],
        _ => &[],
    };
    let base = TextureDescriptor {
        label: None,
        size: Extent3d {
            width: request.size.x,
            height: request.size.y,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats,
    };
    for label in ["main_texture_a", "main_texture_b"] {
        cache.get(
            &device,
            TextureDescriptor {
                label: Some(label),
                ..base
            },
        );
    }
    if request.samples.samples() > 1 {
        cache.get(
            &device,
            TextureDescriptor {
                label: Some("main_texture_sampled"),
                sample_count: request.samples.samples(),
                usage: TextureUsages::RENDER_ATTACHMENT,
                ..base
            },
        );
    }
    cache.update();
    Prepared {
        request,
        device,
        format,
        cache,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        menu::settings::{Change, Panel, Row, Store, Values, input, view},
        presentation::{RaceCamera, RenderingSettings},
    };
    use bevy::{camera::Hdr, window::PrimaryWindow};

    fn transition_app(early_release: bool) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.insert_resource(Values::new(nfm_config::Settings::default()))
            .init_resource::<Panel>()
            .init_resource::<Store>()
            .init_resource::<RenderingSettings>()
            .insert_resource(Transition {
                early_release,
                ..default()
            })
            .add_message::<Change>()
            .add_systems(Update, (input, view::apply).chain());
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let camera = app
            .world_mut()
            .spawn((RaceCamera::default(), Hdr, Msaa::Sample2))
            .id();
        app.world_mut().resource_mut::<Panel>().show();
        app.update();
        (app, camera, window)
    }

    fn current_request(app: &App) -> Request {
        app.world()
            .resource::<Transition>()
            .request
            .clone()
            .unwrap()
    }

    #[test]
    fn rapid_reversal_discards_its_request_and_back_waits_for_scene_readiness() {
        let (mut app, camera, _) = transition_app(false);

        let toggle = Change::Adjust(Row::Hdr, true);
        app.world_mut().write_message(toggle);
        app.update();
        let old = current_request(&app);
        assert!(app.world().get::<Hdr>(camera).is_some());
        app.world_mut().write_message(toggle);
        app.update();
        assert!(app.world().resource::<Transition>().request.is_none());
        old.stage.store(1, Ordering::Release);
        app.world_mut().write_message(toggle);
        app.world_mut().write_message(Change::Back);
        app.update();
        let next = current_request(&app);
        assert!(!old.matches(&next));
        assert!(app.world().resource::<Panel>().closing);
        assert!(app.world().get::<Hdr>(camera).is_some());

        next.stage.store(1, Ordering::Release);
        app.update();
        assert!(app.world().get::<Hdr>(camera).is_none());
        assert!(!app.world().resource::<Panel>().warm_scene);
        next.stage.store(2, Ordering::Release);
        app.update();
        assert!(app.world().resource::<Panel>().warm_scene);
        assert!(app.world().resource::<Panel>().open);
        next.stage.store(3, Ordering::Release);
        app.update();
        assert!(!app.world().resource::<Panel>().open);
    }

    #[test]
    fn covered_edits_commit_only_the_final_choice_on_back() {
        for toggles in [20, 21] {
            let (mut app, camera, _) = transition_app(true);
            for i in 1..=toggles {
                app.world_mut()
                    .write_message(Change::Adjust(Row::Hdr, true));
                app.update();
                assert_eq!(app.world().resource::<Values>().display.hdr, i % 2 == 0);
                assert!(app.world().resource::<Transition>().request.is_none());
                assert!(app.world().get::<Hdr>(camera).is_some());
            }
            app.update();
            assert!(app.world().resource::<Transition>().request.is_none());
            app.world_mut().write_message(Change::Back);
            app.update();
            if toggles % 2 == 0 {
                assert!(!app.world().resource::<Panel>().open);
                assert!(app.world().resource::<Transition>().request.is_none());
            } else {
                assert!(app.world().resource::<Panel>().closing);
                let request = current_request(&app);
                assert!(!request.hdr);
                assert!(app.world().get::<Hdr>(camera).is_some());
                request.stage.store(2, Ordering::Release);
                app.update();
                assert!(app.world().resource::<Panel>().warm_scene);
                assert!(app.world().get::<Hdr>(camera).is_none());
                request.stage.store(3, Ordering::Release);
                app.update();
                assert!(!app.world().resource::<Panel>().open);
            }
        }
    }

    #[test]
    fn returning_to_hdr_after_retirement_recovers_the_original_format_before_back() {
        let (mut app, camera, window) = transition_app(true);
        let toggle = Change::Adjust(Row::Hdr, true);
        app.world_mut().write_message(toggle);
        app.update();
        // Model the render world retiring a scene for a previously submitted request.
        let size = app.world().get::<Window>(window).unwrap().physical_size();
        let retired = Request::new(false, size, Msaa::Sample2);
        let mut transition = app.world_mut().resource_mut::<Transition>();
        transition.request = Some(retired.clone());
        transition.cover_required.store(true, Ordering::Release);

        app.world_mut().write_message(toggle);
        app.world_mut().write_message(Change::Back);
        app.update();
        let restore = current_request(&app);
        assert!(restore.hdr);
        assert!(!restore.matches(&retired));
        retired.stage.store(3, Ordering::Release);
        app.update();
        assert!(app.world().resource::<Panel>().closing);
        assert!(!app.world().resource::<Panel>().warm_scene);
        assert!(app.world().resource::<Transition>().needs_cover());

        restore.stage.store(2, Ordering::Release);
        app.update();
        assert!(app.world().resource::<Panel>().warm_scene);
        restore.stage.store(3, Ordering::Release);
        app.update();
        assert!(!app.world().resource::<Panel>().open);
        assert!(!app.world().resource::<Transition>().needs_cover());
        assert!(app.world().get::<Hdr>(camera).is_some());
    }

    #[test]
    fn resize_supersedes_a_finished_frame_before_the_cover_can_close() {
        let (mut app, camera, window) = transition_app(true);
        app.world_mut()
            .write_message(Change::Adjust(Row::Hdr, true));
        app.world_mut().write_message(Change::Back);
        app.update();
        let original = current_request(&app);
        app.world()
            .resource::<Transition>()
            .cover_required
            .store(true, Ordering::Release);
        original.stage.store(2, Ordering::Release);
        app.update();
        assert!(app.world().get::<Hdr>(camera).is_none());

        let size = UVec2::new(1100, 620);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set_physical_resolution(size.x, size.y);
        original.stage.store(3, Ordering::Release);
        app.update();
        let resized = current_request(&app);
        assert!(resized.targets(false, size, Msaa::Sample2));
        assert!(!original.matches(&resized));
        assert!(app.world().resource::<Panel>().closing);
        assert!(!app.world().resource::<Panel>().warm_scene);
        assert!(app.world().resource::<Transition>().needs_cover());

        resized.stage.store(3, Ordering::Release);
        app.update();
        assert!(!app.world().resource::<Panel>().open);
        assert!(!app.world().resource::<Transition>().needs_cover());
    }
}
