// Particle Alpha Blending Fragment Shader
// For smoke, dust, and transparent effects

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
    @location(8) overhead: f32,
    @location(4) clearance: f32,
    @location(5) sky_dir: vec2f,
    @location(6) soft_depth: vec3f,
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

    // Early discard for fully transparent pixels
    if (final_color.a < 0.01) {
        discard;
    }

    return final_color;
}

// Scattered fire light by sprite position. `sky_dir` points to the sky in
// sprite space; the lower half gains what the upper half loses (mean ~1).
fn underside_light(p: vec2f, sky_dir: vec2f) -> f32 {
    return 0.72 + 0.62 * saturate(0.5 - 1.6 * dot(p, sky_dir));
}

// Smooth value noise in moving sprite coordinates. A cell smaller than
// two screen pixels fades to its mean, including in oblique views.
fn wisp_noise_fw(p: vec2f, footprint: vec2f) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let t = f * f * (3.0 - 2.0 * f);
    let corners = dot(cell, vec2f(1.0, 113.0)) + vec4f(0.0, 1.0, 113.0, 114.0);
    var h = fract(corners * 0.1031);
    h = h * (h + 33.33);
    h = fract(h * (h + h));
    let rows = mix(h.xz, h.yw, t.x);
    let visible = 1.0 - smoothstep(0.22, 0.5, max(footprint.x, footprint.y));
    return (mix(rows.x, rows.y, t.y) - 0.5) * visible;
}

fn wisp_noise(p: vec2f) -> f32 {
    return wisp_noise_fw(p, fwidth(p));
}

// A plume is a rolling volume of suspended material. The emitter owns
// travel and lifetime. Reconstruct density inside each overlapping lobe.
@fragment
fn fs_plume(input: VertexOutput) -> @location(0) vec4<f32> {
    let p = input.tex_coord - 0.5;
    let uv_dx = dpdx(input.tex_coord);
    let uv_dy = dpdy(input.tex_coord);
    let q_fw = fwidth(p) * 3.9;
    let base_alpha = input.color.a * input.alpha;
    if dot(p, p) >= 0.245025 || base_alpha <= 0.0 { discard; }
    let edge = 1. - smoothstep(0.34, 0.495, length(p));
    if edge <= 0.0 { discard; }
    let phase = input.world_position;
    let age = saturate(phase.z);
    let seed = phase.xy * 17.3;
    let q = p * 3.9 + seed - input.sky_dir * (age * 1.35);
    let curl = vec2f(wisp_noise_fw(q, q_fw), wisp_noise_fw(q.yx + 4.72, q_fw.yx));
    let flow = q + curl * 0.78;
    let flow_fw = q_fw * 2.21;
    let fold = wisp_noise_fw(flow * 2.21 - 0.53 * age, flow_fw);
    let fine = wisp_noise_fw(vec2f(flow.x - flow.y, flow.y + flow.x) * 3.6 + age, vec2f(q_fw.x + q_fw.y) * 3.6);
    let bent = p + (0.17 + age * 0.09) * curl;
    let radius = length(bent) - 0.14 * fold - 0.055 * fine;
    let body = 1. - smoothstep(0.015, 0.46, radius);
    // Retain small-scale pigment from the source without inheriting its
    // circular mask. The same folds break the outline and shade the core.
    let tex = textureSampleGrad(particle_texture, particle_sampler, clamp(0.5 + bent * 0.76, vec2f(0.01), vec2f(0.99)), uv_dx * 0.76, uv_dy * 0.76);
    let density = body * edge * (0.53 + 0.47 * tex.a)
        * max(0., 0.91 + 0.66 * curl.y + 0.82 * fold + 0.36 * fine);
    let thickness = density * base_alpha * contact(input, input.position.z);
    // Transparent fragments need neither the blocker lookup, local light list,
    // nor a colour attachment blend.
    if thickness <= 0. { discard; }
    let blocker = wisp_noise_fw(flow * 2.21 - 0.53 * age + input.sky_dir * 0.64, flow_fw);
    let transmission = exp2(-1.68 * density);
    let skylight = 0.54 + 0.49 * transmission + 0.27 * (fold - blocker) + 0.12 * fine;
    let ash = vec3f(0.115, 0.105, 0.096);
    let pigment = max(ash, input.color.rgb * mix(vec3f(1.), tex.rgb, 0.74));
    // Fires and blasts sit below their smoke: the side facing away from the
    // sky catches more of their light, the sunlit crown a little less.
    let scatter = incident(input.scatter_pos) * (0.39 + 0.72 * transmission) * underside_light(p, input.sky_dir);
    let ambient = pigment * skylight;
    return vec4f(light_rolloff(ambient, ambient + scatter), smoke_coverage(thickness));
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
    let alpha = dirt.a * (1.0 + 0.66 * grains) * input.color.a * input.alpha * falloff * contact(input, input.position.z);
    // Dense dust casts into the lower folds while the leading edge catches light.
    let roll = wisp_noise(uv * 9.0 + phase.xy - p * phase.z * 3.0);
    if alpha <= 0. { discard; }
    let ridge = smoothstep(0.04, 0.16, contour);
    let scattering = 0.89 + ridge * 0.20 + roll * 0.38 - 0.12 * p.y;
    let shade = input.color.rgb * dirt.rgb * scattering;
    let lit = shade + 0.38 * incident(input.scatter_pos) * underside_light(p, input.sky_dir);
    return vec4f(light_rolloff(shade, lit), saturate(alpha * (1.0 + roll * 0.42)));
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
    let coverage = froth * input.color.a * input.alpha * edge * contact(input, input.position.z);
    let beads = wisp_noise(uv * 47.0 + phase.xy * 9.0 + flow * 12.0);
    let specks = smoothstep(0.18, 0.39, beads);
    let spray = mix(foam.rgb, vec3f(1.0), 0.32 * crest + 0.43 * specks);
    return vec4f(input.color.rgb * spray, clamp(coverage * (1.0 + 0.42 * specks), 0.0, 1.0));
}

fn soft_surface(input: VertexOutput, tex: vec4f, gain: vec3f, coverage: f32) -> vec4f {
    let a = tex.a * input.color.a * input.alpha * contact(input, input.position.z);
    return vec4f(input.color.rgb * tex.rgb * gain, saturate(a * coverage));
}

@fragment
fn fs_spray(input: VertexOutput) -> @location(0) vec4f {
    let uv = input.tex_coord;
    let phase = input.world_position;
    let flow = uv + phase.xy - vec2f(0.04,0.41)*phase.z;
    let ribbon = wisp_noise(flow*vec2f(17.0,4.0));
    let drop = wisp_noise(flow*vec2f(47.0,30.0) + ribbon);
    // Feather the whole footprint. wisp_noise already filters droplets
    // smaller than two screen pixels.
    let offset = uv - vec2f(0.5);
    let edge = 1.0 - smoothstep(0.035, 0.25, dot(offset, offset));
    let tex = textureSample(particle_texture, particle_sampler, uv + vec2f(0.037*ribbon*edge,0.0));
    let scatter = smoothstep(0.12, 0.42, drop);
    let coverage = edge * (0.83 + 0.32*ribbon + 0.22*scatter);
    return soft_surface(input, tex, vec3f(1.0 + 0.1*scatter), coverage);
}

@fragment
fn fs_frost(input: VertexOutput) -> @location(0) vec4f {
    let uv = input.tex_coord;
    let phase = input.world_position;
    let tex = textureSample(particle_texture, particle_sampler, uv);
    let drift = wisp_noise(uv*12.0 + phase.xy + vec2f(0.0,phase.z));
    let ice = wisp_noise(uv*41.0 + phase.yx*12.0);
    let glitter = smoothstep(0.25,0.45,ice) * (0.5+0.5*cos(phase.z*9.0 + drift*6.28));
    return soft_surface(input,tex,vec3f(1.0+0.13*drift) + vec3f(0.22,0.26,0.3)*glitter,
                        1.0 + 0.28*ice + 0.16*drift);
}

@fragment
fn fs_oil(input: VertexOutput) -> @location(0) vec4f {
    let uv = input.tex_coord;
    let phase = input.world_position;
    let tex = textureSample(particle_texture, particle_sampler, uv);
    let pool = wisp_noise(uv*5.0 + phase.xy + phase.z*0.25);
    let film = pool*16.0 + length(uv-0.5)*21.0 - phase.z*3.0;
    let resolve = 1.0 - smoothstep(0.85,3.0,fwidth(film));
    let tint = cos(vec3f(film) + vec3f(0.0,2.09,4.19));
    return soft_surface(input,tex,vec3f(1.0) + 0.23*tint*resolve,1.0+0.09*pool);
}

@fragment
fn fs_fragment(input: VertexOutput) -> @location(0) vec4f {
    let tex = textureSample(particle_texture, particle_sampler, input.tex_coord);
    let phase = input.world_position;
    let facing = cos(phase.x*6.28 + phase.z*7.0);
    let grain = wisp_noise(input.tex_coord*32.0 + phase.xy);
    let relief = clamp(dpdx(tex.a)*facing + dpdy(tex.a),-0.35,0.35);
    return soft_surface(input,tex,vec3f(1.0 + 0.11*facing + 0.12*grain + 0.28*relief),1.0);
}

@fragment
fn fs_puff(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let flow = p + phase.xy - vec2f(0.08,0.28)*phase.z;
    let wind = wisp_noise(flow*6.0);
    let folds = wisp_noise(flow*16.0 + wind);
    let density = 1.0-smoothstep(0.04,0.48,length(p) + 0.11*wind);
    let edge = 1.0-smoothstep(0.37,0.5,length(p));
    return soft_surface(input,vec4f(1.0),vec3f(0.93+0.2*wind),density*edge*(0.8+0.37*folds));
}

@fragment
fn fs_trail(input: VertexOutput) -> @location(0) vec4f {
    // Continuous world-space eddies along the entire flight path. The
    // narrow axis of the retail 16x64 contrail is its alpha cross-section.
    let p = input.world_position;
    let q = p.xy + p.z * vec2f(0.57, -0.83);
    let curl = wisp_noise(q * 0.058);
    let fringe = wisp_noise(q * 0.24 + vec2f(0.0, 4.8));
    let across = input.tex_coord.y;
    let fade = 1.0 - smoothstep(0.32, 0.5, abs(across - 0.5));
    let v = across + (0.19 * curl + 0.07 * fringe) * fade;
    let size = textureDimensions(particle_texture);
    let uv = select(vec2f(input.tex_coord.x, v), vec2f(v, 0.5 + 0.78 * curl), size.y > size.x);
    let tex = textureSample(particle_texture, particle_sampler, uv);
    return soft_surface(input, tex, vec3f(1.0 + 0.09 * fringe),
                        fade * (0.93 + 0.41 * curl + 0.24 * fringe));
}

// Each puff rides its authored emitter. Advect the interior across the stem,
// then curl out over the lip of the cap. Phase is simulation age, not wall time.
fn cloud_lobe(input: VertexOutput, crown: bool, front: bool) -> vec4f {
    let p = input.tex_coord - 0.5;
    let uv_dx = dpdx(input.tex_coord);
    let uv_dy = dpdy(input.tex_coord);
    let p_fw = fwidth(p);
    let phase = input.world_position;
    let age = saturate(phase.z);
    let base_alpha = input.alpha * input.color.a;
    // Turbulence must die away before it can reveal the raster boundary.
    if dot(p, p) >= 0.25 || (front && age >= 0.94) || base_alpha <= 0.0 { discard; }
    let seed = phase.xy * 11.3;
    let r = length(p);
    let axis = select(vec2f(0.0, 1.0), p / max(r, 0.002), crown || front);
    let flow = p * 5.7 + seed - axis * (age * select(2.5, 1.15, crown));
    let flow_fw = p_fw * 5.7;
    let curl = vec2f(wisp_noise_fw(flow, flow_fw), wisp_noise_fw(flow.yx + 8.3, flow_fw.yx));
    let fold = wisp_noise_fw(flow * 2.7 + curl * 1.7, flow_fw * 2.7);
    let edge = (1.0 - smoothstep(0.28, 0.49, r + 0.09 * fold + 0.06 * curl.y))
             * (1.0 - smoothstep(0.415, 0.495, r));
    if edge <= 0.0 { discard; }
    let roll = sin(12.0 * r - age * 6.8 + curl.x * 2.4);
    let uv = input.tex_coord + edge * (curl * 0.13 + axis * (0.047 * roll));
    let mask = textureSampleGrad(particle_texture, particle_sampler, clamp(uv, vec2f(0.01), vec2f(0.99)), uv_dx, uv_dy);
    if mask.a == 0. { discard; }
    let clear = contact(input, input.position.z);
    if clear == 0. { discard; }
    let fine = wisp_noise_fw(flow * 6.2 + curl * 2.9, flow_fw * 6.2);
    let rim = smoothstep(0.09, 0.39, r);
    let relief = 0.86 + 0.48 * curl.y + 0.32 * fold + 0.14 * fine;
    let bounce = (1.0 - age) * (1.0 - age) * select(0.32, 0.64, crown);
    let glow = select(vec3f(1.0, 0.43, 0.13) * bounce * (1.0 - rim), vec3f(0.0), front);
    let flash = 0.42 * incident(input.scatter_pos) * underside_light(p, input.sky_dir);
    let pigment = input.color.rgb * mask.rgb + flash;
    let grey = dot(pigment, vec3f(0.28, 0.57, 0.15));
    let cooling = select(0.72 * smoothstep(0.07, 0.54, age), 0.0, front);
    let smoke = mix(pigment, grey * vec3f(0.86, 0.83, 0.8), cooling);
    let raw = smoke * (relief + rim * 0.22) + glow * (1.0 - cooling);
    // Cooling is linear in the pigment, so the flash's own share is known.
    // Roll off only what it added; an unlit lobe keeps its exact colour.
    let flash_smoke = mix(flash, dot(flash, vec3f(0.28, 0.57, 0.15)) * vec3f(0.86, 0.83, 0.8), cooling);
    let light = light_rolloff(raw - flash_smoke * (relief + rim * 0.22), raw);
    let density = mask.a * (1.0 + 0.54 * fold + 0.24 * fine);
    // The expanding front is thin airborne dust. Soften individual puffs
    // before their edges separate and the underlying ring becomes visible.
    let skirt = select(1.0, (0.37 + 0.14 * roll) * (1.0 - smoothstep(0.42, 0.94, age)), front);
    let dust = mix(light, vec3f(0.49, 0.42, 0.34), 0.26);
    let optical = input.alpha * input.color.a * density * skirt * edge * clear;
    if (front) { return vec4f(dust, saturate(optical)); }
    // Integrate a rounded lobe along the view ray analytically. Coverage
    // follows the chord through the smoke and stays bounded at a junction.
    let xy = p * 2.0 + 0.12 * curl;
    let chord = sqrt(saturate(1.0 - dot(xy, xy)));
    let sky = saturate(dot(vec3f(xy, chord), vec3f(-0.38, -0.77, 0.5)));
    return vec4f(light * (0.8 + 0.37 * sky), 1.0 - exp2(-2.35 * optical * chord));
}

@fragment
fn fs_column(input: VertexOutput) -> @location(0) vec4f {
    return cloud_lobe(input, false, false);
}

@fragment
fn fs_crown(input: VertexOutput) -> @location(0) vec4f {
    return cloud_lobe(input, true, false);
}

@fragment
fn fs_dust_front(input: VertexOutput) -> @location(0) vec4f {
    return cloud_lobe(input, false, true);
}
