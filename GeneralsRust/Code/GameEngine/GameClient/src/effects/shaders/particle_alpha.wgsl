// Particle Alpha Blending Fragment Shader
// For smoke, dust, and transparent effects

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
    @location(4) clearance: f32,
};

@group(1) @binding(0)
var particle_texture: texture_2d<f32>;

@group(1) @binding(1)
var particle_sampler: sampler;

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // Sample texture
    let tex_color = textureSample(particle_texture, particle_sampler, input.tex_coord);

    // Combine with particle color
    var final_color = tex_color * input.color;

    // Apply alpha
    final_color.a *= input.alpha * smoothstep(0.0, 1.0, input.clearance);

    // Early discard for fully transparent pixels
    if (final_color.a < 0.01) {
        discard;
    }

    return final_color;
}

// Smooth value noise in moving sprite coordinates. A cell smaller than
// two screen pixels fades to its mean, including in oblique views.
fn wisp_noise(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let t = f * f * (3.0 - 2.0 * f);
    let corners = dot(cell, vec2f(1.0, 113.0)) + vec4f(0.0, 1.0, 113.0, 114.0);
    var h = fract(corners * 0.1031);
    h = h * (h + 33.33);
    h = fract(h * (h + h));
    let rows = mix(h.xz, h.yw, t.x);
    let footprint = fwidth(p);
    let visible = 1.0 - smoothstep(0.22, 0.5, max(footprint.x, footprint.y));
    return (mix(rows.x, rows.y, t.y) - 0.5) * visible;
}

// Roll the interior of a smoke or dust puff, keeping the outside stationary.
@fragment
fn fs_plume(input: VertexOutput) -> @location(0) vec4<f32> {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let weight = 1.0 - smoothstep(0.0, 0.25, dot(p, p));
    let turn = (phase.x - 0.5) * (phase.z * 1.6 - 0.6);
    let curl = vec2f(-p.y, p.x) * turn + (phase.xy - 0.5) * 0.12;
    let uv = input.tex_coord + curl * weight;
    let puff = textureSample(particle_texture, particle_sampler, uv);
    // A second, slower eddy lifts detail out of flat cloud masks.
    let detail_uv = 0.5 + vec2f(p.y, -p.x) * 0.84 - curl * (0.5 * weight);
    let detail = textureSample(particle_texture, particle_sampler, clamp(detail_uv, vec2f(0.01), vec2f(0.99)));
    let fade = 1.0 - smoothstep(0.15, 0.25, dot(p, p));
    let coverage = puff.a * (0.73 + 0.33 * detail.a) + 0.11 * detail.a * (1.0 - puff.a);
    // Keep the stock silhouette. Increase contrast in thin filaments,
    // with less modulation where dense smoke already blocks the background.
    let flow = uv + phase.xy + vec2f(0.04, -0.12) * phase.z;
    let billow = wisp_noise(flow * 15.0);
    let fine = wisp_noise(vec2f(flow.x + flow.y, flow.y - flow.x) * 36.0 - phase.xy);
    let density = coverage * (1.0 + (0.52 * billow + 0.32 * fine) * (1.0 - saturate(coverage)));
    let alpha = clamp(density * input.color.a * input.alpha * fade * smoothstep(0.0, 1.0, input.clearance), 0.0, 1.0);
    return vec4f(input.color.rgb * puff.rgb * (1.0 + 0.10 * fine), alpha);
}

// A sparse mask of individual grains. Warp its spacing in sprite space,
// never in screen space, so the grains remain attached while the camera moves.
@fragment
fn fs_grit(input: VertexOutput) -> @location(0) vec4<f32> {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let drift = phase.xy * 6.283185 + phase.z * vec2f(1.8, -1.3);
    let lobes = sin(p.xy * 12.0 + p.yx * vec2f(7.0, -8.0) + drift);
    let radius2 = dot(p, p);
    let edge = min(0.5 - abs(p.x), 0.5 - abs(p.y));
    let interior = smoothstep(0.0, 0.09, edge);
    let uv = input.tex_coord + lobes * (0.013 * interior);
    let dirt = textureSample(particle_texture, particle_sampler, uv);
    // Break up the outline without adding light or filling gaps in the mask.
    let contour = radius2 + 0.044 * dot(lobes, vec2f(0.6, 0.4));
    let falloff = (1.0 - smoothstep(0.115, 0.255, contour)) * interior;
    let grains = wisp_noise(uv * 71.0 + phase.xy);
    let alpha = dirt.a * (1.0 + 0.66 * grains) * input.color.a * input.alpha * falloff * smoothstep(0.0, 1.0, input.clearance);
    return vec4f(input.color.rgb * dirt.rgb, clamp(alpha, 0.0, 1.0));
}

// Ripples shear only the interior, preserving the wake's orientation and ends.
@fragment
fn fs_foam(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.tex_coord;
    let phase = input.world_position;
    let edge = smoothstep(0.0, 0.08, min(0.5 - abs(uv.x - 0.5), 0.5 - abs(uv.y - 0.5)));
    let surge = sin(uv.x * 18.0 + phase.x * 6.28 + phase.z * 5.0);
    let flow = vec2f((phase.y - 0.5) * 0.05, 0.027 * surge);
    let foam = textureSample(particle_texture, particle_sampler, uv + flow * edge);
    let trail_uv = uv - 0.62 * flow * edge + vec2f(0.0, 0.045 * edge);
    let trail = textureSample(particle_texture, particle_sampler, trail_uv);
    // Resolve the leading whitecap from the two existing samples. Widen
    // the transition at distance so thin foam breaks up without shimmering.
    let slope = foam.a - trail.a;
    let width = max(0.045, fwidth(slope));
    let crest = smoothstep(0.12 - width, 0.12 + width, slope);
    let froth = foam.a * (0.86 + 0.13 * surge + 0.12 * crest) + 0.21 * trail.a * (1.0 - foam.a);
    let coverage = froth * input.color.a * input.alpha * edge * smoothstep(0.0, 1.0, input.clearance);
    let beads = wisp_noise(uv * 47.0 + phase.xy * 9.0 + flow * 12.0);
    let specks = smoothstep(0.18, 0.39, beads);
    let spray = mix(foam.rgb, vec3f(1.0), 0.32 * crest + 0.43 * specks);
    return vec4f(input.color.rgb * spray, clamp(coverage * (1.0 + 0.42 * specks), 0.0, 1.0));
}
