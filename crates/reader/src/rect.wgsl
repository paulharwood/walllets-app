struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) rect_size: vec2<f32>,
    @location(4) corner_radius: f32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) rect_size: vec2<f32>,
    @location(3) corner_radius: f32,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.position = vec4<f32>(in.position, 0.0, 1.0);
    out.color = in.color;
    out.uv = in.uv;
    out.rect_size = in.rect_size;
    out.corner_radius = in.corner_radius;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // When corner_radius is 0, skip SDF (sharp rect).
    if in.corner_radius <= 0.0 {
        return in.color;
    }

    // SDF for a rounded rectangle.
    // uv is 0..1 within the rect; convert to pixel coords centred at origin.
    let p = (in.uv - 0.5) * in.rect_size;
    let half = in.rect_size * 0.5;
    let r = in.corner_radius;
    let q = abs(p) - half + r;
    let dist = length(max(q, vec2(0.0))) - r;

    // Smooth antialiased edge (~1px transition).
    let alpha = 1.0 - smoothstep(-0.5, 0.5, dist);
    return vec4<f32>(in.color.rgb, in.color.a * alpha);
}
