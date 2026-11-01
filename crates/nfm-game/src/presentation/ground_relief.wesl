// Static stage meshes: retain Bevy's decompression, transforms and PBR inputs.
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

struct Relief { plane: vec4<f32>, }
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> relief: Relief;

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let v = decompress_vertex(input, input.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(input.instance_index);
    var out: VertexOutput;
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(v.position, 1.0));
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, input.instance_index);
    out.position = position_world_to_clip(out.world_position.xyz);
    out.color = v.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = input.instance_index;

    // Transform the support plane, not the artwork. Holding clip x/y/w fixed
    // preserves the projected silhouette. Solve ax+by+cz+dw=0 for clip z.
    // Plane depth is affine in screen coordinates, so triangle interpolation
    // remains exact for perspective and orthographic views. No fragment-depth
    // output, extra camera, screen texture or disabled depth test is needed.
    let plane = transpose(view.world_from_clip) * relief.plane;
    if plane.z != 0.0 {
        out.position.z = -(dot(plane.xy, out.position.xy) + plane.w * out.position.w) / plane.z;
    }
    return out;
}
