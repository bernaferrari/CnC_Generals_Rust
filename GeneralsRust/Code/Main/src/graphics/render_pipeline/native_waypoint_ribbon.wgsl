@group(0) @binding(0) var<uniform> view_proj: mat4x4<f32>;
@group(0) @binding(1) var ribbon_texture: texture_2d<f32>;
@group(0) @binding(2) var ribbon_sampler: sampler;

struct RibbonOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) @interpolate(flat) dashed: f32,
};

@vertex
fn vertex_main(
    @location(0) point: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec3<f32>,
    @location(3) dashed: f32,
) -> RibbonOutput {
    return RibbonOutput(view_proj * vec4<f32>(point, 1.0), uv, color, dashed);
}

@fragment
fn fragment_main(input: RibbonOutput) -> @location(0) vec4<f32> {
    if input.dashed > 0.5 {
        // Rounded ends, one 6-unit stroke per 10 world units.
        let along = abs(fract(input.uv.y / 10.0 + 0.5) - 0.5) * 10.0;
        let across = abs(input.uv.x - 0.5) * 1.1;
        let d = length(vec2f(max(along - 2.5, 0.), across));
        let aa = clamp(fwidth(d) * 0.5, 0.05, 0.55);
        let alpha = 1.0 - smoothstep(0.55 - aa, 0.55 + aa, d);
        return vec4f(input.color * alpha, alpha);
    }
    let source = textureSample(ribbon_texture, ribbon_sampler, input.uv);
    return vec4<f32>(input.color * source.rgb, source.a);
}
