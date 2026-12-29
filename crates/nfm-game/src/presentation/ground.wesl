import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    mesh_view_bindings::{lights, view},
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    pbr_ambient::ambient_light,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{calculate_F0_dielectric, main_pass_post_lighting_processing},
    pbr_lighting::{LightingInput, LAYER_BASE, F_AB, perceptualRoughnessToRoughness, directional_light},
    pbr_types::{PbrInput, STANDARD_MATERIAL_FLAGS_UNLIT_BIT},
    shadows::fetch_directional_shadow,
};

// Opaque track, relief and field surfaces are nonmetallic, with one sun and sky fill.
// Keep Bevy's BRDF but avoid loading cluster lists for every track pixel.
fn ground_light(surface: PbrInput) -> vec3<f32> {
    let albedo = surface.material.base_color.rgb;
    let roughness = surface.material.perceptual_roughness;
    let f0 = calculate_F0_dielectric(surface.material.reflectance);
    let nv = max(dot(surface.N, surface.V), 0.0001);
    let ambient = ambient_light(surface.world_position, surface.N, surface.V,
        nv, albedo, f0, roughness, surface.diffuse_occlusion);
    if lights.n_directional_lights == 0u {
        return ambient;
    }

    var sun: LightingInput;
    sun.layers[LAYER_BASE].N = surface.N;
    sun.layers[LAYER_BASE].NdotV = nv;
    sun.layers[LAYER_BASE].perceptual_roughness = roughness;
    sun.layers[LAYER_BASE].roughness = perceptualRoughnessToRoughness(roughness);
    sun.V = surface.V;
    sun.diffuse_color = albedo;
    sun.F0_dielectric = f0;
    sun.F_ab = F_AB(roughness, nv);

    var visibility = 1.0;
    if (surface.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u &&
        (lights.directional_lights[0].flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
        let view_z = (view.view_from_world * surface.world_position).z;
        visibility = fetch_directional_shadow(0u, surface.world_position,
            surface.world_normal, view_z, surface.frag_coord.xy) * surface.directional_shadow_factor;
    }
    return ambient + directional_light(0u, &sun, true) * visibility;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let surface = pbr_input_from_standard_material(in, is_front);
    var color = surface.material.base_color;
    @if(!NFM_PRELIT)
    if (surface.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        color = vec4(ground_light(surface) * view.exposure, color.a);
    }
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(surface, color);
    return out;
}
