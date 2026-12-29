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
    var clip = view_proj * vec4f(point, 1.0);
    if dashed < 0.0 {
        // Keep the target tied to the ground but legible at every zoom.
        let rows = transpose(view_proj);
        let inv_aspect = length(rows[0].xyz) / max(length(rows[1].xyz), 0.00001);
        clip += vec4f(uv * vec2f(inv_aspect, 1.0) * (clip.w * 0.064), 0., 0.);
    }
    return RibbonOutput(clip, uv, color, dashed);
}

@fragment
fn fragment_main(input: RibbonOutput) -> @location(0) vec4<f32> {
    if input.dashed < 0.0 {
        let t = -input.dashed - 1.0;
        let travel = 1.0 - smoothstep(0.0, 0.82, t);
        let fade = 1.0 - smoothstep(0.56, 1.0, t);
        let q = abs(input.uv);
        let along = q.x + q.y - (0.18 + travel * 0.88);
        let across = abs(q.x - q.y);
        let edge = max(across - along * 0.78, along + across * 0.28 - 0.46);
        let aa = max(fwidth(edge) * 0.55, 0.008);
        let arrow = 1.0 - smoothstep(-aa, aa, edge);
        let halo = 1.0 - smoothstep(0.0, 0.12, edge);
        let pin = 1.0 - smoothstep(0.025, 0.085, length(q));
        let glint = vec3f(0.64, 0.47, 0.25) * (1.0 - smoothstep(0.0, 0.36, along));
        let light = (input.color + glint) * arrow + input.color * (0.15 * halo + pin);
        return vec4f(light * fade, fade * max(halo * 0.80, arrow));
    }
    if input.dashed > 1.5 {
        let wash = 0.26 * input.uv.y;
        return vec4f(input.color * wash, wash);
    }
    if input.dashed > 0.5 {
        // Rounded ends, one 6-unit stroke per 10 world units.
        let along = abs(fract(input.uv.y / 10.0 + 0.5) - 0.5) * 10.0;
        let across = abs(input.uv.x - 0.5) * 2.;
        let d = length(vec2f(max(along - 2.30, 0.) * 1.30, across));
        let aa = clamp(fwidth(d) * 0.5, 0.035, 0.38);
        let outer = 1.0 - smoothstep(0.89 - aa, 0.89 + aa, d);
        let core = 1.0 - smoothstep(0.48 - aa, 0.48 + aa, d);
        // The pale end of each stroke faces the destination.
        let phase = fract(input.uv.y / 10.0 + 0.5);
        let tip = 1.0 - smoothstep(0.30, 0.43, phase);
        let fill = input.color + vec3f(0.38, 0.22, 0.10) * tip;
        let rim = vec3f(0.010, 0.046, 0.035);
        let opacity = outer * mix(0.86, 1.0, core);
        return vec4f(mix(rim, fill, core) * opacity, opacity);
    }
    let source = textureSample(ribbon_texture, ribbon_sampler, input.uv);
    return vec4<f32>(input.color * source.rgb, 0.0);
}
