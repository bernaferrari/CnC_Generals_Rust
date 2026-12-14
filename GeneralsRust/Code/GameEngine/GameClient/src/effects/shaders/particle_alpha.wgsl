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
    let alpha = clamp(coverage * input.color.a * input.alpha * fade * smoothstep(0.0, 1.0, input.clearance), 0.0, 1.0);
    return vec4f(input.color.rgb * puff.rgb, alpha);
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
    let alpha = dirt.a * input.color.a * input.alpha * falloff * smoothstep(0.0, 1.0, input.clearance);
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
    let spray = mix(foam.rgb, vec3f(1.0), 0.32 * crest);
    return vec4f(input.color.rgb * spray, clamp(coverage, 0.0, 1.0));
}
