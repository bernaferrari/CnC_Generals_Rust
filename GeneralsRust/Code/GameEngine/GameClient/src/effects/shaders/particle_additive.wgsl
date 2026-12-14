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

// Lift tongues of flame independently while keeping the base anchored.
@fragment
fn fs_flame(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.tex_coord;
    let phase = input.world_position;
    let right = phase.xy;
    let down = vec2f(-right.y, right.x);
    let p = uv - 0.5;
    let x = dot(p, right);
    let y = dot(p, down);
    let lift = 1.0 - smoothstep(-0.42, 0.25, y);
    let sway = sin(y * 8.0 + phase.z);
    let tongue = sin(x * 32.0 + sway * 1.7 + phase.z);
    let eddy = sin(43.0 * y + phase.z * 2.4 + tongue) * sin(x * 25.0 + sway);
    let warped = uv + right * (lift * (0.047 * sway + 0.33 * x + 0.024 * eddy))
                    + down * (lift * (0.053 * tongue + 0.07));
    let fire = textureSample(particle_texture, particle_sampler, clamp(warped, vec2f(0.005), vec2f(0.995)));
    let edge = 1.0 - smoothstep(0.37, 0.5, length(p));
    let opacity = input.color.a * input.alpha * fire.a;
    let root = 1.0 - smoothstep(0.01, 0.105, x*x + (y - 0.12)*(y - 0.12));
    let hot = fire.rgb * (1.0 + root * vec3f(0.12, 0.32, 0.48));
    // One rising cinder per sprite, fading on either side of the phase wrap.
    let flight = fract(phase.z * 0.24);
    let delta = vec2f(x - 0.17 * sin(phase.z * 1.8), y + 0.42 * flight);
    let aa = max(0.004, length(fwidth(delta)) * 0.5);
    let ember = (1.0 - smoothstep(0.0, 0.011 + aa, length(delta))) *
        (0.011 / (0.011 + aa)) * flight * (1.0 - flight) * 4.0;
    let spark = vec3f(1.0, 0.57, 0.18) * ember * input.color.a * input.alpha;
    return vec4f(input.color.rgb * edge * (hot * opacity + spark), opacity);
}

// Let the authored ring expand with its emitter. Give the crest an uneven
// outline and a faint trailing wave without spawning another particle.
@fragment
fn fs_ripple(input: VertexOutput) -> @location(0) vec4<f32> {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let wave = sin(dot(p, vec2f(21.0, 13.0)) + 6.28 * phase.x + phase.z * 4.0);
    let crest = p * (1.047 + 0.023 * wave) + (phase.xy - 0.5) * 0.022;
    let outer = textureSample(particle_texture, particle_sampler, clamp(crest + 0.5, vec2f(0.005), vec2f(0.995)));
    let inner = textureSample(particle_texture, particle_sampler, clamp(crest * 1.16 + 0.5, vec2f(0.005), vec2f(0.995)));
    let flash = smoothstep(0.89, 1.0, wave) * (1.0 - smoothstep(0.25, 1.0, fwidth(wave)));
    let light = outer.rgb * outer.a * (0.92 + 0.14 * wave + 0.25 * flash) + inner.rgb * inner.a * 0.25;
    let opacity = input.alpha * input.color.a;
    let edge = 1.0 - smoothstep(0.205, 0.25, dot(p, p));
    return vec4f(light * input.color.rgb * (opacity * edge), opacity);
}

// W3DParticleSys keeps the authored additive sprite. Its hot center cools
// first, leaving the original rolling texture and a wider, tinted fringe.
@fragment
fn fs_burst(input: VertexOutput) -> @location(0) vec4<f32> {
    let p = input.tex_coord - 0.5;
    let r2 = dot(p, p);
    let age = saturate(input.world_position.z);
    let seed = input.world_position.xy - 0.5;
    let curl = vec2f(-p.y, p.x) * (0.26 * age * (seed.x + seed.y));
    let uv = clamp(0.5 + p + curl, vec2f(0.003), vec2f(0.997));
    let fire = textureSample(particle_texture, particle_sampler, uv);
    let haze = textureSample(particle_texture, particle_sampler, 0.5 + p * 0.62 + seed * 0.05);
    let edge = 1.0 - smoothstep(0.135, 0.25, r2);
    let flash = (1.0 - smoothstep(0.0, 0.44, age)) * exp2(-58.0 * r2);
    let light = fire.rgb * fire.a;
    let peak = max(light.r, max(light.g, light.b));
    let tint = input.color.rgb;
    let hot = mix(tint, vec3f(max(tint.r, max(tint.g, tint.b))), 0.58);
    let halo = haze.rgb * haze.a * (0.29 - 0.17 * age);
    let emission = tint * (light + halo) + hot * (flash * peak * 0.86);
    let opacity = input.color.a * input.alpha;
    return vec4f(emission * (opacity * edge), opacity);
}
