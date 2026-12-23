// Terrain Shader for Command & Conquer Generals
// Handles terrain rendering with multi-texturing support

struct TerrainVertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) blend_indices: vec4<u32>,
    @location(4) blend_weights: vec4<f32>,
    @location(5) color: vec4<f32>,
    @location(6) blend_tex_coords: vec2<f32>,
    @location(7) blend_texture_slot: u32,
    @location(8) meadow_edge: vec4f,
    @location(9) surface_cover: vec4f,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) blend_weights: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) fog_factor: f32,
    // Bound texture-class slot of each blend weight; the four corners of a
    // cell carry the same slots (sorted by slot), so flat is exact.
    @location(6) @interpolate(flat) blend_indices: vec4<u32>,
    @location(7) blend_tex_coords: vec2<f32>,
    @location(8) @interpolate(flat) blend_texture_slot: u32,
    @location(9) coastal_exposure: vec2f,
    @location(10) meadow_edge: vec4f,
    @location(11) surface_cover: vec4f,
    @location(12) macro_noise: vec4f,
    @location(13) detail_env: vec4f,
}


@group(1) @binding(0)
var terrain_texture_0: texture_2d<f32>;
@group(1) @binding(1)
var terrain_texture_1: texture_2d<f32>;
@group(1) @binding(2)
var terrain_texture_2: texture_2d<f32>;
@group(1) @binding(3)
var terrain_texture_3: texture_2d<f32>;
@group(1) @binding(4)
var terrain_texture_4: texture_2d<f32>;
@group(1) @binding(5)
var terrain_texture_5: texture_2d<f32>;
@group(1) @binding(6)
var terrain_texture_6: texture_2d<f32>;
@group(1) @binding(7)
var terrain_texture_7: texture_2d<f32>;
@group(1) @binding(8)
var terrain_texture_8: texture_2d<f32>;
@group(1) @binding(9)
var terrain_texture_9: texture_2d<f32>;
@group(1) @binding(10)
var terrain_texture_10: texture_2d<f32>;
@group(1) @binding(11)
var terrain_texture_11: texture_2d<f32>;
@group(1) @binding(12)
var terrain_texture_12: texture_2d<f32>;
@group(1) @binding(13)
var terrain_texture_13: texture_2d<f32>;
@group(1) @binding(14)
var terrain_texture_14: texture_2d<f32>;
@group(1) @binding(15)
var terrain_texture_15: texture_2d<f32>;
@group(1) @binding(16)
var terrain_sampler: sampler;


@group(2) @binding(4) var<storage, read> surface_lattice: array<vec4f>;

const LATTICE_BIAS = 32768;

override cached_surface: bool = true;
override trace_wakes: bool = true;

// The four corners for x + 113*y fit in one aligned fetch. Keep the
// procedural result outside the cached strip, including negative map edges.
// Index zero is reserved so even a neutral one-element binding is valid.
fn surface_corners(i: vec2f) -> vec4f {
    let key = dot(i, vec2f(1.0, 113.0));
    if !cached_surface { return procedural_corners(key); }
    let index = u32(i32(key) + LATTICE_BIAS);
    if index != 0u && index < arrayLength(&surface_lattice) {
        return surface_lattice[index];
    }
    return procedural_corners(key);
}

// Written once at device initialization. Ground shading and the meadow
// compute pass share the same read-only binding after that.
@group(0) @binding(1) var<storage, read_write> lattice_out: array<vec4f>;

@compute @workgroup_size(64)
fn prepare_surface_lattice(@builtin(global_invocation_id) id: vec3u) {
    if id.x < arrayLength(&lattice_out) {
        lattice_out[id.x] = procedural_corners(f32(i32(id.x) - LATTICE_BIAS));
    }
}

@vertex
fn vs_main(vertex: TerrainVertex) -> VertexOutput {
    return terrain_vertex(vertex);
}

override terrain_color_floor: f32 = 0.;
// Fixed per pipeline. The mesh partitions only cells whose four corners
// prove that neither a secondary UV nor a side projection can contribute.
override single_top: bool = false;

// Extra tiles store static diffuse, even when the base chunk has been relit.
// Match do_the_dynamic_light at the same corners for the shared scene pulses.
// Keep coverage independent of brightness and reuse the static mesh.
@vertex
fn vs_extra_blend(vertex: TerrainVertex) -> VertexOutput {
    var out = terrain_vertex(vertex);
    if ((u32(camera.position.w) & 4u) == 0u) { return out; }
    var lit = max(vertex.color.rgb, vec3f(terrain_color_floor));
    var mask = surface_mask(vertex.position);
    while (mask != 0u) {
        let i = countTrailingZeros(mask);
        mask &= mask - 1u;
        let source = camera.pulses.lights[i].center_inv_range.xzyw;
        let inner = camera.pulses.inner_radii[i / 4u][i % 4u];
        let delta = source.xyz - vertex.position;
        let dist = length(delta);
        let outer = 1. / source.w;
        if (inner < 0.1 || dist <= 0. || dist >= outer) { continue; }
        let fade = saturate((outer - dist) / max(outer - inner, 0.00001));
        let diffuse = saturate(dot(delta / dist, vertex.normal) * fade);
        lit += (fade + diffuse) * camera.pulses.lights[i].rgb.rgb;
    }
    out.color = vec4f(painted_sun(saturate(lit)), vertex.color.a);
    return out;
}

fn terrain_vertex(vertex: TerrainVertex) -> VertexOutput {
    var out: VertexOutput;
    
    var world_position = vertex.position;
    // Enhanced craters and ruts sink the mesh; Classic keeps retail heights.
    if ((u32(camera.position.w) & 4u) != 0u && relief_enabled()) {
        world_position.y += relief_sink(world_position.xz);
    }
    out.world_position = world_position;
    // The outcrops and scattered rocks are separate terrain and model draws.
    // Interpolate proximity on the terrain mesh, not per fragment at 4K.
    out.coastal_exposure = vec2f(0.0);
    for (var i = 0u; i < 8u; i++) {
        let reef = camera.coastal_rocks[i];
        if (reef.w <= 0.0) { break; }
        let delta = world_position - reef.xyz;
        let range = 1.0 - smoothstep(0.8, 3.1, length(delta.xz) / reef.w);
        let spray = 1.0 - smoothstep(0.0, 10.0, delta.y);
        out.coastal_exposure = max(out.coastal_exposure, range * vec2f(1.0, spray));
    }
    out.clip_position = camera.view_proj * vec4<f32>(world_position, 1.0);
    out.normal = vertex.normal;
    out.tex_coords = vertex.tex_coords;
    out.blend_weights = vertex.blend_weights;
    out.blend_indices = vertex.blend_indices;
    out.blend_tex_coords = vertex.blend_tex_coords;
    out.meadow_edge = vertex.meadow_edge;
    out.surface_cover = vertex.surface_cover;
    out.blend_texture_slot = vertex.blend_texture_slot;
    // C++ HeightMap VB `diffuse` already includes doTheDynamicLight.
    out.color = vec4f(painted_sun(vertex.color.rgb), vertex.color.a);
    // DX8Wrapper sets FOGVERTEXMODE=LINEAR and enables range fog when supported.
    // Compute on vertices so raster interpolation follows that original phase.
    out.fog_factor = 0.0;
    let fog_span = camera.fog_range.y - camera.fog_range.x;
    if (fog_span > 0.0) {
        let fog_distance = distance(camera.position.xyz, world_position);
        out.fog_factor = clamp((fog_distance - camera.fog_range.x) / fog_span, 0.0, 1.0);
    }

    let mode = u32(camera.position.w + 0.5);
    var macro_noise = vec4f(0.0);
    var detail_env = vec4f(0.0, 1.0, 0.0, 0.0);
    if ((mode & 4u) != 0u) {
        let ground = world_position.xz;
        let plane = ground + world_position.y * vec2f(0.53, -0.79);
        let drift = vec2f(
            surface_noise(plane * 0.0107),
            surface_noise(plane.yx * 0.0131 + 41.7),
        );
        let swell_v = surface_noise(ground * 0.0041 + 7.3)
            + 0.5 * surface_noise(ground * 0.0113 - 3.1);
        let warmth = surface_noise(ground * 0.0067 + vec2f(19.2, -4.4));
        macro_noise = vec4f(drift.x, drift.y, swell_v, warmth);
        let var_noise = surface_noise(plane * 0.021 + drift);
        let bend = surface_noise(ground * 0.073);
        let gust = select(
            0.0,
            foliage_gust(foliage_phase(ground) + 1.25 * bend, 0.0),
            (mode & 8u) != 0u,
        );
        detail_env.x = var_noise;
        detail_env.z = bend;
        detail_env.w = gust;
    }
    if ((mode & 4u) != 0u) { detail_env.y = sky_modulation(world_position.xz, mode); }
    out.macro_noise = macro_noise;
    out.detail_env = detail_env;

    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return shade_terrain(in, true);
}

// The draw selects this entry only for chunks whose uploaded fields and
// transient effect masks are empty. Constant folding keeps one material model.
@fragment
fn fs_undisturbed(in: VertexOutput) -> @location(0) vec4<f32> {
    return shade_terrain(in, false);
}

@fragment
fn fs_extra_blend(in: VertexOutput) -> @location(0) vec4<f32> {
    // C++ TerrainTex.cpp uploads ground RGB with opaque A1. The extra blend
    // samples that atlas and takes coverage from the authored vertex alpha.
    return vec4<f32>(shade_terrain(in, true).rgb, in.color.a);
}

fn meadow_motion(ground: vec2f, bend: f32, flow: vec3f) -> vec3f {
    // Break long straight wavefronts into sheltered pockets. Both canopy
    // and geometry use the same world-space phase and response.
    if (u32(camera.position.w) & 8u) == 0u { return vec3f(0.); }
    let phase = foliage_phase(ground) + 1.25 * bend;
    let gust = foliage_gust(phase, 0.);
    return meadow_motion_cached(bend, flow, gust);
}

// Projected turf and raised blades share the same response to wind and wash.
fn meadow_motion_cached(bend: f32, flow: vec3f, gust: f32) -> vec3f {
    if (u32(camera.position.w) & 8u) == 0u { return vec3f(0.); }
    let press = saturate(flow.z);
    let wind = camera.foliage_wind;
    let response = saturate(wind.w * 6.) * (0.83 + 0.47 * bend);
    let sway = 0.38 * wind.z + (0.12 + 0.16 * gust) * response;
    let breeze = sway;
    let drift = wind.xy * breeze * (1. - press)
        + flow.xy * (0.92 / (1. + 0.55 * flow.z));
    return vec3f(drift, breeze);
}

// Long crests of wind crossing open grass, 0 in the lull and 1 on the crest.
// Broken along their length so they never read as parallel stripes. The turf
// and the raised blades share this phase, so light and motion arrive together.
fn wind_crest(ground: vec2f) -> f32 {
    let wind = camera.foliage_wind;
    let axis = select(vec2f(0.86, 0.51), wind.xy, dot(wind.xy, wind.xy) > 0.25);
    let along = dot(ground, axis);
    let across = dot(ground, vec2f(-axis.y, axis.x));
    let bend = surface_noise(ground * 0.0061) * 2.2;
    let front = surface_noise(vec2f(along * 0.024 - camera.time * 0.62 + bend, across * 0.0085));
    let ripple = surface_noise(vec2f(along * 0.083 - camera.time * 1.55, across * 0.031 + bend));
    return smoothstep(0.02, 0.40, front + 0.30 * ripple);
}

// Several maps paint their meadows teal, which grass_cover rejects because
// blue nearly matches green. Red staying well below green tells them apart
// from grey rock and concrete.
fn painted_cover(a: vec3f) -> f32 {
    return smoothstep(0.015, 0.085, a.g - a.r) * smoothstep(-0.055, 0.015, a.g - a.b);
}

// Two clean greens in broad fields under the moving light. Fine texture is
// only hinted at, since the raised blades carry the detail.
fn painted_turf(base: vec3f, world: vec3f, footprint: f32, growth: f32, press: f32) -> vec3f {
    let ground = world.xz;
    let fresh = smoothstep(-0.30, 0.34, 0.75 * growth + 0.7 * surface_noise(ground * 0.0105));
    let hue = mix(vec3f(0.31, 0.50, 0.17), vec3f(0.60, 0.72, 0.24), fresh);
    // Keep a share of the map's own palette: straw stays straw.
    var color = mix(hue, base * 1.12, 0.20);
    let near = 1.0 - smoothstep(0.25, 0.90, footprint);
    if near > 0.0 {
        let tuft = surface_noise(mat2x2f(1.21, -0.10, 0.42, 0.38) * ground);
        color *= 1.0 + near * 0.20 * tuft;
    }
    let crest = wind_crest(ground) * (1.0 - press);
    return color + crest * vec3f(0.115, 0.125, 0.045);
}

// Two crossing, wind-bent fields of grass. The texture stays attached to
// map pixels, but there are no rows of evenly spaced blade sprites.
fn meadow(base: vec3f, world: vec3f, footprint: f32, growth: f32, flow: vec3f, standing: f32, bend: f32, gust: f32) -> vec3f {
    let ground = world.xz;
    let fresh = smoothstep(-0.42, 0.42, growth);
    let tone = mix(vec3f(0.18, 0.54, 0.39), vec3f(0.71, 0.93, 0.35), fresh);
    // Retain the map palette under a continuous canopy. The bright flecks
    // in older ground textures otherwise compete with the raised leaves.
    let turf = base * 0.34 + tone * (0.78 + base.g * 0.26);
    let fade = 1.0 - smoothstep(0.23, 0.81, footprint);
    if fade <= 0.0 { return turf; }
    let p = ground;
    let motion = meadow_motion_cached(bend, flow, gust);
    let drift = motion.xy;
    let breeze = motion.z;
    let press = saturate(flow.z);
    let lean = bend * 1.86;
    // Follow the view ray through the canopy. The same clump narrows
    // towards the tip. Pressure and trampling reduce its projected height.
    let view = camera.position.xyz - world;
    let height = (0.45 + 0.32 * fresh + 0.19 * bend) * standing * (1. - 0.83 * press);
    let ray = view.xz * (height / max(abs(view.y), 0.42 * length(view) + 0.01));
    let mid = p + ray * 0.48;
    // Anchor stems and flower clusters. Let only the top of the short
    // undergrowth bend, proportional to its height and local pressure.
    let tip = p + ray - drift * height * (0.22 + 0.68 * press);
    let grain = mat2x2f(1.68, -0.11, 0.57, 0.46);
    let stem = surface_noise(grain * mid + lean);
    let blade = surface_noise(grain * tip + lean);
    let leaf = smoothstep(0.09, 0.43, blade);
    let occlusion = smoothstep(0.02, 0.43, stem) * (1. - leaf);
    let light = (leaf * 0.31 + stem * 0.17 + bend * 0.12 - 0.035 - occlusion * 0.08)
        * (1. - 0.6 * press) + breeze * (0.018 + 0.065 * leaf);
    let blooms_mask = smoothstep(0.10, 0.34, bend + 0.45 * growth);
    var color = turf + fade * light * vec3f(0.61, 0.71, 0.36);
    if blooms_mask > 0.0 {
        let blooms = surface_noise((mid + p + ray) * 0.695 + 87.1);
        let flower = smoothstep(0.33, 0.46, blooms) * blooms_mask;
        if flower > 0.0 {
            let petal = mix(vec3f(0.59, 0.8, 1.35), vec3f(1.22, 1.18, 0.79), fresh);
            color = mix(color, petal, flower * fade);
        }
    }
    return color;
}

fn grass_cover(a: vec3f) -> f32 {
    let leaf = (a.g - max(a.r, a.b)) / max(0.14, a.g);
    return smoothstep(-0.072, 0.25, leaf) * smoothstep(0.023, 0.12, a.g - a.b);
}

fn shade_terrain(in: VertexOutput, local_effects: bool) -> vec4<f32> {
    let weight_sum = in.blend_weights.x + in.blend_weights.y + in.blend_weights.z + in.blend_weights.w;
    let blend = select(in.blend_weights, vec4<f32>(1.0, 0.0, 0.0, 0.0), weight_sum <= 0.0);
    // Explicit gradients keep sampling valid inside the slot switch
    // (non-uniform control flow).
    let ddx = dpdx(in.tex_coords);
    let ddy = dpdy(in.tex_coords);
    let blend_ddx = dpdx(in.blend_tex_coords);
    let blend_ddy = dpdy(in.blend_tex_coords);
    // Single-material tiles normally use the first weight. Keep that
    // sample out of the loop while retaining the blend's summation order.
    let mode = i32(camera.position.w + 0.5);
    // World anchors and explicit derivatives keep adjacent chunks in phase.
    var footprint = 0.0;
    var variation = 0.0;
    var projection = in.world_position;
    var proj_dx = vec3f(0.0);
    var proj_dy = vec3f(0.0);
    var axes = vec3f(0., 1., 0.);
    var slope = 0.0;
    if ((mode & 4) != 0) {
        let wp_dx = dpdx(in.world_position);
        let wp_dy = dpdy(in.world_position);
        footprint = sqrt(max(dot(wp_dx, wp_dx), dot(wp_dy, wp_dy)));
        // Drift the secondary projection continuously across map tiles.
        // The original UVs still own the class mask, borders and alpha.
        let drift = in.macro_noise.xy;
        projection += vec3f(drift.x, drift.x - drift.y, drift.y) * vec3f(24., 9., 24.);
        // The mix exists to break tiling where texture features still
        // resolve. Past that regime the base sample mips flat on its own and
        // any residual structure the second sample carries only reads as
        // muddy patches, so the mix dissolves with the footprint instead.
        if footprint < 0.85 {
            variation = (0.16 + 0.59 * smoothstep(-0.34, 0.35, in.detail_env.x))
                * (1.0 - smoothstep(0.30, 0.85, footprint));
        }
        if !single_top {
            let n = max(abs(in.normal) - 0.19, vec3f(0.0));
            let w = n*n*n;
            axes = w / max(0.0001, dot(w, vec3f(1.)));
            slope = smoothstep(0.12, 0.58, 1.0 - abs(in.normal.y));
        }
        // Differentiate before diverging on material or cliff orientation.
        proj_dx = dpdx(projection);
        proj_dy = dpdy(projection);
    }
    var final_color = vec4<f32>(0.0);
    var taint_glow = vec3f(0.);
    var mixed_cover = -1.;
    var mottle = 0.;
    if ((mode & 4) != 0) { mottle = surface_noise(in.world_position.xz * 0.33); }
    var dent = vec4f(0.);
    var rot_uv = vec2f(0.);
    var rot_dx = vec2f(0.);
    var rot_dy = vec2f(0.);
    if ((mode & 4) != 0 && variation > 0.001) {
        let rot = mat2x2f(vec2f(0.009, 0.014), vec2f(-0.014, 0.009));
        rot_uv = rot * projection.xz;
        rot_dx = 6.0 * rot * proj_dx.xz;
        rot_dy = 6.0 * rot * proj_dy.xz;
    }
    // Each material's own sample, kept for the Enhanced height blend.
    var layers = array<vec4f, 4>(vec4f(0.0), vec4f(0.0), vec4f(0.0), vec4f(0.0));
    let primary = select(blend.x, 1., single_top);
    if primary > 0.0 {
        let is_blend = !single_top && in.blend_texture_slot == 0u;
        let uv = select(in.tex_coords, in.blend_tex_coords, is_blend);
        let dx = select(ddx, blend_ddx, is_blend);
        let dy = select(ddy, blend_ddy, is_blend);
        layers[0] = ground_sample(in.blend_indices.x, uv, dx, dy, projection, proj_dx, proj_dy, axes, variation, primary, rot_uv, rot_dx, rot_dy);
        final_color = layers[0] * primary;
    }
    if !single_top && any(blend.yzw > vec3<f32>(0.0)) {
        for (var i = 1u; i < 4u; i = i + 1u) {
            let w = blend[i];
            if (w > 0.0) {
                let is_blend = i == in.blend_texture_slot;
                let uv = select(in.tex_coords, in.blend_tex_coords, is_blend);
                let dx = select(ddx, blend_ddx, is_blend);
                let dy = select(ddy, blend_ddy, is_blend);
                layers[i] = ground_sample(in.blend_indices[i], uv, dx, dy, projection, proj_dx, proj_dy, axes, variation, w, rot_uv, rot_dx, rot_dy);
                final_color = final_color + layers[i] * w;
            }
        }
        // Enhanced transitions follow the art: brighter grains (stones,
        // tufts, sand crests) read as higher and break through first.
        if ((mode & 4) != 0) {
            // Classify before blending. Grass grows sparser across the whole
            // authored ramp instead of switching on when blended RGB turns green.
            var cover = vec4f(0.0);
            if blend.x > 0.0 { cover.x = grass_cover(layers[0].rgb); }
            if blend.y > 0.0 { cover.y = grass_cover(layers[1].rgb); }
            if blend.z > 0.0 { cover.z = grass_cover(layers[2].rgb); }
            if blend.w > 0.0 { cover.w = grass_cover(layers[3].rgb); }
            let inv_weight_sum = 1.0 / max(weight_sum, 0.0001);
            mixed_cover = dot(cover, blend) * inv_weight_sum;
            // Fully covered texels often occupy a secondary slot at the
            // far end of a terrain transition. A single layer at weight 1
            // is already its own height blend. Keep its cover classification.
            let single = weight_sum == 1. && any(blend == vec4f(1.)) && all(blend >= vec4f(0.));
            if footprint < 2.4 && !single {
                let variance = max(0., dot(cover * cover, blend) * inv_weight_sum
                                          - mixed_cover * mixed_cover);
                let natural_edge = smoothstep(0.001, 0.055, variance) * (1.0 - slope);
                let linear = final_color;
                // Tufts break through gravel in the same pockets that
                // control the ground grain. Apply traffic once below.
                let bias = natural_edge * (0.42 * mottle + 0.085);
                final_color = height_blend(layers, blend, slope, footprint, cover * bias);
                final_color = mix(final_color, linear, 0.38 * natural_edge);
            }
        }
    }

    // C++ HeightMap.cpp:1889/1980-2001 — doCloud = UseCloudMap && !NIGHT,
    // noise/lightmap = UseLightMap. Packed in camera.position.w as bit0/bit1.
    // Sample smooth low-frequency interpolated value noise rather than raw
    // per-fragment white noise so clouds drift softly and mountains never
    // strobe or shimmer while the camera moves.
    if ((mode & 4) != 0) {
        // Class weights follow the unlit material palette across blended tiles.
        // Modulate contrast, leaving palette, geometry and baked lighting intact.
        let edge = smoothstep(0.01, 0.81, in.meadow_edge.a);
        let a = mix(final_color.rgb, in.meadow_edge.rgb, 0.85 * edge);
        // Same tile classes as contact, traction and scorch. Tint alone
        // cannot tell shadowed snow from concrete or a dune from dry soil.
        let sand = in.surface_cover.x;
        let snow = in.surface_cover.y;
        let hard = saturate(in.surface_cover.z + in.surface_cover.w);
        let earth = saturate(1. - sand - snow - hard);
        let green = smoothstep(0.01, 0.14, a.g - max(a.r, a.b)) * earth;
        let painted = (mode & 128) != 0;
        let ground = in.world_position.xz;
        let fine = 1.0 - smoothstep(0.18, 0.68, footprint);
        let near = 1.0 - smoothstep(0.55, 2.2, footprint);
        var blades = 0.;
        if green * fine > 0. { blades = surface_noise(ground * vec2f(1.55, 0.57) + mottle); }
        // Broken wind rows: correlated along the crest, with no periodic
        // phase to line up over a beach. Fade unresolved crests at distance.
        var ripples = 0.;
        if sand * near * fine > 0. && variation > 0.12 {
            let sand_pos = ground + 0.64 * (projection.xz - ground);
            let wind = vec2f(dot(sand_pos, vec2f(0.06, -0.045)),
                             dot(sand_pos, vec2f(0.31, 0.413)) + mottle * 0.43);
            ripples = surface_noise(wind) * smoothstep(0.12, 0.58, variation);
        }
        var strata = 0.;
        if slope * near > 0. {
            strata = surface_noise(vec2f(dot(projection.xz, vec2f(0.044, 0.037)),
                projection.y * 0.45 + mottle * 0.31));
        }
        let rock = (1.0 - green) * (1.0 - sand) * (1.0 - snow);
        // Pocketed soil in sheltered patches, with exposed sand and snow
        // retaining their highlights. Follow contours across tile boundaries.
        let pocket = surface_noise(projection.xz * vec2f(0.039, 0.052)
            + vec2f(0.024, -0.017) * in.world_position.y + 0.24 * mottle);
        // Open mineral ground drains at once, so random moisture pockets
        // cannot survive on a beach or bare dirt the way they do in turf.
        // Sheltered damp patches stay a vegetated-soil phenomenon; open
        // ground keeps its ripples, mottle and grain instead of stamps.
        let damp = smoothstep(-0.06, 0.36, pocket) * (1.0 - slope) * (1. - hard)
            * (1.0 - snow) * (1.0 - sand) * (0.45 + 0.55 * variation);
        var stone = a * (vec3f(1.) - damp * vec3f(0.14, 0.105, 0.069));
        // Intersect two irregular joint sets in world space. Wider ledges
        // survive a zoom out, while narrow fissures fade before they alias.
        let face = smoothstep(0.035, 0.25, 1.0 - abs(in.normal.y));
        let outcrop = face * rock * near;
        // Single-top cells have normal.y >= 0.97 at every corner, so face is zero.
        if (!single_top && outcrop > 0.001) {
            let p = in.world_position;
            let bedding = dot(p, vec3f(0.013, 0.081, -0.022));
            let along = dot(p, vec3f(0.042, -0.007, 0.029));
            let seams = surface_noise(vec2f(along, bedding) + 0.16 * pocket);
            let fracture = surface_noise(vec2f(p.x * 0.079 - p.z * 0.054,
                bedding * 0.51 + along * 0.46) + 0.21 * seams);
            let joint = min(abs(seams + 0.065 * mottle), abs(fracture) + 0.021);
            let split = 1. - smoothstep(0.0, 0.063, joint);
            let ledge = smoothstep(-0.055, 0.075, seams) - 0.5;
            let block = 0.29 * ledge + 0.27 * fracture - 0.36 * split * fine;
            stone *= 1. + outcrop * block;
        }
        if (in.coastal_exposure.x > 0.0) {
            // Break up the bright stretched cliff texture. Keep the dry sand,
            // vegetation and snow clear of the wet mineral tint.
            let mineral = (1.0 - green) * (1.0 - sand) * (1.0 - 0.75 * snow);
            let band = surface_noise(ground * 0.068 + in.world_position.y * vec2f(0.025, 0.093));
            let value = dot(stone, vec3f(0.21, 0.72, 0.07));
            let dry = vec3f(0.99, 0.94, 0.86) * (0.05 + 0.79 * value + 0.17 * band);
            let wet = saturate(in.coastal_exposure.y * (1.12 + 0.42 * mottle));
            let weathered = dry * mix(vec3f(1.0), vec3f(0.56, 0.65, 0.69), wet);
            stone = mix(stone, weathered, mineral * (0.42 + 0.45 * face) * in.coastal_exposure.x);
        }
        // Broad, slow swells of tone and warmth break the tile repetition
        // the RTS camera sees, without touching the authored texels.
        let swell = in.macro_noise.z;
        let warmth = in.macro_noise.w * (1.0 - snow);
        // Bare dunes need fine contrast, but broad tonal patches look like
        // stains once the camera can no longer resolve individual crests.
        let macro_strength = mix(0.085, 0.024 + 0.018 * fine, sand);
        stone *= (1.0 + macro_strength * swell) * (vec3f(1.0) + vec3f(0.03, 0.004, -0.034) * warmth);
        // Broaden the response into olive turf without painting dirt, snow
        // or neutral concrete. Let low-frequency growth break up tile edges.
        var pigment = mixed_cover;
        if mixed_cover < 0. {
            pigment = grass_cover(a);
        }
        // Anchor both sides of a hard tile transition to the same vertex field.
        let roots = grass_cover(in.meadow_edge.rgb);
        let fringe = 4. * roots * (1. - roots);
        var cover = mix(pigment, roots, max(edge, max(0.71 * roots, 0.90 * fringe)));
        if painted { cover = max(cover, max(painted_cover(a), painted_cover(in.meadow_edge.rgb) * edge)); }
        let breakup = (0.86 * pocket + 0.47 * mottle) * cover * (1.0 - cover);
        var memory = vec4f(0.);
        if local_effects && ground_memory_params.size.x > 0. {
            memory = ground_memory_at(ground);
            // Thrown earth leaves tongues and islands, never a compass circle.
            // Read a burnt area again through a warp that grows with the burn.
            let burnt = max(memory.a, memory.r);
            if burnt > 0.01 {
                let push = vec2f(pocket + 0.6 * surface_noise(ground * 0.11 + 3.),
                                 surface_noise(ground * 0.052 + 61.) + 0.6 * surface_noise(ground * 0.11 + 37.));
                memory = mix(memory, ground_memory_at(ground + 46. * push), smoothstep(0.01, 0.12, burnt));
            }
        }
        let pressed = saturate(max(memory.a, memory.b) + memory.g * 0.33);
        let turf = saturate(cover + breakup - pressed * cover * (1. - cover)) * (1.0 - slope) * earth;
        // Cool shaded growth and straw tips share a broad root zone across
        // adjacent tiles. Keep the luminance of the authored grass.
        let season = smoothstep(-0.38, 0.41, 0.64 * swell + pocket + mottle * 0.24 + memory.g * 0.5);
        let leaf_tone = mix(vec3f(1.09, 0.935, 0.82), vec3f(0.80, 0.975, 0.96), season);
        let value = dot(stone, vec3f(0.25, 0.63, 0.12));
        stone = mix(stone, mix(stone, vec3f(value), 0.17) * leaf_tone, turf);
        let has_relief = local_effects && relief_enabled();
        var worn = 0.;
        if has_relief {
            dent = relief_sample_with_grad(ground);
            worn = smoothstep(0.1, 0.9, dent.y + 0.15 * mottle);
        }
        var contact = 0.;
        if turf > 0.002 {
            contact = foundation_pressure(in.world_position);
            let soil = vec3f(0.92, 0.73, 0.49) * dot(stone, vec3f(0.30, 0.55, 0.15));
            stone = mix(stone, soil, contact * turf * 0.89);
        }
        let standing = turf * (1. - contact) * (1. - saturate(max(worn, memory.b + memory.a)));
        // Only the dry, loose top layer can lift. The base texture, track
        // positions and compressed ridges remain fixed in world space.
        let compression = saturate(max(worn, memory.b));
        // Broader banks than sand, with rounded crests and cooler lee faces.
        // Derive both slopes from the same four corners as the height. Keep
        // the phase independent of tile weights, camera and animation time.
        if snow > 0. {
            let depth = snow * (1. - face) * smoothstep(0.33, 0.76, min(a.r, min(a.g, a.b)));
            if depth > 0.0 {
                let loose = depth * (1. - saturate(compression + memory.a + memory.r + memory.g));
                let drift = vec2f(dot(ground, vec2f(0.017, -0.013)),
                                  dot(ground, vec2f(0.047, 0.061))) + 0.33 * swell;
                let bank = surface_height_gradient(drift);
                let ridge = saturate(0.53 + 0.60 * pocket + 0.54 * bank.x + 0.35 * swell);
                let ice = mix(vec3f(0.71, 0.81, 0.93), vec3f(1.03, 1.04, 1.01), ridge);
                stone = mix(stone, ice, 0.42 * loose);
                let facing = dot(bank.yz, vec2f(0.021, -0.070));
                stone *= 1. + depth * vec3f(-0.012, 0.029, 0.)
                    + loose * near * facing * vec3f(1.15, 1., 0.72);
            }
        }
        let powder = (sand + snow) * near * (1. - slope)
            * (1. - saturate(compression + memory.g + memory.a + memory.r));
        var flow = vec3f(0.);
        if ((mode & 8) != 0 && standing + powder > 0.002) {
            if local_effects && trace_wakes {
                flow = surface_flow(in.world_position, in.world_position, 0.6);
            }
            if powder > 0.002 {
                stone = drifting_grains(stone, ground, flow, powder, snow, mottle, fine);
            }
        }
        if standing > 0.002 {
            let growth = 0.68 * swell + 0.63 * pocket + 0.18 * mottle;
            if painted {
                stone = mix(stone, painted_turf(stone, in.world_position, footprint, growth, saturate(flow.z)), standing);
            } else {
                stone = mix(stone, meadow(stone, in.world_position, footprint, growth, flow, standing, in.detail_env.z, in.detail_env.w), standing);
            }
            if flow.z > 0.002 {
                stone = rotor_laid_turf(stone, in.world_position, standing, footprint, flow);
            }
        }
        let has_memory_val = any(memory != vec4f(0.));
        // Carry fine detail onto vertical faces without stretching the
        // ground plane or introducing a seam where the dominant axis changes.
        var grain = 0.0;
        if fine > 0.0 || has_memory_val || (hard * compression > 0.0) {
            if axes.y < 0.999 {
                if axes.y > 0.0 { grain = surface_noise(ground * 1.6) * axes.y; }
                if axes.x > 0.0 { grain += axes.x * surface_noise(in.world_position.zy * 1.6 + 29.4); }
                if axes.z > 0.0 { grain += axes.z * surface_noise(in.world_position.xy * 1.6 - 13.2); }
            } else {
                grain = surface_noise(ground * 1.6);
            }
        }
        let relief = fine * (grain * (0.06 + 0.10 * rock) + 0.23 * green * blades)
            + near * (0.08 * mottle + 0.058 * sand * ripples * fine + 0.19 * slope * strata);
        // Wind combs loose snow into soft ridges. Reuse the filtered ground
        // detail so the crystals resolve into a broad drift at a distance.
        var crystals = 0.0;
        if snow * fine > 0.0 {
            crystals = snow * fine * (0.033 * smoothstep(0.31, 0.46, grain) - 0.002);
        }
        var glow = vec3f(0.);
        if has_memory_val {
            let open_ground = 1.0 - snow;
            // Turn a second, finer octave against the first: thresholds over a
            // single lattice print its squares on burnt ground.
            let turned = vec2f(dot(ground, vec2f(1.91, 1.34)), dot(ground, vec2f(-1.34, 1.91)));
            grain = 0.62 * grain + 0.58 * fine * surface_noise(turned);
            // Churned turf shows the soil under it; loose grains break up.
            let churn = memory.b * open_ground * (1. - hard);
            let soil = vec3f(0.42, 0.33, 0.24) * (0.55 + 1.1 * dot(stone, vec3f(0.3, 0.55, 0.15)));
            let torn = smoothstep(0.16, 0.86, churn + 0.19 * mottle + 0.11 * grain);
            stone = mix(stone, soil, churn * green * (0.45 + 0.43 * torn));
            stone *= 1.0 + churn * (0.16 * grain - 0.05);
            // Wet ground darkens, most where fine grains hold the water.
            let wet = memory.g * open_ground * (0.7 + 0.3 * sand);
            stone *= mix(vec3f(1.), vec3f(0.6, 0.62, 0.66), wet);
            // Water collects in worn wheel tracks and crater bowls first.
            // Sky reflection grows toward grazing angles as the film fills.
            let basin = saturate(-dent.x * 1.5 + worn * 0.38 + churn * 0.54);
            let fines = saturate(memory.g * churn * (1.24 - 0.52 * grain - 0.39 * mottle));
            stone = mix(stone, soil * vec3f(0.54, 0.47, 0.42), fines * 0.74);
            let film = smoothstep(0.27, 0.86, memory.g + 0.36 * basin - 0.25 * memory.r)
                * open_ground * (1. - slope) * saturate(hard + basin) * saturate(memory.g * 5.);
            if film > 0. {
                let ray = camera.position.xyz - in.world_position;
                let grazing = 1. - saturate(abs(ray.y) / max(length(ray), 0.001));
                let sky = vec3f(0.51, 0.67, 0.78) * (0.85 + 0.15 * pocket);
                stone = mix(stone, sky, film * (0.14 + 0.52 * grazing * grazing));
            }
            // Snow retains meltwater after heat subsides. Disturbance alone
            // packs it down, while sustained thaw exposes the soil in patches.
            if snow > 0.0 {
                let thaw = saturate(memory.g + 0.42 * memory.r);
                let packed = snow * saturate(0.55 * memory.b + thaw);
                let crust = 0.22 * pocket + 0.13 * mottle + 0.09 * grain * fine;
                let bare = snow * smoothstep(0.43, 0.93, thaw * (1.0 + crust))
                    * saturate(memory.b + memory.a + memory.r);
                stone *= mix(vec3f(1.), vec3f(0.64, 0.73, 0.82), packed);
                stone = mix(stone, soil * 0.76, bare);
            }
            // Char follows the blast but breaks up at its rim.
            if memory.a > 0.0 {
                let soot = smoothstep(0.08, 0.55, memory.a + 0.3 * mottle + 0.12 * grain) * memory.a;
                stone = mix(stone, stone * vec3f(0.2, 0.19, 0.18), 0.85 * soot);
                // Dry ash gathers on cool burned surfaces and washes out in rain.
                let ash = smoothstep(0.02, 0.42, grain * 0.68 + mottle + 0.45 * pocket)
                    * soot * (1. - saturate(memory.r + memory.g)) * (1. - hard);
                stone = mix(stone, vec3f(0.32, 0.31, 0.295) * (0.68 + stone.g), ash * 0.46);
                // Fresh heat smoulders in the cracks of charred ground.
                if memory.r > 0.55 {
                    let embers = smoothstep(0.55, 1.0, memory.r) * smoothstep(0.1, 0.6, grain + 0.4 * mottle);
                    glow = vec3f(1.0, 0.34, 0.07) * 0.3 * embers * soot;
                }
            }
        }
        if worn > 0. {
            // Worn lanes rub the turf down to packed soil along the ruts.
            let packed = vec3f(0.40, 0.33, 0.25) * (0.6 + dot(stone, vec3f(0.3, 0.55, 0.15)));
            stone = mix(stone, packed, worn * (0.55 * green + 0.2 * earth));
            // Long-lived ruts persist after the short disturbance has faded.
            let extra = max(0., worn - memory.b);
            stone *= vec3f(1.) - extra * snow * vec3f(0.20, 0.15, 0.10);
        }
        if compression > 0. {
            stone *= 1. - sand * compression * (0.14 + 0.04 * mottle);
            // Concrete only picks up a faint scuff. It never exposes brown soil.
            stone *= 1. - hard * compression * (0.035 + 0.025 * grain);
        }
        if local_effects && ground_memory_params.light.w > 0. {
            let taint = ground_taint_at(taint_drift(ground));
            if max(taint.x, taint.y) > 0.004 {
                let stained = contaminate(stone, ground, taint, footprint);
                stone = stained.albedo;
                taint_glow = stained.glow;
            }
        }
        final_color = vec4f(stone * (1.0 + (relief + crystals) * (1. - 0.72 * compression * (sand + snow))) + glow, final_color.a);
    }
    var sky = in.detail_env.y;
    if ((mode & 4) == 0) { sky = sky_modulation(in.world_position.xz, u32(mode)); }
    final_color = vec4f(final_color.rgb * sky, final_color.a);

    // Modulate by baked vb.diffuse (doTheDynamicLight). Do not fake-N·L again.
    var lit_color = vec4<f32>(final_color.rgb * in.color.rgb, final_color.a * in.color.a);
    // Vertex lights already supply broad illumination. Resolve the local
    // bounce inside each pulse here, including flashes smaller than one tile.
    if (local_effects && (mode & 4) != 0) {
        lit_color = vec4f(ground_light(in.world_position, in.normal, final_color.rgb, lit_color.rgb), lit_color.a);
    }
    if (local_effects && (mode & 4) != 0 && relief_enabled()) {
        lit_color = vec4f(lit_color.rgb * relief_shade(in.normal, footprint, dent), lit_color.a);
    }
    if ((mode & 16) != 0) {
        // Cool the dim slopes without shifting warm pools of local light.
        let moon = saturate(dot(in.normal, vec3f(-0.48, 0.80, 0.36)));
        let dark = 1.0 - smoothstep(0.35, 0.95, max(in.color.r, in.color.g));
        let fill = vec3f(-0.035, 0.045, 0.13) * (0.45 + moon) * dark;
        lit_color = vec4f(lit_color.rgb * (1.0 + fill), lit_color.a);
    }
    lit_color = vec4f(lit_color.rgb + taint_glow * lit_color.a, lit_color.a);
    // SceneClass defaults FogEnabled=false. The receiving visual admits a
    // nonzero range explicitly; a color alone never enables terrain fog.
    // DX8 linear range fog: original color weight=(end-distance)/(end-start).
    let fog_span = camera.fog_range.y - camera.fog_range.x;
    if (fog_span > 0.0) {
        let fog_factor = in.fog_factor;
        lit_color = vec4<f32>(mix(lit_color.rgb, camera.fog_color.rgb, fog_factor), lit_color.a);
    }
    if ((mode & 4) != 0 && fog_span <= 0.0) {
        let haze_delta = camera.position.xyz - in.world_position;
        let haze_dist_sq = dot(haze_delta, haze_delta);
        if haze_dist_sq > 129600.0 {
            let haze = 0.125 * smoothstep(360.0, 940.0, sqrt(haze_dist_sq));
            let daylight = in.color.rgb * vec3f(0.38, 0.46, 0.57);
            let sky = select(daylight, mix(daylight, vec3f(0.11, 0.16, 0.24), 0.56), (mode & 16) != 0);
            lit_color = vec4f(mix(lit_color.rgb, sky, haze), lit_color.a);
        }
    }
    if !local_effects { return lit_color; }
    return apply_placement(lit_color, in.world_position.xz);
}

// Gusts carry fine grains over fixed ridges. A bounded local phase
// offset lets a passing wake die away without dragging the whole pattern.
fn drifting_grains(base: vec3f, p: vec2f, flow: vec3f, loose: f32,
                   snow: f32, mottle: f32, fine: f32) -> vec3f {
    let wind = camera.foliage_wind;
    let gust = foliage_gust(foliage_phase(p), 0.);
    let breeze = wind.xy * (wind.z + wind.w * 0.52 * gust);
    let force = saturate(length(flow.xy) + flow.z);
    let lift = loose * smoothstep(0.045, 0.42, length(breeze) + force);
    if lift < 0.002 { return base; }
    let drift = p - wind.xy * camera.time * (2.1 * saturate(wind.w * 6.))
        - flow.xy * (1.6 + 0.6 * sin(camera.time * 3.1 + mottle));
    let veil = surface_noise(drift * 0.35 + 0.32 * mottle);
    let flecks = smoothstep(0.16, 0.47, veil + 0.22 * mottle) * fine;
    let tint = mix(vec3f(1., 0.81, 0.51), vec3f(0.84, 0.94, 1.), snow);
    return base * (1. + lift * 0.12 * veil)
         + tint * lift * (0.065 * flecks + 0.026 * force);
}

// Enhanced rotor downwash lays standing turf flat under the disc. Blades
// combed outward along the flow show their pale undersides as a sheen, and
// gust rings run out from the rotor axis across it. Loose grains use the same flow above.
// camera.time is simulation time, so the rings keep their speed at any
// display rate.
fn rotor_laid_turf(stone: vec3f, p: vec3f, turf: f32, footprint: f32, flow: vec3f) -> vec3f {
    if (turf <= 0.002) { return stone; }
    let press = saturate(flow.z * 1.5) * turf;
    if (press <= 0.002) { return stone; }
    // One disc reports its normalized offset from the axis as xy / (3 z).
    let reach = length(flow.xy) / max(3.0 * flow.z, 1e-4);
    let out = flow.xy / max(length(flow.xy), 1e-4);
    let along = dot(p.xz, out);
    let across = dot(p.xz, vec2f(-out.y, out.x));
    let comb = surface_noise(vec2f(along * 0.3, across * 2.4));
    let ring = sin(reach * 19.0 - camera.time * 8.5 + 0.9 * comb);
    let fine = 1.0 - smoothstep(0.3, 1.2, footprint);
    let sheen = saturate(0.55 + 0.3 * ring + 0.25 * comb * fine);
    let pale = stone * vec3f(1.10, 1.14, 0.93) + vec3f(0.035, 0.04, 0.012);
    // Flattened turf reads paler overall, the trough behind each gust darker.
    return mix(stone, pale, press * sheen) * (1.0 - 0.07 * press * (1.0 - sheen));
}

// Height-aware blend of up to four materials. Luminance stands in for
// height so the transition follows texture features instead of the linear
// ramp; slopes sharpen it, and it relaxes to the linear blend where the
// features are no longer resolved. The total weight (coverage) is kept.
fn height_blend(layers: array<vec4f, 4>, w: vec4f, slope: f32, footprint: f32, bias: vec4f) -> vec4f {
    let luma = vec3f(0.299, 0.587, 0.114);
    let lum = vec4f(dot(layers[0].rgb, luma), dot(layers[1].rgb, luma),
                    dot(layers[2].rgb, luma), dot(layers[3].rgb, luma));
    let total = w.x + w.y + w.z + w.w;
    let h = select(vec4f(-1.0e3), w + (0.55 * lum + bias) * saturate(4. * w), w > vec4f(0.0));
    let top = max(max(h.x, h.y), max(h.z, h.w));
    let band = mix(0.2, 0.1, slope);
    var hw = max(h - vec4f(top - band), vec4f(0.0));
    hw = hw * (total / max(hw.x + hw.y + hw.z + hw.w, 1.0e-5));
    let sharp = 0.85 * (1.0 - smoothstep(0.6, 2.4, footprint));
    let bw = mix(w, hw, sharp);
    return layers[0] * bw.x + layers[1] * bw.y + layers[2] * bw.z + layers[3] * bw.w;
}

// UseCloudMap and UseLightMap have independent phases.
fn sky_modulation(p: vec2f, mode: u32) -> f32 {
    var light = 1.;
    if ((mode & 1u) != 0u) {
        light = 0.80 + 0.20 * smooth_fbm(p * 0.004 + camera.time * vec2f(-0.025, -0.035));
    }
    if ((mode & 2u) != 0u) {
        light *= 0.90 + 0.10 * smooth_value_noise(p * 0.015 + vec2f(17., 9.));
    }
    return light;
}

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn smooth_value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn smooth_fbm(p: vec2<f32>) -> f32 {
    let n0 = smooth_value_noise(p);
    let n1 = smooth_value_noise(p * 2.03 + vec2<f32>(31.4, 17.8));
    return n0 * 0.65 + n1 * 0.35;
}

fn sample_slot(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> vec4<f32> {
    // The chunk assigned this entire opaque span to the same material.
    if single_top {
        return textureSampleGrad(terrain_texture_0, terrain_sampler, uv, ddx, ddy);
    }
    switch slot {
        case 1u: { return textureSampleGrad(terrain_texture_1, terrain_sampler, uv, ddx, ddy); }
        case 2u: { return textureSampleGrad(terrain_texture_2, terrain_sampler, uv, ddx, ddy); }
        case 3u: { return textureSampleGrad(terrain_texture_3, terrain_sampler, uv, ddx, ddy); }
        case 4u: { return textureSampleGrad(terrain_texture_4, terrain_sampler, uv, ddx, ddy); }
        case 5u: { return textureSampleGrad(terrain_texture_5, terrain_sampler, uv, ddx, ddy); }
        case 6u: { return textureSampleGrad(terrain_texture_6, terrain_sampler, uv, ddx, ddy); }
        case 7u: { return textureSampleGrad(terrain_texture_7, terrain_sampler, uv, ddx, ddy); }
        case 8u: { return textureSampleGrad(terrain_texture_8, terrain_sampler, uv, ddx, ddy); }
        case 9u: { return textureSampleGrad(terrain_texture_9, terrain_sampler, uv, ddx, ddy); }
        case 10u: { return textureSampleGrad(terrain_texture_10, terrain_sampler, uv, ddx, ddy); }
        case 11u: { return textureSampleGrad(terrain_texture_11, terrain_sampler, uv, ddx, ddy); }
        case 12u: { return textureSampleGrad(terrain_texture_12, terrain_sampler, uv, ddx, ddy); }
        case 13u: { return textureSampleGrad(terrain_texture_13, terrain_sampler, uv, ddx, ddy); }
        case 14u: { return textureSampleGrad(terrain_texture_14, terrain_sampler, uv, ddx, ddy); }
        case 15u: { return textureSampleGrad(terrain_texture_15, terrain_sampler, uv, ddx, ddy); }
        default: { return textureSampleGrad(terrain_texture_0, terrain_sampler, uv, ddx, ddy); }
    }
}

// Retain authored top UVs. Rotate a second sample across broad patches,
// projecting the same material down the sides of cliffs at a stable scale.
fn ground_sample(slot: u32, uv: vec2f, dx: vec2f, dy: vec2f, p: vec3f,
                 wx: vec3f, wy: vec3f, axes: vec3f, variation: f32, layer_weight: f32,
                 rot_uv: vec2f, rot_dx: vec2f, rot_dy: vec2f) -> vec4f {
    let base = sample_slot(slot, uv, dx, dy);
    let do_sides = axes.x + axes.z > 0.001;
    var top = base.rgb;
    if (variation * layer_weight >= 0.015 && (!do_sides || axes.y > 0.0)) {
        let second = sample_slot(slot, rot_uv, rot_dx, rot_dy);
        top = mix(top, second.rgb, variation);
    }
    var rgb = top;
    if (do_sides) {
        rgb = top * axes.y;
        if (axes.x > 0.0) {
            let side = sample_slot(slot, p.zy * 0.019, wx.zy * 0.019, wy.zy * 0.019);
            rgb += side.rgb * axes.x;
        }
        if (axes.z > 0.0) {
            let front = sample_slot(slot, p.xy * 0.019, wx.xy * 0.019, wy.xy * 0.019);
            rgb += front.rgb * axes.z;
        }
    }
    return vec4f(rgb, base.a);
}

// Same ground contact for distant turf and individual blades. Static hulls
// are indexed independently of the camera and the moving wake budget.
@group(2) @binding(3) var<storage, read> foundations: array<u32>;

fn foundation_pressure(p: vec3f) -> f32 {
    if arrayLength(&foundations) == 1u { return 0.; }
    let cell = vec2u(vec2i(floor(p.xz / 64.))) & vec2u(31u);
    let bucket = cell.y * 32u + cell.x;
    let end = foundations[bucket + 1u];
    var nearest = 7.;
    for (var i = foundations[bucket]; i < end; i += 8u) {
        let center = bitcast<vec3f>(vec3u(foundations[i], foundations[i+1u], foundations[i+2u]));
        let delta = p - center;
        if abs(delta.y) > bitcast<f32>(foundations[i+3u]) + 1.5 { continue; }
        let axis = bitcast<vec2f>(vec2u(foundations[i+4u], foundations[i+5u]));
        let half_size = bitcast<vec2f>(vec2u(foundations[i+6u], foundations[i+7u]));
        let local = vec2f(dot(delta.xz, axis), dot(delta.xz, vec2f(-axis.y, axis.x)));
        let outside = max(abs(local) - half_size, vec2f(0.));
        nearest = min(nearest, select(length(outside), length(delta.xz) - half_size.x, half_size.y < 0.));
        if nearest <= 0.65 { return 1.; }
    }
    if nearest >= 7. { return 0.; }
    return 1. - smoothstep(0.65, 5.7 + 2.6 * surface_noise(p.xz * 0.43), nearest);
}
