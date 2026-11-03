//! Full-height non-solid artwork, drawn over ground and before ordinary solids.
//! Painter ordering handles relief overlap; the pass never writes relief depth.
mod order;
mod pass;
use bevy::{
    asset::AssetEventSystems,
    mesh::Indices,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    render::render_resource::{
        AsBindGroup, DepthBiasState, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
};
pub(super) use order::{Builder, Prepared};

pub(crate) type ReliefMaterial = ExtendedMaterial<StandardMaterial, Relief>;
#[derive(Asset, AsBindGroup, TypePath, Clone, Default, Debug)]
pub(crate) struct Relief {}
impl MaterialExtension for Relief {
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn enable_oit() -> bool {
        false
    }
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let depth = descriptor
            .depth_stencil
            .as_mut()
            .expect("3D relief has depth testing");
        depth.depth_write_enabled = Some(false);
        depth.bias = DepthBiasState::default();
        for target in descriptor
            .fragment
            .as_mut()
            .expect("relief has color")
            .targets
            .iter_mut()
            .flatten()
        {
            target.blend = None;
        }
        Ok(())
    }
}
fn material() -> ReliefMaterial {
    let mut base = super::track_material();
    base.alpha_mode = AlphaMode::Blend; // Reuse Bevy's sorted material queue; our pass draws it before solids.
    base.depth_bias = 0.0;
    ReliefMaterial {
        base,
        extension: Relief::default(),
    }
}
pub(super) fn install(app: &mut App) {
    if app
        .world()
        .contains_resource::<Assets<bevy::shader::Shader>>()
    {
        app.add_plugins(MaterialPlugin::<ReliefMaterial>::default());
    }
    app.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<ReliefMaterial>>();
    app.add_plugins((
        bevy::render::extract_component::ExtractComponentPlugin::<StageOrder>::default(),
        pass::Plugin,
    ));
    app.add_systems(
        PostUpdate,
        (materialize, sort)
            .chain()
            .after(bevy::transform::TransformSystems::Propagate)
            .before(AssetEventSystems)
            .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
    );
}
/// These private phases use Bevy's material queue, then render within the main pass.
#[derive(
    Component, Clone, Copy, PartialEq, Eq, bevy::render::extract_component::ExtractComponent,
)]
#[extract_app(bevy::render::RenderApp)]
pub(in crate::presentation) enum StageOrder {
    /// Opaque artwork routed through the sorted phase. Smaller keys draw first;
    /// negating the polygon depth bias therefore puts the visible layer first.
    Ground(i32),
    Relief,
}

pub(in crate::presentation) fn opaque_pipeline(descriptor: &mut RenderPipelineDescriptor) {
    let depth = descriptor.depth_stencil.as_mut().expect("3D stage depth");
    depth.depth_write_enabled = Some(true);
    for target in descriptor
        .fragment
        .as_mut()
        .expect("stage color")
        .targets
        .iter_mut()
        .flatten()
    {
        target.blend = None;
    }
}

impl Prepared {
    pub fn spawn(self, commands: &mut ChildSpawnerCommands, overview_root: Entity) {
        commands.spawn((
            Pending {
                prepared: Some(self),
                overview_root,
            },
            Transform::default(),
            Visibility::default(),
            bevy::light::NotShadowCaster,
        ));
    }
}
#[derive(Component)]
struct Pending {
    pub prepared: Option<order::Prepared>,
    pub overview_root: Entity,
}
#[derive(Component)]
struct Ordered {
    tree: order::Node,
    mesh: Handle<Mesh>,
    overview_root: Entity,
    current: Vec<u32>,
    scratch: Vec<u32>,
}
fn materialize(
    mut commands: Commands,
    mut pending: Query<(Entity, &mut Pending)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ReliefMaterial>>,
) {
    for (entity, mut pending) in &mut pending {
        let Some(prepared) = pending.prepared.take() else {
            continue;
        };
        let current = match prepared.mesh.indices().expect("relief is indexed") {
            Indices::U32(v) => v.clone(),
            Indices::U16(_) => unreachable!(),
        };
        let mesh = meshes.add(prepared.mesh);
        commands.entity(entity).remove::<Pending>().insert((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(materials.add(material())),
            StageOrder::Relief,
            Ordered {
                tree: prepared.tree,
                mesh,
                overview_root: pending.overview_root,
                current,
                scratch: Vec::new(),
            },
        ));
    }
}
fn sort(
    cameras: Query<(&Camera, &GlobalTransform, &Projection), With<Camera3d>>,
    visibility: Query<&Visibility>,
    mut batches: Query<&mut Ordered>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some((_, pose, projection)) = cameras.iter().find(|(camera, _, _)| camera.is_active) else {
        return;
    };
    let view = match projection {
        Projection::Orthographic(_) => (-*pose.forward()).extend(0.0).as_dvec4(),
        _ => pose.translation().extend(1.0).as_dvec4(),
    };
    for mut batch in &mut batches {
        let show = visibility
            .get(batch.overview_root)
            .is_ok_and(|v| *v != Visibility::Hidden);
        let Ordered {
            tree,
            mesh,
            current,
            scratch,
            ..
        } = &mut *batch;
        scratch.clear();
        tree.order(view, show, scratch);
        if scratch == current {
            continue;
        }
        if let Some(mut asset) = meshes.get_mut(&*mesh) {
            let Some(Indices::U32(indices)) = asset.indices_mut() else {
                unreachable!()
            };
            indices.clone_from(scratch);
            std::mem::swap(current, scratch);
        }
    }
}
#[cfg(test)]
mod render_tests;
#[cfg(test)]
mod tests;
