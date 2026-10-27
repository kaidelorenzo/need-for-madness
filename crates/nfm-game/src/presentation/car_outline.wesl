import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

struct Outline { settings: vec4<f32>, }
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> outline: Outline;

fn half_srgb(linear: vec3<f32>) -> vec3<f32> {
    let srgb = select(1.055 * pow(max(linear, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055,
        linear * 12.92, linear <= vec3(0.0031308)) * 0.5;
    return select(pow((srgb + 0.055) / 1.055, vec3(2.4)), srgb / 12.92, srgb <= vec3(0.04045));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // UV0 carries the first two barycentric coordinates; UV1 carries a constant
    // authored-edge mask. Cars have vertex paint and no texture UV mapping.
    let bary = vec3(in.uv, 1.0 - in.uv.x - in.uv.y);
    let gradient = max(sqrt(dpdx(bary) * dpdx(bary) + dpdy(bary) * dpdy(bary)), vec3(0.000001));
    let distance = bary / gradient;
    let mask = u32(round(in.uv_b.x));
    let width = outline.settings.x * outline.settings.y;
    let edge = 1.0 - smoothstep(vec3(max(width - 0.5, 0.0)), vec3(width + 0.5), distance);
    let enabled = vec3(f32(mask & 1u), f32((mask >> 1u) & 1u), f32((mask >> 2u) & 1u));
    // A distant thin panel must not turn into a solid black triangle.
    let altitude = 1.0 / max(max(gradient.x, gradient.y), gradient.z);
    let fade = smoothstep(2.0 * width, 6.0 * width, altitude);
    let coverage = max(max(edge.x * enabled.x, edge.y * enabled.y), edge.z * enabled.z) * fade;
    var pbr = pbr_input_from_standard_material(in, is_front);
    pbr.material.base_color.a = mix(pbr.material.base_color.a, 1.0, coverage);
    pbr.material.base_color = alpha_discard(pbr.material.flags, pbr.material.alpha_cutoff, pbr.material.base_color);
    var out: FragmentOutput;
    if (pbr.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr);
    } else {
        out.color = pbr.material.base_color;
    }
    var border = vec3(0.0);
    if outline.settings.z > 0.0 {
        border = half_srgb(in.color.rgb);
    }
    out.color = vec4(mix(out.color.rgb, border, coverage), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}
