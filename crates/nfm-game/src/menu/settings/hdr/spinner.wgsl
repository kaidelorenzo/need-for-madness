struct SpinnerVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) screen: vec2<f32>,
    @location(1) @interpolate(flat) direction: vec2<f32>,
}

@vertex
fn spinner_vertex(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) phase: u32,
) -> SpinnerVertex {
    let positions = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    let position = positions[vertex];
    let angle = f32(phase) * 6.28318530718 / 120.0;
    return SpinnerVertex(vec4(position, 0.0, 1.0), position, vec2(cos(angle), sin(angle)));
}

@fragment
fn spinner_fragment(input: SpinnerVertex) -> @location(0) vec4<f32> {
    let point = input.screen;
    let radius = length(point);
    let ring = 1.0 - smoothstep(0.017, 0.025, abs(radius - 0.22));
    let along = clamp(dot(point, input.direction) / max(radius, 0.001), 0.0, 1.0);
    let brightness = ring * (0.15 + 0.85 * along * along);
    return vec4(mix(vec3(0.0), vec3(0.10, 0.51, 0.70), brightness), 1.0);
}
