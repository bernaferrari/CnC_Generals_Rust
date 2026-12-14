// Particle Additive Blending Fragment Shader
// For bright effects like explosions, muzzle flashes, sparks

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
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
    final_color.a *= input.alpha;

    // For additive blending, we premultiply by alpha
    // The blend state will add this to the framebuffer
    final_color = vec4<f32>(final_color.rgb * final_color.a, final_color.a);

    return final_color;
}

// Two scales of drifting mist inside the original ground quad. A soft
// envelope hides tile edges, and the INI still supplies hue and lifetime.
@fragment
fn fs_field(input: VertexOutput) -> @location(0) vec4<f32> {
    let phase = input.world_position.xy;
    let age = input.world_position.z;
    let p = input.tex_coord - 0.5;
    let drift = (phase - 0.5) * (age - 0.5);
    let broad_uv = p * 0.54 + 0.5 + 0.24 * (phase - 0.5) + drift * 0.36;
    let broad_mask = textureSample(particle_texture, particle_sampler, broad_uv);
    let broad = broad_mask.r * broad_mask.a;
    let curl = vec2<f32>(-p.y, p.x) * (0.36 * broad + 0.25 * age);
    let fine_uv = 0.5 + 0.81 * (p + curl) - drift * 0.27;
    let fine_mask = textureSample(particle_texture, particle_sampler, clamp(fine_uv, vec2<f32>(0.01), vec2<f32>(0.99)));
    let fine = fine_mask.r * fine_mask.a;
    let envelope = 1.0 - smoothstep(0.025, 0.25, dot(p, p));
    let density = envelope * (0.09 * broad_mask.a + 0.5 * broad + 0.45 * fine);
    let opacity = input.color.a * input.alpha;
    return vec4<f32>(input.color.rgb * density * opacity, opacity);
}

// A low, steady afterglow with warmer, slowly shifting seams. Use one mask
// lookup per fragment and vary the phase per particle to avoid pulsing in sync.
@fragment
fn fs_radiance(input: VertexOutput) -> @location(0) vec4<f32> {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position.xy - 0.5;
    let age = input.world_position.z;
    let offset = phase * 0.23 + vec2<f32>(-phase.y, phase.x) * (age - 0.5) * 0.12;
    let mask = textureSample(particle_texture, particle_sampler, 0.5 + p * 0.66 + offset);
    let heat = mask.r;
    let radius2 = dot(p, p);
    let falloff = 1.0 - smoothstep(0.012, 0.25, radius2);
    let seam = 1.0 - smoothstep(0.0, 0.16, abs(heat - 0.45 - 0.13 * phase.x));
    let glow = (0.11 + 0.55 * heat + 0.19 * seam) * falloff * mask.a;
    let tint = input.color.rgb + vec3<f32>(0.0, 0.06, 0.04) * input.color.r * seam;
    let opacity = input.color.a * input.alpha;
    return vec4<f32>(tint * glow * opacity, opacity);
}
