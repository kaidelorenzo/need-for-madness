//! Keep the startup surface frame until the initial preview meshes are prepared.
use crate::{menu::PreviewStatus, presentation::PreviewGraphics};
use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        mesh::RenderMesh,
        render_asset::RenderAssets,
        render_resource::{PollType, SurfaceTexture},
        renderer::{RenderDevice, render_system},
        sync_world::MainEntity,
        view::ExtractedWindow,
    },
    window::PrimaryWindow,
};
use std::time::{Duration, Instant};

#[derive(Resource)]
struct StartupPresentation {
    deadline: Instant,
    primary: Option<Entity>,
    preview: Option<Entity>,
    meshes: Vec<AssetId<Mesh>>,
    release: bool,
    held: Option<(Entity, SurfaceTexture)>,
    submitted_hidden_frame: bool,
}

pub(super) fn install(app: &mut App) {
    app.sub_app_mut(RenderApp)
        .insert_resource(StartupPresentation {
            deadline: Instant::now() + Duration::from_secs(5),
            primary: None,
            preview: None,
            meshes: Vec::new(),
            release: false,
            held: None,
            submitted_hidden_frame: false,
        })
        .add_systems(
            ExtractSchedule,
            extract.run_if(resource_exists::<StartupPresentation>),
        )
        .add_systems(
            Render,
            (
                hold.after(RenderSystems::Prepare).before(render_system),
                restore.after(render_system).before(RenderSystems::Cleanup),
            )
                .run_if(resource_exists::<StartupPresentation>),
        );
}

fn extract(
    mut gate: ResMut<StartupPresentation>,
    window: Extract<Query<Entity, With<PrimaryWindow>>>,
    status: Extract<Option<Res<PreviewStatus>>>,
    graphics: Extract<Option<Res<PreviewGraphics>>>,
    children: Extract<Query<&Children>>,
    meshes: Extract<Query<&Mesh3d>>,
) {
    gate.primary = window.single().ok();
    gate.release = gate.primary.is_none()
        || Instant::now() >= gate.deadline
        || status
            .as_deref()
            .is_some_and(|status| !matches!(status, PreviewStatus::Loading));
    let root = graphics.as_ref().map(|graphics| graphics.1);
    if root != gate.preview {
        gate.preview = root;
        gate.meshes.clear();
        if let Some(root) = root {
            gate.meshes.extend(
                std::iter::once(root)
                    .chain(children.iter_descendants(root))
                    .filter_map(|entity| meshes.get(entity).ok().map(|mesh| mesh.0.id())),
            );
        }
    }
}

fn hold(
    mut gate: ResMut<StartupPresentation>,
    mut windows: Query<(Entity, &MainEntity, &mut ExtractedWindow)>,
    device: Res<RenderDevice>,
    meshes: Res<RenderAssets<RenderMesh>>,
) {
    let ready =
        !gate.meshes.is_empty() && gate.meshes.iter().all(|mesh| meshes.get(*mesh).is_some());
    if gate.release || ready {
        if gate.submitted_hidden_frame {
            drain(&device);
            for (_, main, mut window) in &mut windows {
                if gate.primary == Some(main.id()) {
                    window.needs_initial_present = true;
                }
            }
        }
        debug!(ready, "Released startup presentation");
        gate.release = true;
        return;
    }
    for (entity, main, mut window) in &mut windows {
        if gate.primary == Some(main.id())
            && let Some(texture) = window.swap_chain_texture.take()
        {
            // The prepared ViewTarget can still draw. Removing the surface
            // texture from the window keeps Bevy from presenting this frame.
            gate.held = Some((entity, texture));
            return;
        }
    }
}

fn restore(
    mut commands: Commands,
    mut gate: ResMut<StartupPresentation>,
    mut windows: Query<&mut ExtractedWindow>,
    device: Res<RenderDevice>,
) {
    if gate.release {
        commands.remove_resource::<StartupPresentation>();
        return;
    }
    if let Some((entity, texture)) = gate.held.take()
        && let Ok(mut window) = windows.get_mut(entity)
    {
        window.swap_chain_texture = Some(texture);
        gate.submitted_hidden_frame = true;
        drain(&device);
    }
}

fn drain(device: &RenderDevice) {
    if let Err(error) = device.poll(PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_millis(75)),
    }) {
        debug!(?error, "Startup GPU wait did not complete");
    }
}
