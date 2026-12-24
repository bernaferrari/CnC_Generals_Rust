// Particle Additive Blending Fragment Shader
// For bright effects like explosions, muzzle flashes, sparks

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
    @location(8) overhead: f32,
    @location(9) local_radius: vec4f,
    @location(10) eye_center: vec4f,
    @location(11) planes_axes: vec4f,
    @location(4) clearance: f32,
    @location(6) soft_depth: vec3f,
    @location(5) cap_zw: vec2f,
    @location(7) scatter_pos: vec3f,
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
    let uv_dx = dpdx(input.tex_coord);
    let uv_dy = dpdy(input.tex_coord);
    if dot(p, p) >= 0.25 || input.color.a * input.alpha <= 0.0 { discard; }
    let drift = (phase - 0.5) * (age - 0.5);
    let broad_uv = p * 0.54 + 0.5 + 0.24 * (phase - 0.5) + drift * 0.36;
    let broad_mask = textureSampleGrad(particle_texture, particle_sampler, broad_uv, uv_dx * 0.54, uv_dy * 0.54);
    let broad = broad_mask.r * broad_mask.a;
    let curl = vec2<f32>(-p.y, p.x) * (0.36 * broad + 0.25 * age);
    let fine_uv = 0.5 + 0.81 * (p + curl) - drift * 0.27;
    let fine_mask = textureSampleGrad(particle_texture, particle_sampler, clamp(fine_uv, vec2<f32>(0.01), vec2<f32>(0.99)), uv_dx * 0.81, uv_dy * 0.81);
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
    let uv_dx = dpdx(input.tex_coord);
    let uv_dy = dpdy(input.tex_coord);
    let radius2 = dot(p, p);
    if radius2 >= 0.25 || input.color.a * input.alpha <= 0.0 { discard; }
    let phase = input.world_position.xy - 0.5;
    let age = input.world_position.z;
    let offset = phase * 0.23 + vec2<f32>(-phase.y, phase.x) * (age - 0.5) * 0.12;
    let mask = textureSampleGrad(particle_texture, particle_sampler, 0.5 + p * 0.66 + offset, uv_dx * 0.66, uv_dy * 0.66);
    // One continuous deposit across overlapping emitters. The coarse
    // mineral pattern stays attached to the ground as the haze blows off.
    let world = input.scatter_pos;
    let grain = eddy(world * 0.105);
    let dust = eddy(world * 0.41 + grain.xyz * 1.36 + vec3f(0., 0., age * 0.35));
    let concentration = saturate(0.26 + 0.59 * mask.r + 0.43 * grain.w + 0.34 * dust.y);
    let edge = 1. - smoothstep(0.015, 0.25, radius2);
    let flecks = smoothstep(0.48, 0.84, dust.z + 0.24 * grain.x);
    let glow = (0.14 + 0.16 * mask.r + 0.26 * concentration * concentration + 0.19 * flecks) * edge * mask.a;
    let sulfur = vec3f(0.77, 0.85, 0.24) * input.color.r;
    let tint = mix(input.color.rgb, sulfur, saturate(input.color.r - input.color.b) * (0.47 + 0.46 * concentration));
    let opacity = input.color.a * input.alpha * contact(input, input.position.z);
    return vec4f(tint * glow * opacity, opacity * glow);
}

// A hot foot feeds a narrowing column. Sample two depths along the
// visible ray. Eddies rise in source space, even through a camera orbit.
@fragment
fn fs_flame(input: VertexOutput) -> @location(0) vec4f {
    let ray = air_ray(input);
    let opacity = input.color.a * input.alpha * ray.coverage * 0.5 * ray.length;
    if opacity <= 0. { discard; }
    let phase = input.world_position;
    let seed = vec3f(phase.xy * 9., -phase.z * 1.24);
    var light = vec3f(0.);
    var clear = 1.;
    for (var i = 0; i < 2; i++) {
        let point = ray_sample(ray, ray.entry - (0.25 + 0.5 * f32(i)) * ray.length);
        let curl = eddy(point * vec3f(2.6, 2.6, 1.65) + seed);
        let lift = saturate(0.5 + 0.5 * point.z);
        let tip = point.xy + curl.xy * (0.12 + 0.55 * lift);
        let fuel = 0.83 - 0.7 * lift - length(tip) + 0.38 * curl.z;
        let density = smoothstep(-0.31, 0.24, fuel) * (1. - smoothstep(0.68, 1., point.z));
        let heat = saturate(0.9 + 0.53 * fuel - lift + 0.34 * curl.w);
        let tint = mix(vec3f(0.92, 0.24, 0.055), vec3f(1.08, 1.18, 1.35), heat * heat);
        let absorb = 1. - exp2(-2.1 * density * opacity);
        light += clear * absorb * tint;
        clear *= 1. - absorb;
    }
    return vec4f(input.color.rgb * light, 1. - clear);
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

// Expand a ragged flame front, then let dark material overtake the
// cooler folds. Premultiplied coverage gives it a silhouette even on snow.
@fragment
fn fs_burst(input: VertexOutput) -> BurstOutput {
    let p = input.tex_coord - 0.5;
    let seed = input.world_position.xy;
    let age = saturate(input.world_position.z);
    let ray = air_ray(input);
    let r = 0.5 * length(ray.closest);
    let t = 1.0 - exp2(-16.0 * age);
    // Sample the same moving medium as the large fireball. The small
    // footprint needs only the near face and one octave of finer fuel.
    // Cover removes light without moving the ignition pattern along
    // the ray. Seed from the uncut front, then attenuate the exposed gas.
    let face = ray_sample(ray, sqrt(saturate(1. - 4. * r * r)));
    let q = face * (6.1 - 1.35 * t) + material_seed(input.world_position);
    let curl = eddy(q);
    let rolls = curl.xy * 1.32;
    let fine = eddy(q * 3.15 + curl.yzw * 1.8);
    let detail = fine.xy;
    let fold = dot(rolls, vec2f(0.52, 0.4)) + dot(detail, vec2f(0.32, 0.2));
    let uv = clamp(0.5 + p * 1.24 + rolls * 0.045, vec2f(0.003), vec2f(0.997));
    let fire = textureSample(particle_texture, particle_sampler, uv);
    let fuel = max(fire.r, max(fire.g, fire.b)) * fire.a;
    let front = r * (1.0 + 0.27 * fold) / (0.15 + 0.19 * t);
    let body = 1.0 - smoothstep(0.42, 1.12, front);
    // Leave room for ejecta outside the incandescent body. The core
    // reaches 31% of the authored diameter, regardless of trail length.
    let thickness = input.cap_zw.x * (0.84 + 0.16 * fold);
    let depth = front_depth(input, ray.front_depth * thickness);
    let flash = exp2(-21.0 * age - 66.0 * dot(p,p));
    // A fireball radiates like a blackbody: fast early cooling that levels
    // into a long incandescent roll before the fuel is spent. The linear
    // drain spent the whole flame in the first half of its authored life.
    // The spare channels of the two density samples describe cooler pockets.
    // Filter these seams out on subpixel impacts. Preserve the brief flash.
    let resolved = 1. - smoothstep(0.3, 1., fwidth(r) * 36.);
    let pockets = 0.56 * curl.w + 0.48 * fine.z * resolved;
    let cooling = smoothstep(0.015, 0.15, age) * (0.23 - pockets);
    let heat = 1.24 - 2.4 * age * (0.35 + 0.65 * age) - front * 0.94 + fuel * 0.32 + fold * 0.32 - cooling;
    let coal = vec3f(0.16, 0.105, 0.072) * (1.0 + 0.51 * fold);
    let flame = mix(vec3f(1.0, 0.21, 0.024), vec3f(1.0, 0.81, 0.29), smoothstep(0.22, 0.80, heat));
    let hot = mix(flame, vec3f(1.0, 0.99, 0.85), smoothstep(0.76, 1.25, heat + flash));
    let color = mix(coal, hot, smoothstep(0.015, 0.36, heat));

    // Two uneven, tapered trails per lobe. Their tips slow while the
    // glowing tail shortens. Antialias across a pixel at tactical zoom.
    let angle = seed.x * 6.283185;
    let axis = vec2f(cos(angle), sin(angle));
    let fan = vec2f(dot(p, axis), dot(p, vec2f(-axis.y, axis.x)));
    let along = vec2f(fan.x, -0.6 * fan.x + 0.8 * fan.y);
    let across = abs(vec2f(fan.y, 0.8 * fan.x + 0.6 * fan.y));
    let travel = saturate(age * vec2f(3.5 + seed.y, 5.0 - seed.x));
    let head = 0.10 + vec2f(0.36, 0.22 + 0.10 * seed.y) * travel * (2.0 - travel);
    let aa = max(fwidth(across), vec2f(0.001));
    let line = (1.0 - smoothstep(vec2f(0.001), 0.007 + aa, across)) * (0.014 / (0.014 + aa));
    let trail = smoothstep(head * (0.12 + 0.7 * travel), head, along)
              * (1.0 - smoothstep(head, head + 0.017, along));
    let sparks = dot(line * trail, 1.0 - travel) * (0.32 + 0.68 * input.color.a);
    // Dissipation tears the thinning body apart along its own turbulence
    // rather than dimming it in place: late in life the cooler folds thin
    // out first while the hotter filaments linger, so the last frames read
    // as ragged embers breaking up instead of a blob fading out.
    let dissolve = smoothstep(0.42, 0.88, age);
    let ragged = mix(1.0, smoothstep(-0.25, 0.85, fold + 0.35 * detail.x), dissolve * 0.85);
    let fade = 1.0 - smoothstep(0.42, 0.92, age);
    let density = body * (0.54 + 0.46 * fuel) * fade * ragged * (1. - 0.45 * saturate(cooling));
    let path = saturate(0.64 * ray.length);
    // The impact core quenches against the material at its source.
    let root = smoothstep(0., 1., input.clearance);
    let mask = min(root, ray.coverage) * path * input.alpha * (1.0 - smoothstep(0.43, 0.5, r));
    let power = max(input.color.r, max(input.color.g, input.color.b));
    // Split optical depth, not final opacity. Five translucent layers
    // should preserve a bright center without whitening the thin edges.
    let opacity = saturate((density + flash + sparks) * mask * saturate(power));
    let share = saturate(input.color.a);
    var alpha = opacity;
    if share < 1.0 {
        alpha = 1.0 - pow(max(0.0001, 1.0 - opacity), share);
    }
    let light = color * density + vec3f(1.0, 0.95, 0.75) * flash + vec3f(1.0, 0.69, 0.26) * sparks;
    let white = (1.0 - share) * 0.46 * smoothstep(0.32, 0.97, heat);
    let tint = mix(input.color.rgb / max(power, 0.001), vec3f(1.0, 0.96, 0.76), white);
    return BurstOutput(vec4f(tint * light * (alpha / max(0.001, density + flash + sparks)), alpha), depth);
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
    let age = saturate(phase.z);
    // Advect a coarse fold and a smaller incandescent seam through the
    // same roll. Filter fine detail away as the footprint shrinks.
    let chord = sqrt(saturate(1. - 4. * dot(p, p)));
    let flow = density_point(input, chord) * (2.9 - 0.85 * age) + material_seed(phase);
    let roll = eddy(flow).x;
    let bend = vec2f(-p.y, p.x) * roll;
    let uv = input.tex_coord + bend * 0.24;
    let tex = textureSample(particle_texture, particle_sampler, clamp(uv, vec2f(0.01), vec2f(0.99)));
    let detail = flow * 2.87 + vec3f(bend * 5.2, age * 1.6);
    let rate = fwidth(detail);
    let fold = eddy(detail).y * (1. - smoothstep(0.22, 0.65, max(rate.x, max(rate.y, rate.z))));
    let r = length(p);
    let edge = 1.0 - smoothstep(0.39, 0.50, r);
    let depth = 1.0 - smoothstep(0.05, 0.45, r + 0.095 * roll + 0.046 * fold);
    let heat = saturate(depth * (1.22 + 0.32 * fold) - 0.72 * age - 0.29 * roll);
    let tint = mix(vec3f(0.84, 0.29, 0.09), vec3f(1.12, 1.16, 1.19), heat);
    let glow = luminous(input, tex, tint);
    let shell = edge * depth;
    return vec4f(glow.rgb * shell * (0.35 + 0.82 * heat), glow.a * shell);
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
    if r2 >= 0.25 || input.color.a * input.alpha <= 0.0 { discard; }
    let phase = input.world_position;
    let cooling = smoothstep(0.0, 1.0, phase.z);
    let width = mix(115.0, 165.0, phase.x) / (1.0 + cooling);
    let core = exp2(-width*r2) * (1.0 - 0.64*cooling);
    let halo = mix(0.09, 0.19, phase.y) * exp2(-26.0*r2);
    return luminous(input,vec4f(1.0),vec3f((core+halo)*(1.0-smoothstep(0.12,0.25,r2))));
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
    // Sample a continuous slice along the path instead of replaying the
    // entire texture on each segment. The hot end has a narrower core.
    let along = dot(input.world_position, vec3f(0.17, 0.11, 0.23));
    let section = vec2f(0.5 + 0.24 * sin(along), input.tex_coord.y);
    let uv = select(section, section.yx, size.y > size.x);
    let tex = textureSample(particle_texture, particle_sampler, uv);
    let cross_section = abs(input.tex_coord.y - 0.5);
    let width = max(fwidth(cross_section),0.025);
    let heat = saturate(max(input.color.r, input.color.g));
    let core = exp2(-mix(22., 94., heat) * cross_section * cross_section);
    let taper = 1.0 - smoothstep(max(0.18,0.49-width),0.5,cross_section);
    return luminous(input,tex,vec3f(taper*(0.44+0.96*core)));
}

@fragment
fn fs_volume_glow(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord-0.5;
    let uv_dx = dpdx(input.tex_coord);
    let uv_dy = dpdy(input.tex_coord);
    let radius = dot(p,p);
    if radius >= 0.25 || input.color.a * input.alpha <= 0.0 { discard; }
    let tex = textureSampleGrad(particle_texture,particle_sampler,input.tex_coord, uv_dx, uv_dy);
    let core = exp2(-65.0*radius);
    let rolloff = 1.0 - smoothstep(0.12,0.25,radius);
    return luminous(input,tex,vec3f((0.90+0.24*core)*rolloff));
}

// Continuous lattice noise in lobe coordinates. Offset each octave so
// neighboring plumes do not trace the same parallel sine contours.
@fragment
fn fs_fireball(input: VertexOutput) -> BurstOutput {
    let xy = 2.0 * input.tex_coord - 1.0;
    let phase = input.world_position;
    let age = saturate(phase.z);
    let amount = input.alpha * input.color.a;
    let resolved = 1.0 - smoothstep(0.25, 0.8, length(fwidth(xy)) * 56.0);
    if age >= 1.0 || amount <= 0.0 { discard; }
    let ray = air_ray(input);
    let r2 = dot(ray.closest, ray.closest);
    let path = 0.5 * ray.length * amount * ray.coverage
             * (1. - smoothstep(0.65, 1., r2)) * (1. - smoothstep(0.64, 1., age));
    if path <= 0. { discard; }
    let depth = front_depth(input, ray.front_depth);
    let seed = material_seed(phase);
    let mid = ray_sample(ray, ray.entry - 0.5 * ray.length);
    let drift = eddy(mid * 3.45 + seed);
    let grain = eddy(mid * 42. + 3.1 * drift.xyz + seed).x * resolved;
    let power = max(input.color.r, max(input.color.g, input.color.b));
    let tint = mix(input.color.rgb / max(power, 0.001), vec3f(1.), 0.74);
    var light = vec3f(0.);
    var clear = 1.0;
    for (var i = 0; i < 3; i++) {
        let z = ray.entry - (f32(i) + 0.5) * (ray.length / 3.);
        let sample_pos = ray_sample(ray, z);
        let uv = sample_pos * 6.6 + seed + 1.3 * drift.xyz;
        let cell = eddy(uv);
        let fine = eddy(uv * 2.52 + cell.xyz * 1.55).g;
        let fuel = 0.69 - r2 - z*z + 0.26 * drift.w + 0.39 * cell.x + 0.19 * fine + 0.08 * grain;
        let density = smoothstep(-0.16, 0.39, fuel);
        let absorb = 1. - exp2(-1.18 * path * power * density);
        let heat = 0.48 + fuel * 0.9 + 0.29 * cell.y + 0.22 * fine + 0.16 * grain - age * 1.47;
        let soot = vec3f(0.19, 0.155, 0.13) * (0.96 + 0.29 * drift.w + 0.31 * sample_pos.z);
        let flame = mix(vec3f(0.92, 0.29, 0.048), vec3f(1.35, 1.06, 0.74),
                        smoothstep(0.22, 0.91, heat));
        light += clear * absorb * mix(soot, flame * tint, smoothstep(0.02, 0.42, heat));
        clear *= 1.0 - absorb;
    }
    return BurstOutput(vec4f(light, 1.0 - clear), depth);
}

fn aurora_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = p - i;
    let w = f * f * (3. - 2. * f);
    var h = fract((dot(i, vec2f(1., 57.)) + vec4f(0., 1., 57., 58.)) * 0.1031);
    h = h * (h + 33.33);
    h = fract(h * (h + h));
    let rows = mix(h.xz, h.yw, w.x);
    return mix(rows.x, rows.y, w.y);
}

// Rays run up the curtain: they depend on where its foot stands, hardly on
// height. Long gaps drift through, so it reads as light and never as a wall.
@fragment
fn fs_aurora(input: VertexOutput) -> @location(0) vec4f {
    let foot = input.world_position.xy;
    let danger = input.tex_coord.x;
    let up = input.tex_coord.y;
    let t = input.color.x;
    let seed = input.world_position.z;
    let shear = foot + vec2f(up * 3., -up * 2.);
    let broad = aurora_noise(foot * 0.026 + vec2f(0.09 * t + seed, 0.05 * t));
    let mid = aurora_noise(shear * 0.13 + vec2f(-0.22 * t, seed + 0.16 * t));
    let fine = aurora_noise(shear * 0.55 + vec2f(0.5 * t, -0.4 * t + seed));
    let rays = 0.30 + 0.70 * mid * mid * 1.8 + 0.42 * (fine - 0.5);
    let reach = 0.55 + 0.45 * mid;
    let k = up / reach;
    let body = smoothstep(0., 0.09, up) * exp2(-1.9 * k) * (1. - smoothstep(0.62, 1., k));
    let open = smoothstep(0.24, 0.56, broad);
    let light = body * rays * open * input.alpha;
    let foot_hue = mix(vec3f(0.20, 1.00, 0.46), vec3f(0.10, 0.96, 0.78), danger);
    let mid_hue = mix(vec3f(0.10, 0.62, 0.92), vec3f(0.22, 0.42, 1.00), danger);
    let top_hue = vec3f(0.72, 0.22, 0.95);
    let hue = mix(mix(foot_hue, mid_hue, smoothstep(0.08, 0.42, k)), top_hue, smoothstep(0.34, 0.80, k));
    // The hem burns brightest, near white where the dose is deadly.
    let hem = exp2(-abs(up - 0.06) * 26.) * (0.35 + 0.65 * danger);
    let color = hue * light * 1.1 + mix(hue, vec3f(0.85, 1., 0.95), 0.35) * hem * open * rays * input.alpha * 0.26;
    return vec4f(color, saturate(0.42 * light));
}
