//! On-demand HDR and MSAA handoff for the persistent game camera.
mod color_format;
mod cover;
mod reservation;
mod spinner;
use bevy::{
    camera::{CameraMainTextureUsages, CameraOutputMode},
    core_pipeline::{
        core_3d::{CORE_3D_DEPTH_FORMAT, prepare_core_3d_depth_textures},
        prepass::DepthPrepass,
    },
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
        view::{ExtractedView, ViewDepthStencilTexture, ViewTarget, prepare_view_targets},
    },
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use color_format::HdrColorFormat;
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
    // Scene attachments and the native Settings cover may differ.
    pub(super) size: UVec2,
    output_size: UVec2,
    pub(super) samples: Msaa,
    stage: Arc<AtomicU8>,
    started: Instant,
}

impl Request {
    pub(super) fn new(hdr: bool, size: UVec2, samples: Msaa) -> Self {
        Self {
            hdr,
            size,
            output_size: size,
            samples,
            stage: Arc::default(),
            started: Instant::now(),
        }
    }

    pub(super) fn scene(display: &nfm_config::Display, output: UVec2) -> Self {
        let size = crate::display::resolution::scene_size(output, display.render_divisor);
        Self {
            output_size: output,
            ..Self::new(
                display.hdr,
                size,
                crate::presentation::multisampling(display.msaa),
            )
        }
    }

    pub(super) fn matches_display(&self, display: &nfm_config::Display, output: UVec2) -> bool {
        self.output_size == output
            && self.targets(
                display.hdr,
                crate::display::resolution::scene_size(output, display.render_divisor),
                crate::presentation::multisampling(display.msaa),
            )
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

    pub(super) fn expired(&self) -> bool {
        self.started.elapsed() >= Duration::from_secs(30)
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
    cover_required: Arc<AtomicBool>,
}

impl Transition {
    pub(super) fn needs_cover(&self) -> bool {
        self.cover_required.load(Ordering::Acquire)
    }

    pub(super) fn active(&self) -> bool {
        self.request.is_some() || self.needs_cover()
    }

    pub(super) fn clear(&mut self) {
        self.request = None;
        self.warm_scene = false;
        self.cover_required.store(false, Ordering::Release);
    }
}

struct Prepared {
    request: Request,
    device: RenderDevice,
    format: TextureFormat,
    cache: TextureCache,
    depth: Option<TextureCache>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DepthTarget {
    size: UVec2,
    samples: Msaa,
    usage: TextureUsages,
}

impl DepthTarget {
    fn new(camera: &Camera3d, depth_prepass: bool, size: UVec2, samples: Msaa) -> Self {
        let mut usage = TextureUsages::from(camera.depth_texture_usages);
        if depth_prepass {
            usage |= TextureUsages::COPY_SRC;
        }
        Self {
            size,
            samples,
            usage,
        }
    }
    fn descriptor(self) -> TextureDescriptor<'static> {
        TextureDescriptor {
            label: Some("view_depth_texture"),
            sample_count: self.samples.samples(),
            ..target_descriptor(self.size, CORE_3D_DEPTH_FORMAT, self.usage)
        }
    }
}

#[derive(Resource, Default)]
struct Targets {
    active: TextureCache,
    depth: TextureCache,
    depth_target: Option<DepthTarget>,
    reservation: reservation::Reservation,
    cover: TextureCache,
    prepared_cover: Option<(UVec2, TextureFormat, RenderDevice)>,
    cover_task: Option<Task<Prepared>>,
    spare: Option<Prepared>,
    task: Option<Task<Prepared>>,
    presented_cover: Option<(UVec2, RenderDevice)>,
    installed: Option<(Request, TextureFormat, RenderDevice)>,
}

impl Targets {
    fn reuses_reservation(&self, hdr: bool, samples: Msaa, request: &Request) -> bool {
        hdr && self
            .depth_target
            .is_some_and(|depth| self.reservation.supports_switch(depth, samples, request))
    }
}

pub(super) fn install(app: &mut App) {
    if !cfg!(target_os = "linux") {
        return;
    }
    let Some(render) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render.init_resource::<Targets>();
    color_format::install(render);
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
            let removed = schedule
                .remove_systems_in_set(
                    prepare_core_3d_depth_textures,
                    world,
                    ScheduleCleanupPolicy::RemoveSystemsOnly,
                )
                .expect("Bevy depth target render system");
            assert_eq!(removed, 1);
            schedule.add_systems(
                prepare_depth
                    .in_set(RenderSystems::PrepareResources)
                    .after(prepare_core_3d_depth_textures),
            );
            schedule.add_systems(
                prepare
                    .in_set(RenderSystems::PrepareViews)
                    .after(prepare_view_targets),
            );
        });
    render.add_systems(Render, progress.after(RenderSystems::Render));
    app.init_resource::<Transition>()
        .add_plugins(ExtractResourcePlugin::<Transition>::default());
    cover::install(app);
    spinner::install(app);
}

fn warm_command_pools(
    adapter: Res<RenderAdapterInfo>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    // Size the reserve for the measured full-resolution 4× MSAA handoff.
    const POOLS: u64 = 80;
    if Backends::from(adapter.backend) != Backends::VULKAN {
        return;
    }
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

#[derive(Clone, Copy)]
struct SceneView {
    hdr: bool,
    size: Option<UVec2>,
    format: TextureFormat,
    samples: Msaa,
}

impl SceneView {
    fn matches(self, request: &Request) -> bool {
        self.size
            .is_some_and(|size| request.targets(self.hdr, size, self.samples))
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
    let actual = scene.map(|(_, camera, view, samples)| SceneView {
        hdr: camera.hdr,
        size: camera.physical_target_size,
        format: view.target_format,
        samples: *samples,
    });
    let scene_entity = scene.map(|(entity, ..)| entity);
    let reservation_view = actual
        .zip(scene_entity)
        .and_then(|(view, entity)| reservation::View::extract(world, entity, view));
    let scene_skips_window =
        scene.is_some_and(|(_, camera, ..)| matches!(camera.output_mode, CameraOutputMode::Skip));
    let transition = world.get_resource::<Transition>().cloned();
    let desired = transition.as_ref().and_then(|t| t.request.as_ref());
    let device = world.resource::<RenderDevice>().clone();
    world.resource_scope(|world, mut targets: Mut<Targets>| {
        targets
            .reservation
            .observe(world, &device, reservation_view, desired);
        if let (Some(transition), Some(request), Some(scene)) = (&transition, desired, scene_entity)
            && !transition.needs_cover()
            && scene_skips_window
            && ui.is_some()
            && targets.task.is_none()
            && targets.spare.is_none()
            && actual.is_some_and(|view| {
                wants_early_release(view.hdr, view.samples, request)
                    && !targets.reuses_reservation(view.hdr, view.samples, request)
            })
            && actual.is_some_and(|view| view.size == Some(request.size))
            && targets
                .presented_cover
                .as_ref()
                .is_some_and(|(size, owner)| {
                    *size == request.output_size && owner.wgpu_device() == device.wgpu_device()
                })
        {
            transition.cover_required.store(true, Ordering::Release);
            retire(world, scene, &device, &mut targets, request);
        }
        if let (Some(request), Some(view)) = (desired, actual) {
            install_prepared(&mut targets, &device, request, view);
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
            .is_some_and(|(request, format, owner)| {
                desired.is_some_and(|desired| desired.matches(request))
                    && actual.is_some_and(|view| view.matches(request) && view.format == *format)
                    && owner.wgpu_device() == device.wgpu_device()
            });
        if !covered || installed {
            prepare_with_cache(world, &mut targets.active);
            if let Some(view) = reservation_view
                && let Some(samples) = targets.reservation.inactive_samples(view)
            {
                targets.active.get(
                    &device,
                    sampled_color_descriptor(view.size(), view.color_format, samples),
                );
            }
            targets.active.update();
        } else if let Some(scene) = scene_entity {
            // The previous ViewTarget must not be queued or drawn through a resize.
            world.entity_mut(scene).remove::<ViewTarget>();
        }
        if let Some((entity, usage)) = ui_usage {
            prepare_cover(world, &mut targets, &device, entity, usage, scene_entity);
        }
        world.insert_resource(normal);
        if ui.is_none()
            && let Some(size) = actual.and_then(|view| view.size)
            && let Some(output) = scene_entity
                .and_then(|scene| world.get::<ViewTarget>(scene))
                .and_then(ViewTarget::out_texture_view_format)
        {
            let output_size = scene_entity
                .and_then(|entity| world.get::<crate::display::resolution::ScaledOutput>(entity))
                .map_or(size, |scaled| scaled.0);
            warm_cover(world, &mut targets, &device, output_size, output);
        }
    });
}

fn prepare_cover(
    world: &mut World,
    targets: &mut Targets,
    device: &RenderDevice,
    entity: Entity,
    usage: CameraMainTextureUsages,
    scene_entity: Option<Entity>,
) {
    world.entity_mut(entity).insert(usage);
    let scene_usage = scene_entity.and_then(|scene| {
        world
            .entity_mut(scene)
            .take::<CameraMainTextureUsages>()
            .map(|usage| (scene, usage))
    });
    prepare_with_cache(world, &mut targets.cover);
    targets.cover.update();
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

fn install_prepared(
    targets: &mut Targets,
    device: &RenderDevice,
    request: &Request,
    view: SceneView,
) {
    if !view.matches(request)
        || !targets
            .spare
            .as_ref()
            .is_some_and(|spare| request.matches(&spare.request))
    {
        return;
    }
    let spare = targets.spare.take().expect("matching allocation");
    if view.format != spare.format || spare.device.wgpu_device() != device.wgpu_device() {
        request.stage.store(0, Ordering::Release);
        spare.discard();
        return;
    }
    discard(std::mem::replace(&mut targets.active, spare.cache));
    if let Some(depth) = spare.depth {
        discard(std::mem::replace(&mut targets.depth, depth));
    }
    targets.installed = Some((request.clone(), spare.format, spare.device));
    debug!(hdr = request.hdr, ?request.samples, size = ?request.size, "Installed prepared graphics targets");
}

fn warm_cover(
    world: &mut World,
    targets: &mut Targets,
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
            None,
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
            allocate(
                Request::new(false, size, Msaa::Off),
                device,
                format,
                usage,
                None,
            )
        }));
    }
}

fn wants_early_release(hdr: bool, samples: Msaa, request: &Request) -> bool {
    hdr && !request.hdr || samples != request.samples
}

fn prepare_depth(world: &mut World) {
    let mut views = world.query_filtered::<
        (&Camera3d, &ExtractedCamera, &Msaa, Has<DepthPrepass>),
        With<ViewTarget>,
    >();
    let Some(target) = views
        .iter(world)
        .find_map(|(scene, camera, samples, prepass)| {
            Some(DepthTarget::new(
                scene,
                prepass,
                camera.physical_target_size?,
                *samples,
            ))
        })
    else {
        return;
    };
    let shared = world
        .remove_resource::<TextureCache>()
        .expect("Bevy texture cache");
    world.resource_scope(|world, mut targets: Mut<Targets>| {
        world.insert_resource(std::mem::take(&mut targets.depth));
        world
            .run_system_cached(prepare_core_3d_depth_textures)
            .expect("Bevy depth target preparation");
        targets.depth = world
            .remove_resource::<TextureCache>()
            .expect("scene depth cache");
        if let Some(inactive) = targets.reservation.inactive_depth(target) {
            targets
                .depth
                .get(world.resource::<RenderDevice>(), inactive.descriptor());
        }
        targets.depth.update();
        targets.depth_target = Some(target);
    });
    world.insert_resource(shared);
}

fn retire(
    world: &mut World,
    scene: Entity,
    device: &RenderDevice,
    targets: &mut Targets,
    request: &Request,
) {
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
    if targets
        .depth_target
        .is_some_and(|depth| depth.size != request.size || depth.samples != request.samples)
    {
        if let Some(depth) = world.get::<ViewDepthStencilTexture>(scene) {
            depth.texture().destroy();
        }
        world.entity_mut(scene).remove::<ViewDepthStencilTexture>();
        targets.depth_target = None;
        drop(std::mem::take(&mut targets.depth));
    }
    drop(std::mem::take(&mut targets.active));
    targets.installed = None;
    if let Err(error) = device.poll(PollType::Poll) {
        debug!(?error, "Could not poll retired color targets");
    }
    debug!("Retired scene targets under the Settings cover");
}

fn prepare_with_cache(world: &mut World, cache: &mut TextureCache) {
    world.insert_resource(std::mem::take(cache));
    world
        .run_system_cached(prepare_view_targets)
        .expect("Bevy view target preparation");
    *cache = world
        .remove_resource::<TextureCache>()
        .expect("camera color cache");
}

impl Prepared {
    fn discard(self) {
        discard(self.cache);
        if let Some(depth) = self.depth {
            discard(depth);
        }
    }
}

fn discard(cache: TextureCache) {
    if !cache.is_empty() {
        AsyncComputeTaskPool::get()
            .spawn(async move { drop(cache) })
            .detach();
    }
}

type TargetViews<'w, 's> = Query<
    'w,
    's,
    (
        &'static ExtractedCamera,
        &'static CameraMainTextureUsages,
        Option<&'static ViewTarget>,
        &'static Msaa,
        Option<&'static Camera3d>,
        Has<DepthPrepass>,
    ),
>;

fn progress(
    transition: Option<Res<Transition>>,
    (device, hdr_format): (Res<RenderDevice>, Res<HdrColorFormat>),
    spinner: Option<Res<spinner::Spinner>>,
    pipelines: Res<PipelineCache>,
    cameras: Res<SortedCameras>,
    views: TargetViews,
    mut targets: ResMut<Targets>,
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
                samples = ?prepared.request.samples,
                "Prepared replacement graphics targets"
            );
            targets.spare = Some(prepared);
        } else {
            prepared.discard();
        }
    }
    if targets
        .spare
        .as_ref()
        .is_some_and(|spare| !desired.is_some_and(|r| r.matches(&spare.request)))
        && let Some(obsolete) = targets.spare.take()
    {
        obsolete.discard();
    }
    // The spinner does not render either camera. Resume checking view readiness
    // when the normal render graph runs again.
    if spinner.is_some_and(|spinner| spinner.active) {
        return;
    }
    let ui = views.iter().find_map(|(camera, _, view, ..)| {
        (camera.order == cover::ORDER).then_some((camera, view?))
    });
    targets.presented_cover = ui.and_then(|(camera, view)| {
        view.needs_present()
            .then_some((camera.physical_target_size?, device.clone()))
    });
    let Some(request) = desired else { return };
    let Some((camera, usage, view, samples, scene, depth_prepass)) = views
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
    if request.allocated() && request.targets(camera.hdr, request.size, *samples) && view.is_some()
    {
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
    if targets.reuses_reservation(camera.hdr, *samples, request)
        && targets.presented_cover.is_some()
    {
        request.stage.store(1, Ordering::Release);
        debug!(?request.samples, "Using reserved MSAA attachments");
        return;
    }
    if transition.as_ref().is_some_and(|t| !t.needs_cover())
        && ui.is_some()
        && wants_early_release(camera.hdr, *samples, request)
    {
        // Let the next prepare pass retire the old view after this cover submission.
        return;
    }
    let format = if request.hdr {
        hdr_format.0
    } else {
        let Some(format) = output.and_then(ViewTarget::out_texture_view_format) else {
            return;
        };
        sdr_view_format(format)
    };
    let depth = scene
        .map(|scene| DepthTarget::new(scene, depth_prepass, request.size, request.samples))
        .filter(|depth| Some(*depth) != targets.depth_target);
    let (request, device, usage) = (request.clone(), device.clone(), usage.0);
    targets.task = Some(
        AsyncComputeTaskPool::get()
            .spawn(async move { allocate(request, device, format, usage, depth) }),
    );
}

fn sdr_view_format(output: TextureFormat) -> TextureFormat {
    match output {
        TextureFormat::Bgra8UnormSrgb => TextureFormat::Rgba8UnormSrgb,
        other => other,
    }
}

fn target_descriptor(
    size: UVec2,
    format: TextureFormat,
    usage: TextureUsages,
) -> TextureDescriptor<'static> {
    let view_formats: &'static [TextureFormat] = match format {
        TextureFormat::Bgra8Unorm => &[TextureFormat::Bgra8UnormSrgb],
        TextureFormat::Rgba8Unorm => &[TextureFormat::Rgba8UnormSrgb],
        _ => &[],
    };
    TextureDescriptor {
        label: None,
        size: Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats,
    }
}

fn sampled_color_descriptor(
    size: UVec2,
    format: TextureFormat,
    samples: Msaa,
) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: Some("main_texture_sampled"),
        sample_count: samples.samples(),
        ..target_descriptor(size, format, TextureUsages::RENDER_ATTACHMENT)
    }
}

fn allocate(
    request: Request,
    device: RenderDevice,
    format: TextureFormat,
    usage: TextureUsages,
    depth: Option<DepthTarget>,
) -> Prepared {
    let mut cache = TextureCache::default();
    let base = target_descriptor(request.size, format, usage);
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
            sampled_color_descriptor(request.size, format, request.samples),
        );
    }
    cache.update();
    let depth = depth.map(|target| {
        let mut depth = TextureCache::default();
        depth.get(&device, target.descriptor());
        depth.update();
        depth
    });
    Prepared {
        request,
        device,
        format,
        cache,
        depth,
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

    fn transition_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.insert_resource(Values::new(nfm_config::Settings::default()))
            .init_resource::<Panel>()
            .init_resource::<Store>()
            .init_resource::<RenderingSettings>()
            .init_resource::<Transition>()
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
    fn scaled_hdr_transition_keeps_the_cover_at_output_size() {
        let (mut app, _, window) = transition_app();
        let output = app.world().get::<Window>(window).unwrap().physical_size();
        app.world_mut()
            .write_message(Change::Adjust(Row::Resolution, true));
        app.world_mut()
            .write_message(Change::Adjust(Row::Hdr, true));
        app.world_mut().write_message(Change::Back);
        app.update();
        let request = current_request(&app);
        assert_eq!(request.output_size, output);
        assert_eq!(request.size, output / 2);
        assert!(request.matches_display(&app.world().resource::<Values>().display, output));
    }

    #[test]
    fn msaa_reversals_keep_the_original_targets_until_back() {
        let (mut app, camera, _) = transition_app();
        for i in 0..12 {
            app.world_mut()
                .write_message(Change::Adjust(Row::Msaa, i % 2 == 0));
            app.update();
            assert_eq!(*app.world().get::<Msaa>(camera).unwrap(), Msaa::Sample2);
            assert!(!app.world().resource::<Transition>().active());
        }
        app.world_mut().write_message(Change::Back);
        app.update();
        assert!(!app.world().resource::<Panel>().open);
        assert!(!app.world().resource::<Transition>().active());
    }

    #[test]
    fn combined_edit_applies_only_after_allocation_and_waits_for_the_scene() {
        let (mut app, camera, _) = transition_app();
        app.world_mut()
            .write_message(Change::Adjust(Row::Hdr, true));
        app.world_mut()
            .write_message(Change::Adjust(Row::Msaa, true));
        app.world_mut().write_message(Change::Back);
        app.update();
        let request = current_request(&app);
        assert_eq!((request.hdr, request.samples), (false, Msaa::Sample4));
        assert!(app.world().resource::<Panel>().closing);
        assert!(app.world().get::<Hdr>(camera).is_some());
        assert_eq!(*app.world().get::<Msaa>(camera).unwrap(), Msaa::Sample2);
        let rendering = app.world().resource::<RenderingSettings>();
        assert!(rendering.hdr);
        assert_eq!(rendering.msaa, nfm_config::MsaaSamples::Two);

        app.world_mut()
            .write_message(Change::Adjust(Row::Msaa, true));
        request.stage.store(1, Ordering::Release);
        app.update();
        assert!(app.world().get::<Hdr>(camera).is_none());
        assert_eq!(*app.world().get::<Msaa>(camera).unwrap(), Msaa::Sample4);
        assert_eq!(
            app.world().resource::<RenderingSettings>().msaa,
            nfm_config::MsaaSamples::Four
        );
        assert!(!app.world().resource::<Panel>().warm_scene);
        request.stage.store(2, Ordering::Release);
        app.update();
        assert!(app.world().resource::<Panel>().warm_scene);
        assert!(app.world().resource::<Panel>().open);
        request.stage.store(3, Ordering::Release);
        app.update();
        assert!(!app.world().resource::<Panel>().open);
        assert!(!app.world().resource::<Transition>().active());
    }

    #[test]
    fn covered_edits_commit_only_the_final_choice_on_back() {
        for toggles in [20, 21] {
            let (mut app, camera, _) = transition_app();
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
    fn a_stalled_request_returns_to_the_normal_renderer() {
        let (mut app, camera, _) = transition_app();
        app.world_mut()
            .write_message(Change::Adjust(Row::Msaa, true));
        app.world_mut().write_message(Change::Back);
        app.update();
        let mut transition = app.world_mut().resource_mut::<Transition>();
        transition.cover_required.store(true, Ordering::Release);
        transition.request.as_mut().unwrap().started -= Duration::from_secs(31);
        app.update();
        assert_eq!(*app.world().get::<Msaa>(camera).unwrap(), Msaa::Sample4);
        assert!(!app.world().resource::<Transition>().active());
        app.update();
        assert!(!app.world().resource::<Panel>().open);
    }

    #[test]
    fn resize_supersedes_a_finished_frame_before_the_cover_can_close() {
        let (mut app, camera, window) = transition_app();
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
