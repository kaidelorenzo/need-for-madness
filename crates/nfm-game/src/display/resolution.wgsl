// The main pass occupies the upper left of the full-size attachment.
// Integer texel coordinates replicate every sample exactly, including thirds.
@group(0) @binding(0) var scene: texture_2d<f32>;

@fragment
fn expand_2(@builtin(position) pixel: vec4<f32>, @location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return textureLoad(scene, vec2<u32>(pixel.xy) / 2u, 0);
}

@fragment
fn expand_3(@builtin(position) pixel: vec4<f32>, @location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return textureLoad(scene, vec2<u32>(pixel.xy) / 3u, 0);
}

@fragment
fn expand_4(@builtin(position) pixel: vec4<f32>, @location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return textureLoad(scene, vec2<u32>(pixel.xy) / 4u, 0);
}
