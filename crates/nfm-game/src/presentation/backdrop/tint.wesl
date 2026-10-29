import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
};

struct Tint { parameters: vec4<f32>, sky: vec4<f32>, ground: vec4<f32>, fog: vec4<f32>, }
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> tint: Tint;

fn to_srgb(linear: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(max(linear, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055,
        linear * 12.92, linear <= vec3(0.0031308));
}
fn to_linear(srgb: vec3<f32>) -> vec3<f32> {
    return select(pow((srgb + 0.055) / 1.055, vec3(2.4)), srgb / 12.92, srgb <= vec3(0.04045));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // UV0/UV1 hold a constant world-space sample for each authored face/ridge.
    // Preserve face shading across the mesh's internal triangulation diagonals.
    let sample = vec3(in.uv.x, in.uv_b.x, in.uv.y);
    let delta = (sample - view.world_position) / (0.01 * tint.parameters.x);
    let first_half_band = floor(tint.parameters.y / 2.0);
    var color = round(clamp(to_srgb(in.color.rgb), vec3(0.0), vec3(1.0)) * 255.0);
    if tint.parameters.w < 0.5 {
        // Medium.drawclouds: one source fog blend for every crossed fade band,
        // narrowing the byte color after each blend, and fade[7] visibility.
        let distance = floor(length(delta));
        if distance >= first_half_band * 9.0 { discard; }
        for (var band = 1u; band <= 16u; band += 1u) {
            if distance > first_half_band * f32(band + 1u) {
                color = floor((color * tint.parameters.z + tint.fog.rgb) / (tint.parameters.z + 1.0));
            }
        }
    } else {
        // Medium.drawmountains: horizontal ridge range and actual camera
        // altitude in the original Y-down world, including the source limits.
        let source_camera_y = 250.0 - view.world_position.y / 0.01;
        var blend = floor(length(delta.xz)) / 2500.0
            + (8000.0 - first_half_band * 2.0) / 1000.0 - 2.0
            - (abs(source_camera_y) - 250.0) / 5000.0;
        if blend <= 0.0 || blend >= 10.0 { discard; }
        blend = max(blend, 3.5);
        color = floor((color + tint.ground.rgb + tint.sky.rgb * blend + tint.fog.rgb * blend) / (2.0 + 2.0 * blend));
    }
    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color = vec4(to_linear(color / 255.0), 1.0);
    var out: FragmentOutput;
    // Keep Bevy's normal HDR/LDR display transform; ordinary road fog is disabled
    // for this material so it cannot be applied again to the expanded geometry.
    out.color = main_pass_post_lighting_processing(pbr, pbr.material.base_color);
    return out;
}
