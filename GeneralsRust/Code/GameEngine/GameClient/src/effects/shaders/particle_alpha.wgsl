// Particle Alpha Blending Fragment Shader
// For smoke, dust, and transparent effects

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

// Fire illuminates the bottom of a column more strongly. For surface
// grit, measure height along the projected sky direction.
fn underside_light(height: f32) -> f32 {
    return 0.72 + 0.62 * saturate(0.5 - 0.8 * height);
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

// Integrate the visible column and sample the material toward the sun.
// Two staggered strata carry different folds, tied to the same advecting
// volume. Extinction and self-shadowing therefore move together.
struct Suspended {
    mass: f32,
    light: f32,
    tint: vec3f,
    point: vec3f,
    radius: f32,
    underside: f32,
}

fn suspended(input: VertexOutput, crown: bool, front: bool) -> Suspended {
    let p = input.tex_coord - 0.5;
    let dx = dpdx(input.tex_coord);
    let dy = dpdy(input.tex_coord);
    let amount = input.color.a * input.alpha;
    let phase = input.world_position;
    if amount <= 0. || (front && phase.z >= 0.94) { discard; }
    let ray = air_ray(input);
    let r2 = dot(ray.closest, ray.closest);
    let path = 0.5 * ray.length * ray.coverage * amount;
    if path <= 0. { discard; }

    let middle = ray.entry - 0.5 * ray.length;
    let at = ray_sample(ray, middle);
    let seed = material_seed(phase);
    let lift = phase.z * select(1.2, 0.4, front);
    let spread = select(0., 0.74 * phase.z, crown || front);
    let flow = at * 2.85 + seed - vec3f(at.xy * spread, lift);
    let curl = eddy(flow);
    let warped = flow * 2.32 + curl.xyz * 1.45;
    let step = ray.axis * (1.56 * ray.length);
    let near_cell = eddy(warped + step);
    let far_cell = eddy(warped - step);
    let detail = 1. - smoothstep(0.24, 0.85, max(length(dx), length(dy)) * 36.);
    let fine = eddy(warped * 3.1 + near_cell.xyz).w * detail;
    let billow = 0.52 * curl.w + 0.32 * near_cell.x + 0.25 * far_cell.x + 0.19 * fine;
    let rim = (1. - smoothstep(0.04, 0.92, r2 - 0.68 * billow))
            * (1. - smoothstep(0.64, 0.98, r2));
    if rim <= 0. { discard; }
    let uv = clamp(0.5 + p * 0.72 + 0.095 * curl.xy, vec2f(0.01), vec2f(0.99));
    let tint = textureSampleGrad(particle_texture, particle_sampler, uv, dx * 0.72, dy * 0.72);
    let mass = path * rim * max(0., 0.87 + billow) * (0.45 + 0.55 * tint.a);
    if mass <= 0. { discard; }
    // Both the surface normal and the light step must account for the
    // height of the parcel. A broad steam layer has a nearly flat top.
    let volume = input.local_radius.w > 0.;
    let half = input.planes_axes.zw;
    let axes = select(vec3f(1.), select(half.xyx, half.xxy, uniforms.source_z_up != 0u), volume);
    let sun = uniforms.sunlight.xyz;
    let sun_axis = sun / axes;
    let light_step = sun_axis * inverseSqrt(max(1e-12, dot(sun_axis, sun_axis)));
    let blocker = eddy(warped + step + light_step * 1.28).x;
    let gradient = ray_sample(ray, ray.entry) / axes;
    let normal = gradient * inverseSqrt(max(1e-12, dot(gradient, gradient)));
    let sky = saturate(0.44 + 0.58 * dot(normal, sun));
    let shadow = saturate(0.46 + 0.65 * (blocker - near_cell.x) - 0.23 * fine);
    let shade = 0.42 + uniforms.sunlight.w * (0.18 + sky * 0.87 - 0.42 * shadow);
    let point = input.scatter_pos + select(vec3f(0.), at * axes, volume);
    let height = select(at.y, at.z, uniforms.source_z_up != 0u);
    let underside = underside_light(height);
    return Suspended(mass, max(0.23, shade), tint.rgb, point, sqrt(r2), underside);
}

@fragment
fn fs_plume(input: VertexOutput) -> @location(0) vec4<f32> {
    let smoke = suspended(input, false, false);
    let pigment = max(vec3f(0.115, 0.105, 0.096), input.color.rgb * mix(vec3f(1.), smoke.tint, 0.74));
    let opacity = smoke_coverage(smoke.mass);
    let scatter = incident(smoke.point) * (1.11 - 0.72 * opacity) * smoke.underside;
    let ambient = pigment * smoke.light;
    return vec4f(light_rolloff(ambient, ambient + scatter), opacity);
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
    let lit = shade + 0.38 * incident(input.scatter_pos) * underside_light(2. * dot(p, input.sky_dir));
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
    // Settled films share a continuous grain across neighboring cells.
    // The footprint only limits coverage. Wind moves airborne puffs.
    let film = input.scatter_pos.z;
    let flow = mix(p + phase.xy, input.scatter_pos.xy * 0.032, film)
             - vec2f(0.08, 0.28) * phase.z;
    let wind = wisp_noise(flow*6.0);
    let folds = wisp_noise(flow*16.0 + wind);
    let density = 1.0-smoothstep(0.04,0.48,length(p) + 0.11*wind);
    let edge = 1.0-smoothstep(0.37,0.5,length(p));
    let deposit = film * (wind + 0.65 * folds);
    return soft_surface(input,vec4f(1.),vec3f(0.93 + 0.2*wind + 0.39*deposit),
                        density * edge * max(0., 0.8 + 0.37 * folds + 1.32 * deposit));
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
    let cloud = suspended(input, crown, front);
    let age = saturate(input.world_position.z);
    let rim = smoothstep(0.18, 0.78, cloud.radius);
    let bounce = (1. - age) * (1. - age) * select(0.32, 0.64, crown);
    let glow = select(vec3f(1., 0.43, 0.13) * bounce * (1. - rim), vec3f(0.), front);
    let flash = 0.42 * incident(cloud.point) * cloud.underside;
    let pigment = input.color.rgb * cloud.tint + flash;
    let grey = dot(pigment, vec3f(0.28, 0.57, 0.15));
    let cooling = select(0.72 * smoothstep(0.07, 0.54, age), 0.0, front);
    let smoke = mix(pigment, grey * vec3f(0.86, 0.83, 0.8), cooling);
    let raw = smoke * (cloud.light + rim * 0.17) + glow * (1.0 - cooling);
    // Cooling is linear in the pigment, so the flash's own share is known.
    // Roll off only what it added; an unlit lobe keeps its exact colour.
    let flash_smoke = mix(flash, dot(flash, vec3f(0.28, 0.57, 0.15)) * vec3f(0.86, 0.83, 0.8), cooling);
    let light = light_rolloff(raw - flash_smoke * (cloud.light + rim * 0.17), raw);
    if front {
        let skirt = 0.42 * (1. - smoothstep(0.42, 0.94, age));
        return vec4f(mix(light, vec3f(0.49, 0.42, 0.34), 0.26), saturate(cloud.mass * skirt));
    }
    return vec4f(light, 1. - exp2(-2.55 * cloud.mass));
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
