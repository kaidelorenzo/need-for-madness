import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{lights, view},
    mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    shadows::fetch_directional_shadow,
};

// The track has one sun. Use diffuse lighting and sky fill without the
// general clustered light loop, specular response or environment reflections.
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let surface = pbr_input_from_standard_material(in, is_front);
    var color = surface.material.base_color;
    // Authored markings keep their original brightness.
    if (surface.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        var irradiance = lights.ambient_color.rgb;
        if lights.n_directional_lights > 0u {
            let sun = lights.directional_lights[0];
            let cosine = max(dot(surface.N, sun.direction_to_light), 0.0);
            var visibility = 1.0;
            if (sun.flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
                let view_z = (view.view_from_world * surface.world_position).z;
                visibility = fetch_directional_shadow(0u, surface.world_position,
                    surface.world_normal, view_z, surface.frag_coord.xy);
            }
            irradiance += sun.color.rgb * (cosine * visibility / 3.14159265);
        }
        color = vec4(color.rgb * irradiance * view.exposure, color.a);
    }
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(surface, color);
    return out;
}
