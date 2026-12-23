// Particle Additive Blending Fragment Shader
// For bright effects like explosions, muzzle flashes, sparks

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
    @location(8) overhead: f32,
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
    let heat = mask.r;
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
    // Thin, cooling tips break up before the bright base. Use the same
    // rising folds for temperature and coverage, even on rotated sprites.
    let fuel = saturate(0.79 + 0.25 * tongue + 0.21 * eddy - 0.54 * lift);
    let temperature = saturate(root + 0.54 * fuel);
    let hot = fire.rgb * mix(vec3f(1.0, 0.51, 0.26), vec3f(1.09, 1.23, 1.39), temperature);
    // One rising cinder per sprite, fading on either side of the phase wrap.
    let flight = fract(phase.z * 0.24);
    let delta = vec2f(x - 0.17 * sin(phase.z * 1.8), y + 0.42 * flight);
    let aa = max(0.004, length(fwidth(delta)) * 0.5);
    let ember = (1.0 - smoothstep(0.0, 0.011 + aa, length(delta))) *
        (0.011 / (0.011 + aa)) * flight * (1.0 - flight) * 4.0;
    let spark = vec3f(1.0, 0.57, 0.18) * ember * input.color.a * input.alpha;
    let coverage = opacity * mix(1., fuel, lift);
    return vec4f(input.color.rgb * edge * (hot * coverage + spark * opacity), coverage);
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
    let r = length(p);
    let t = 1.0 - exp2(-16.0 * age);
    let q = p * (19.0 - 7.0 * t) + 6.283185 * seed;
    let drift = vec2f(2.8, -3.6) * t;
    let rolls = vec2f(plume_noise(q * 0.43 + drift), plume_noise(q.yx * 0.52 - drift + 9.1))
              + 0.46 * sin(q + 1.46 * sin(q.yx + drift));
    let detail = sin(2.7 * q.yx + rolls * 2.7 - age * 6.0);
    let fold = dot(rolls, vec2f(0.42, 0.34)) + dot(detail, vec2f(0.18, 0.14));
    let uv = clamp(0.5 + p * 1.24 + rolls * 0.045, vec2f(0.003), vec2f(0.997));
    let fire = textureSample(particle_texture, particle_sampler, uv);
    let fuel = max(fire.r, max(fire.g, fire.b)) * fire.a;
    let front = r * (1.0 + 0.27 * fold) / (0.15 + 0.19 * t);
    let body = 1.0 - smoothstep(0.42, 1.12, front);
    let thickness = sqrt(saturate(1.0 - 4.0 * dot(p,p))) * (0.84 + 0.16 * fold);
    let dz = input.cap_zw * (thickness * input.position.w);
    let depth = saturate((input.position.z + dz.x) / max(0.0001, 1.0 + dz.y));
    let flash = exp2(-21.0 * age - 66.0 * dot(p,p));
    // A fireball radiates like a blackbody: fast early cooling that levels
    // into a long incandescent roll before the fuel is spent. The linear
    // drain spent the whole flame in the first half of its authored life.
    let heat = 1.24 - 2.4 * age * (0.35 + 0.65 * age) - front * 0.94 + fuel * 0.32 + fold * 0.32;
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
    let density = body * (0.54 + 0.46 * fuel) * fade * ragged;
    let mask = contact(input, depth) * input.alpha * (1.0 - smoothstep(0.43, 0.5, r));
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
    let flow = p * (5.8 - 1.7 * age) + phase.xy * 13.0 + vec2f(0., age * 2.8);
    let roll = plume_noise(flow);
    let bend = vec2f(-p.y, p.x) * roll;
    let uv = input.tex_coord + bend * 0.24;
    let tex = textureSample(particle_texture, particle_sampler, clamp(uv, vec2f(0.01), vec2f(0.99)));
    let detail = flow.yx * 2.87 + bend * 5.2 + age * 1.6;
    let rate = fwidth(detail);
    let fold = plume_noise(detail) * (1.0 - smoothstep(0.22, 0.65, max(rate.x, rate.y)));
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
fn plume_noise(p: vec2f) -> f32 {
    let cell = floor(p);
    let t = fract(p);
    let w = t*t*(3.0-2.0*t);
    // Hash exact lattice addresses as in wisp_noise. Adding fractional
    // phases before sin gave shared corners different values on large bursts.
    let corners = dot(cell, vec2f(1., 113.)) + vec4f(0., 1., 113., 114.);
    var h = fract(corners * 0.1031);
    h = h * (h + 33.33);
    let n = fract(h * (h + h));
    let row = mix(n.xz, n.yw, w.x);
    return mix(row.x, row.y, w.y) * 2.0 - 1.0;
}

// Interpolate two lattice planes in depth. Both use the same integer
// coordinates on their common face as the column rolls upward.
fn fire_noise(p: vec3f) -> f32 {
    let z = floor(p.z);
    let t = fract(p.z);
    let plane = p.xy + vec2f(19., 37.) * z;
    return mix(plume_noise(plane), plume_noise(plane + vec2f(19.,37.)), t*t*(3.-2.*t));
}

@fragment
fn fs_fireball(input: VertexOutput) -> BurstOutput {
    let xy = 2.0 * input.tex_coord - 1.0;
    let phase = input.world_position;
    let age = saturate(phase.z);
    let r2 = dot(xy, xy);
    let amount = input.alpha * input.color.a;
    let resolved = 1.0 - smoothstep(0.25, 0.8, length(fwidth(xy)) * 56.0);
    if r2 >= 1.0 || age >= 1.0 || amount <= 0.0 { discard; }
    // Bound the march by the actual ellipsoid. Depth and optical path
    // shrink together at the silhouette, including at a wall intersection.
    let chord = sqrt(1.0 - r2);
    let dz = input.cap_zw * (chord * input.position.w);
    let depth = saturate((input.position.z + dz.x) / max(0.0001, 1.0 + dz.y));
    let path = chord * amount * contact(input, depth)
             * (1.0 - smoothstep(0.70, 1.0, r2)) * (1.0 - smoothstep(0.64, 1.0, age));
    if path <= 0.0 { discard; }

    // Three midpoint samples from the near face to the far face. Share
    // fine detail across the ray. Cool soot in front absorbs the hot core.
    let uv = xy * 3.5 + phase.xy * 13.0 + vec2f(0., age * 5.5);
    let fold = plume_noise(uv);
    let drift = vec2f(fold, plume_noise(uv.yx + 8.7));
    // Rotate successive scales off the lattice axes. Fade the finest
    // eddies when the projected footprint cannot resolve them.
    let detail = vec2f(uv.x + uv.y, uv.y - uv.x) * 2.9 + 2.2 * drift + age * 2.0;
    let fine = plume_noise(detail);
    let grain = plume_noise(detail * 3.81 + 2.7 * fine) * resolved;
    let power = max(input.color.r, max(input.color.g, input.color.b));
    let tint = mix(input.color.rgb / max(power, 0.001), vec3f(1.), 0.74);
    var light = vec3f(0.);
    var clear = 1.0;
    for (var i = 0; i < 3; i++) {
        let z = (1.0 - f32(i)) * (2.0/3.0) * chord;
        let cell = fire_noise(vec3f(1.64 * uv + drift, z * 2.4 + phase.x + age * 3.0));
        let fuel = 0.76 - r2 - z*z + 0.19 * fold + 0.32 * cell + 0.16 * fine + 0.068 * grain;
        let density = smoothstep(-0.14, 0.38, fuel);
        let absorb = 1.0 - exp2(-1.05 * path * power * density);
        let heat = 0.55 + fuel * 0.82 + 0.27 * cell + 0.13 * fine + 0.06 * grain - age * 1.49;
        let soot = vec3f(0.19, 0.155, 0.13) * (0.95 + 0.27 * fold + 0.20 * z);
        let flame = mix(vec3f(0.88, 0.245, 0.046), vec3f(1.12, 1.02, 0.83),
                        smoothstep(0.31, 0.85, heat));
        light += clear * absorb * mix(soot, flame * tint, smoothstep(0.02, 0.42, heat));
        clear *= 1.0 - absorb;
    }
    return BurstOutput(vec4f(light, 1.0 - clear), depth);
}
