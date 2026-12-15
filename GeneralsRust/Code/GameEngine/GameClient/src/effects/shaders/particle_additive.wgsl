// Particle Additive Blending Fragment Shader
// For bright effects like explosions, muzzle flashes, sparks

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
    @location(4) clearance: f32,
    @location(6) soft_depth: vec3f,
    @location(5) cap_zw: vec2f,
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
    final_color.a *= input.alpha * contact(input, input.position.z);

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
    let opacity = input.color.a * input.alpha * contact(input, input.position.z);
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
    let opacity = input.color.a * input.alpha * contact(input, input.position.z);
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
    let opacity = input.color.a * input.alpha * fire.a * contact(input, input.position.z);
    let root = 1.0 - smoothstep(0.01, 0.105, x*x + (y - 0.12)*(y - 0.12));
    let hot = fire.rgb * (1.0 + root * vec3f(0.12, 0.32, 0.48));
    // One rising cinder per sprite, fading on either side of the phase wrap.
    let flight = fract(phase.z * 0.24);
    let delta = vec2f(x - 0.17 * sin(phase.z * 1.8), y + 0.42 * flight);
    let aa = max(0.004, length(fwidth(delta)) * 0.5);
    let ember = (1.0 - smoothstep(0.0, 0.011 + aa, length(delta))) *
        (0.011 / (0.011 + aa)) * flight * (1.0 - flight) * 4.0;
    let spark = vec3f(1.0, 0.57, 0.18) * ember * input.color.a * input.alpha;
    return vec4f(input.color.rgb * edge * (hot * opacity + spark) * opacity, opacity);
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
    let opacity = input.alpha * input.color.a * contact(input, input.position.z);
    let edge = 1.0 - smoothstep(0.205, 0.25, dot(p, p));
    return vec4f(light * input.color.rgb * (opacity * edge), opacity);
}

struct BurstOutput {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

// The old additive pipeline multiplied coverage twice. Retain that feather
// while rolling off peak intensity before screen blending overlapping lobes.
fn blast_light(rgb: vec3f, coverage: f32) -> vec4f {
    let energy = max(rgb, vec3f(0.0)) * (coverage * coverage);
    let peak = max(energy.r, max(energy.g, energy.b));
    return vec4f(energy / (1.0 + 0.86 * peak), coverage);
}

// W3DParticleSys keeps the authored additive sprite. Its hot center cools
// first, leaving the original rolling texture and a wider, tinted fringe.
@fragment
fn fs_burst(input: VertexOutput) -> BurstOutput {
    let p = input.tex_coord - 0.5;
    let r2 = dot(p, p);
    let age = saturate(input.world_position.z);
    let seed = input.world_position.xy - 0.5;
    // Expanding pockets shear away from the hotter interior. Anchor
    // turbulence to particle age so paused frames never crawl.
    let flow = p * (12.0 - 5.0 * age) + 6.28 * seed;
    let rolls = sin(flow + 1.35 * sin(flow.yx + vec2f(4.1, -3.8) * age));
    let swirl = dot(rolls, vec2f(0.58, 0.42));
    let curl = vec2f(-p.y, p.x) * (0.26 * age * (seed.x + seed.y))
             + rolls * (0.013 + 0.039 * age);
    let uv = clamp(0.5 + p + curl, vec2f(0.003), vec2f(0.997));
    let fire = textureSample(particle_texture, particle_sampler, uv);
    let haze = textureSample(particle_texture, particle_sampler, 0.5 + p * 0.62 + seed * 0.05);
    let edge = (1.0 - smoothstep(0.135, 0.25, r2))
             * (1.0 - smoothstep(0.10, 0.245, r2 + 0.054 * swirl));
    let thickness = sqrt(saturate(1.0 - r2 * 4.0)) * (0.84 + 0.16 * swirl);
    // Fragment position.w is reciprocal clip W. Apply the displacement
    // before division, including for a perspective projection.
    let dz = input.cap_zw * (thickness * input.position.w);
    let depth = saturate((input.position.z + dz.x) / max(0.0001, 1.0 + dz.y));
    let flash = (1.0 - smoothstep(0.0, 0.44, age)) * exp2(-58.0 * r2);
    let light = fire.rgb * fire.a;
    let peak = max(light.r, max(light.g, light.b));
    let tint = input.color.rgb;
    let hot = mix(tint, vec3f(max(tint.r, max(tint.g, tint.b))), 0.58);
    let halo = haze.rgb * haze.a * (0.29 - 0.17 * age);
    // The flash outruns the cooling core. Break the front into lobes
    // locked to this particle and widen subpixel rims at tactical zoom.
    let fold = sin(dot(p, vec2f(21.0, 13.0)) + seed.x*6.28 + age*4.0)
             * sin(dot(p, vec2f(-9.0, 17.0)) + seed.y*6.28 - age*5.0);
    let fissure = dot(sin(2.4 * flow.yx + rolls * 3.1), vec2f(0.52, 0.48));
    let radius = length(p) + fold * 0.055 + fissure * 0.027;
    let front = 0.08 + 0.35 * (1.0 - (1.0-age)*(1.0-age));
    let width = max(0.075, fwidth(radius));
    let shell = (1.0 - smoothstep(0.0, width, abs(radius-front))) * (1.0-age);
    let embers = light * (1.0 + fold * 0.18) * mix(vec3f(1.0), vec3f(1.0,0.72,0.52), age);
    let emission = tint * (embers + halo) + hot * peak * (flash * 0.86 + shell * 0.45);
    let opacity = input.color.a * input.alpha * contact(input, depth);
    let incandescent = mix(vec3f(1.0, 0.48, 0.20), vec3f(1.0),
        smoothstep(0.05, 0.82, thickness + 0.14 * fold - 0.38 * age));
    let pockets = smoothstep(-0.46, 0.54, fissure + 0.74 * fold);
    let ignition = flash * (0.6 + pockets) * vec3f(1.0, 0.88, 0.51);
    let radiance = emission * incandescent * (0.39 + 0.59 * thickness + 0.36 * pockets)
        + hot * ignition * peak;
    // One short-lived streak per lobe. The head pulls ahead of the flash
    // and the tail shrinks as it cools. Keep it inside the sprite and
    // filter across a pixel so the thin tip survives zooming out.
    let axis = seed * inverseSqrt(max(dot(seed, seed), 0.0001));
    let along = dot(p, axis);
    let across = abs(dot(p, vec2f(-axis.y, axis.x)));
    let travel = saturate(age * (3.5 + seed.y));
    let head = 0.09 + 0.36 * travel * (2.0 - travel);
    let tail = head * (0.18 + 0.72 * travel);
    let aa = max(fwidth(across), 0.002);
    let thread = (1.0 - smoothstep(0.002, 0.009 + aa, across)) * (0.011 / (0.011 + aa));
    let spark = thread * smoothstep(tail, head, along)
        * (1.0 - smoothstep(head, head + 0.018, along)) * (1.0 - travel);
    let energy = radiance * edge * edge + hot * vec3f(5.2, 3.8, 1.7) * spark;
    return BurstOutput(blast_light(energy, opacity), depth);
}

// Keep all new emission inside the authored mask. Phase is emitter age and
// a stable seed, so replay pauses and additional presents cannot advance it.
fn luminous(input: VertexOutput, tex: vec4f, gain: vec3f) -> vec4f {
    let a = tex.a * input.color.a * input.alpha * contact(input, input.position.z);
    return vec4f(tex.rgb * input.color.rgb * gain * a, a);
}

@fragment
fn fs_glow(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let tex = textureSample(particle_texture, particle_sampler, input.tex_coord);
    let r2 = dot(p,p);
    let width = max(0.009, fwidth(p.y));
    let streak = exp2(-34.0*p.x*p.x - abs(p.y)/width) * (0.009/width);
    let pulse = 0.94 + 0.06*cos(phase.x*6.28 + phase.z*8.0);
    let core = exp2(-95.0*r2);
    return luminous(input, tex, vec3f(0.98 + pulse*(0.34*core + 0.26*streak)));
}

@fragment
fn fs_spark(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let tex = textureSample(particle_texture, particle_sampler, input.tex_coord);
    // Short fading tail opposite projected motion, inside the source quad.
    let trail = phase.xy;
    let along = saturate(-dot(p, trail) / max(0.001, dot(trail, trail)) * 2.5);
    let offset = p + 0.4 * along * trail;
    let tail = exp2(-210.0 * dot(offset, offset)) * (1.0 - along) * length(trail);
    let flash = 0.5 + 0.5*sin(phase.z*13.0);
    let core = exp2(-dot(p,p)*62.0);
    let hot = (0.3 + 0.42*flash) * core;
    return luminous(input, tex, vec3f(0.93 + 0.11*flash) + vec3f(0.9,1.0,1.12)*hot + vec3f(1.0,0.74,0.46)*tail);
}

@fragment
fn fs_wave(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let r = length(p);
    let crest = r*58.0 - phase.z*11.0 + phase.x*6.28;
    let resolve = 1.0 - smoothstep(0.75, 3.0, fwidth(crest));
    let wave = sin(crest)*resolve;
    // Leave the actual radius intact. Compress only the trailing band.
    let edge = 1.0 - smoothstep(0.37,0.5,r);
    let tex = textureSample(particle_texture, particle_sampler, input.tex_coord + p*(0.022*edge*wave));
    let highlight = smoothstep(0.55,1.0,wave);
    return luminous(input, tex, vec3f(1.0 + 0.12*wave + 0.26*highlight));
}

@fragment
fn fs_combustion(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let r2 = dot(p,p);
    let falloff = 1.0 - smoothstep(0.0,0.22,r2);
    let fold = sin(p.x*17.0 + phase.x*6.28 + phase.z*5.0)
             * cos(p.y*13.0 + phase.y*6.28 - phase.z*3.0);
    let uv = input.tex_coord + vec2f(-p.y,p.x)*(0.24*fold*falloff);
    let tex = textureSample(particle_texture, particle_sampler, uv);
    let heat = falloff*(0.18 + 0.24*fold)*(1.0 - 0.7*saturate(phase.z));
    let glow = luminous(input, tex, vec3f(1.0) + heat*vec3f(0.85,1.05,1.23));
    return vec4f(glow.rgb * glow.a, glow.a);
}

// Thin glyphs, shells and confetti keep their silhouettes and UVs.
@fragment
fn fs_signal(input: VertexOutput) -> @location(0) vec4f {
    let tex = textureSample(particle_texture, particle_sampler, input.tex_coord);
    let phase = input.world_position;
    let line = input.tex_coord.y*7.0 - phase.z*6.0 + phase.y*6.28;
    let glint = smoothstep(0.34,0.98,cos(line))*(1.0-smoothstep(0.6,2.0,fwidth(line)));
    return luminous(input, tex, vec3f(0.98 + 0.22*glint));
}

@fragment
fn fs_point(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let r2 = dot(p,p);
    let intensity = exp2(-86.0*r2) + 0.23*exp2(-24.0*r2);
    let flicker = 0.85 + 0.15*cos(input.world_position.z*12.0 + input.world_position.y*6.28);
    return luminous(input,vec4f(1.0),vec3f(intensity*flicker*(1.0-smoothstep(0.16,0.25,r2))));
}

@fragment
fn fs_beacon(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let radius = length(p);
    let width = max(0.003, fwidth(radius));
    let phase = input.world_position.z*6.28 + input.world_position.x*6.28;
    let sweep = dot(p,vec2f(cos(phase),sin(phase)));
    let ring = 1.0 - smoothstep(0.008,0.013+width,abs(radius-0.44));
    let trailing = exp2(-max(0.0,0.44-radius)*21.0)*(1.0-smoothstep(0.43,0.45,radius));
    let glow = (0.84*ring+0.33*trailing)*(0.66+0.34*smoothstep(-0.1,0.42,sweep));
    return luminous(input,vec4f(1.0),vec3f(glow*(1.0-smoothstep(0.46,0.50,radius))));
}

// Segment X is its length. Keep the ends open to meet adjacent segments.
@fragment
fn fs_trail(input: VertexOutput) -> @location(0) vec4f {
    let size = textureDimensions(particle_texture);
    let uv = select(input.tex_coord, input.tex_coord.yx, size.y > size.x);
    let tex = textureSample(particle_texture, particle_sampler, uv);
    let cross_section = abs(input.tex_coord.y - 0.5);
    let width = max(fwidth(cross_section),0.025);
    let core = exp2(-44.0*cross_section*cross_section);
    let taper = 1.0 - smoothstep(max(0.18,0.49-width),0.5,cross_section);
    return luminous(input,tex,vec3f(taper*(0.89+0.37*core)));
}

@fragment
fn fs_volume_glow(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord-0.5;
    let tex = textureSample(particle_texture,particle_sampler,input.tex_coord);
    let radius = dot(p,p);
    let core = exp2(-65.0*radius);
    let rolloff = 1.0 - smoothstep(0.12,0.25,radius);
    return luminous(input,tex,vec3f((0.90+0.24*core)*rolloff));
}

// Large bursts have a briefly incandescent center. As it cools, a moving
// mantle of darker overlapping folds remains visible around the perimeter.
@fragment
fn fs_fireball(input: VertexOutput) -> BurstOutput {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let age = saturate(phase.z);
    let r = length(p);
    let q = p * (14.0 - 4.0 * age) + phase.xy * 6.28;
    let rot = vec2f(-p.y, p.x);
    let flow = q + 1.7 * sin(q.yx + rot * (age * 6.0) + vec2f(3.7, -4.9) * age);
    let roll = sin(flow) + 0.41 * sin(2.7 * flow.yx - age * 5.0);
    let fold = dot(roll, vec2f(0.41, 0.29));
    let edge = (1.0 - smoothstep(0.32, 0.48, r + 0.06 * fold))
             * (1.0 - smoothstep(0.43, 0.5, r));
    let uv = clamp(input.tex_coord + 0.042 * roll, vec2f(0.005), vec2f(0.995));
    let fire = textureSample(particle_texture, particle_sampler, uv);
    // Hot filaments roll through denser, cooler folds. Advect the fine
    // structure with the lobe so motion is stable across camera changes.
    let fine = dot(sin(flow.yx * 3.8 + roll * 2.2 + age * 4.0), vec2f(0.29, 0.23));
    let ridges = 0.74 * fold + 0.79 * fine + 0.51 * (fire.r - fire.b);
    let heat = saturate(1.22 - 1.52 * age - 1.19 * r + 0.54 * ridges);
    let incandescent = smoothstep(0.48, 0.98, heat);
    let hot = mix(vec3f(0.96, 0.31, 0.055), vec3f(1.0, 0.96, 0.76), incandescent);
    let core = exp2(-23.0 * dot(p,p)) * (1.0 - smoothstep(0.0, 0.32, age));
    let thickness = sqrt(saturate(1.0 - 4.0 * r * r)) * (0.86 + 0.14 * fold);
    let dz = input.cap_zw * (thickness * input.position.w);
    let depth = saturate((input.position.z + dz.x) / max(0.0001, 1.0 + dz.y));
    let alpha = input.color.a * input.alpha * edge * contact(input, depth);
    // Weight soot and emission separately. Normalizing every lobe by its
    // brightest channel keeps even dying embers fully saturated.
    let ember = smoothstep(0.05, 0.49, heat);
    let fuel = fire.a * max(fire.r, max(fire.g, fire.b));
    let power = max(input.color.r, max(input.color.g, input.color.b));
    let density = (fuel * (0.75 + 0.29 * ridges) + core * 0.47) * power;
    let absorption = (1.0 - exp2(-1.75 * density * alpha * alpha))
        * (1.0 - smoothstep(0.65, 1.0, age));
    let soot = vec3f(0.17, 0.145, 0.13) * (0.95 + 0.35 * ridges);
    let tint = input.color.rgb / max(0.001, power);
    let flame = hot * mix(tint, vec3f(1.0), 0.67) + core * vec3f(0.14, 0.13, 0.09);
    let color = mix(soot, flame, ember);
    return BurstOutput(vec4f(color * absorption, absorption), depth);
}
