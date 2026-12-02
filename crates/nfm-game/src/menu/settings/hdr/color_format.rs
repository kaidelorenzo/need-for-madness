//! Select the floating-point scene format before Bevy specializes the view.
use crate::presentation::RaceCamera;
use bevy::{
    app::SubApp,
    camera::Hdr,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderStartup, RenderSystems,
        camera::{CameraMainPassTextureFormats, ExtractedCamera, extract_cameras},
        render_resource::{TextureFormat, TextureFormatFeatureFlags, TextureUsages, WgpuFeatures},
        renderer::{RenderAdapter, RenderAdapterInfo, RenderDevice},
        settings::Backends,
        sync_world::RenderEntity,
        view::ExtractedView,
    },
    ui_render::extract_ui_camera_view,
};

#[derive(Resource)]
pub(super) struct HdrColorFormat(pub(super) TextureFormat);

pub(super) fn install(render: &mut SubApp) {
    render
        .add_systems(RenderStartup, select)
        .add_systems(
            ExtractSchedule,
            select_ui_format
                .after(extract_cameras)
                .before(extract_ui_camera_view)
                .run_if(uses_packed_format),
        )
        .add_systems(
            Render,
            select_scene_format
                .after(RenderSystems::ExtractCommands)
                .before(RenderSystems::CreateViews)
                .run_if(uses_packed_format),
        );
}

fn select(
    mut commands: Commands,
    info: Res<RenderAdapterInfo>,
    adapter: Res<RenderAdapter>,
    device: Res<RenderDevice>,
) {
    let packed = TextureFormat::Rg11b10Ufloat;
    let capabilities = adapter.get_texture_format_features(packed);
    let format = if Backends::from(info.backend) == Backends::VULKAN
        && device
            .features()
            .contains(WgpuFeatures::RG11B10UFLOAT_RENDERABLE)
        && capabilities.allowed_usages.contains(
            TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC,
        )
        && capabilities.flags.contains(
            TextureFormatFeatureFlags::BLENDABLE
                | TextureFormatFeatureFlags::FILTERABLE
                | TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
        )
        && capabilities.flags.sample_count_supported(2)
        && capabilities.flags.sample_count_supported(4)
    {
        packed
    } else {
        TextureFormat::Rgba16Float
    };
    debug!(?format, "Selected HDR scene color format");
    commands.insert_resource(HdrColorFormat(format));
}

fn uses_packed_format(format: Res<HdrColorFormat>) -> bool {
    format.0 == TextureFormat::Rg11b10Ufloat
}

type HdrRaceCameras<'w, 's> = Query<'w, 's, RenderEntity, (With<RaceCamera>, With<Hdr>)>;

fn select_ui_format(
    format: Res<HdrColorFormat>,
    cameras: Extract<HdrRaceCameras>,
    mut formats: ResMut<CameraMainPassTextureFormats>,
) {
    // The game camera draws an opaque scene. UI blends over that scene.
    // Separate cameras can still depend on their intermediate target's alpha.
    for camera in &cameras {
        if let Some(target) = formats.0.get_mut(&camera) {
            *target = format.0;
        }
    }
}

fn select_scene_format(
    formats: Res<CameraMainPassTextureFormats>,
    mut views: Query<(Entity, &mut ExtractedView), With<ExtractedCamera>>,
) {
    for (entity, mut view) in &mut views {
        if let Some(&format) = formats.0.get(&entity)
            && view.target_format != format
        {
            view.target_format = format;
        }
    }
}
