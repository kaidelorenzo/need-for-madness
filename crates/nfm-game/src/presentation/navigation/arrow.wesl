import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Arrow {
    color: vec4<f32>,
    direction: vec4<f32>,
}
@group(1) @binding(0) var<uniform> arrow: Arrow;

// Signed distance to the authored seven-corner silhouette. Filled head and
// narrow shaft remain distinguishable even when the target is directly behind.
fn outline(p: vec2<f32>) -> f32 {
    let vertices = array<vec2<f32>, 7>(
        vec2(0.0, 1.2), vec2(-0.68, 0.22), vec2(-0.15, 0.22),
        vec2(-0.15, -1.0), vec2(0.15, -1.0),
        vec2(0.15, 0.22), vec2(0.68, 0.22),
    );
    var distance_squared = 100.0;
    var inside = false;
    for (var i = 0u; i < 7u; i += 1u) {
        let a = vertices[i];
        let b = vertices[(i + 1u) % 7u];
        let edge = b - a;
        let nearest = a + edge * clamp(dot(p - a, edge) / dot(edge, edge), 0.0, 1.0);
        distance_squared = min(distance_squared, dot(p - nearest, p - nearest));
        if ((a.y > p.y) != (b.y > p.y)) {
            if (p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x) {
                inside = !inside;
            }
        }
    }
    return sqrt(distance_squared) * select(1.0, -1.0, inside);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let screen = (in.uv - 0.5) * vec2(in.size.x / in.size.y, 1.0) * 1.6;
    // Invert perspective onto a horizontal plane viewed obliquely from above.
    // Eye distance 4.5, focal length 4, elevation sin/cos 0.6/0.8.
    // The near arrowhead grows and points down when behind; the far head
    // recedes and points up when ahead. No extra camera, texture or world mesh.
    let forward = -screen.y * 4.5 / (4.0 * 0.6 + screen.y * 0.8);
    let right = screen.x * (4.5 + forward * 0.8) / 4.0;
    let local = vec2(
        right * arrow.direction.y - forward * arrow.direction.x,
        right * arrow.direction.x + forward * arrow.direction.y,
    );
    let distance = outline(local);
    let pixel = max(fwidth(distance), 0.00001);
    let coverage = 1.0 - smoothstep(-0.5 * pixel, 0.5 * pixel, distance);
    let fill = 1.0 - smoothstep(-2.0 * pixel, -pixel, distance);
    // Subtle face lighting helps the arrow read as a solid shape without
    // changing the route/opponent color or obscuring its black outline.
    let lighting = 0.88 + 0.12 * clamp(local.y + 0.4, 0.0, 1.0);
    let color = mix(vec3(0.025), arrow.color.rgb * lighting, fill);
    return vec4(color, arrow.color.a * coverage);
}
