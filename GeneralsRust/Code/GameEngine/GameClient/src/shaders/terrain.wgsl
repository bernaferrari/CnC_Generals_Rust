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
    @invariant @builtin(position) clip_position: vec4<f32>,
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
// Fixed per pipeline. The mesh partitions cells whose four corners prove
// that no side projection can contribute.
override single_top: bool = false;

fn terrain_vertex(vertex: TerrainVertex) -> VertexOutput {
    var out: VertexOutput;
    
    let world_position = ground_vertex(vertex.position);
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
    detail_env.y = sky_modulation(world_position.xz, mode);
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
    let blows = dot(wind.xy, wind.xy) > 0.25 && (u32(camera.position.w) & 8u) != 0u;
    let axis = select(vec2f(0.86, 0.51), wind.xy, blows);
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

// The ground and the standing blades grow in the same patches. Bend the
// smaller clumps around broad swathes without moving roots as the wind turns.
struct TurfPatch {
    field: f32,
    clump: f32,
    lean: vec2f,
}

fn turf_patch(p: vec2f) -> TurfPatch {
    let field = surface_noise(mat2x2f(0.011, -0.007, 0.007, 0.011) * p + 7.3);
    let turn = mat2x2f(0.8, 0.6, -0.6, 0.8);
    let tuft = surface_height_gradient(turn * (p * 0.123) + field * vec2f(2.3, -1.7));
    // Leaves spread away from the crown of each tuft.
    return TurfPatch(field, tuft.x, -(transpose(turn) * tuft.yz));
}

fn painted_turf(base: vec3f, growth: f32, growth_patch: TurfPatch, crest: f32) -> vec3f {
    let fresh = smoothstep(-0.40, 0.42, 0.52 * growth + 0.73 * growth_patch.field + 0.38 * growth_patch.clump);
    let hue = mix(vec3f(0.32, 0.44, 0.22), vec3f(0.53, 0.60, 0.30), fresh);
    // Preserve the field's own value and hue. Narrow highlights leave
    // contrast for infantry silhouettes and house colours.
    let value = dot(base, vec3f(0.25, 0.63, 0.12));
    let color = mix(mix(base, vec3f(value), 0.12), hue, 0.32);
    return color + crest * vec3f(0.055, 0.060, 0.024);
}

// Cross two different grains, letting the local growth decide which shows
// through. Offsets are bounded, so far corners of the map stay as sharp.
fn turf_grain(p: vec2f, growth_patch: TurfPatch, mottle: f32) -> f32 {
    let warp = vec2f(growth_patch.clump, mottle) + growth_patch.lean * 0.38;
    let a = surface_noise(mat2x2f(1.21, -0.18, 0.52, 0.42) * p + warp);
    let b = surface_noise(mat2x2f(0.82, 0.41, -0.91, 0.37) * p - warp.yx);
    return mix(a, b, smoothstep(-0.36, 0.36, growth_patch.clump + 0.5 * growth_patch.field));
}

fn shade_terrain(in: VertexOutput, local_effects: bool) -> vec4<f32> {
    let mode = i32(camera.position.w + 0.5);
    // World anchors and explicit derivatives keep adjacent chunks in phase.
    var footprint = 0.0;
    var variation = 0.0;
    var projection = in.world_position;
    var proj_dx = vec3f(0.0);
    var proj_dy = vec3f(0.0);
    var axes = vec3f(0., 1., 0.);
    var slope = 0.0;
    let wp_dx = dpdx(in.world_position);
    let wp_dy = dpdy(in.world_position);
    footprint = sqrt(max(dot(wp_dx, wp_dx), dot(wp_dy, wp_dy)));
    // Drift the secondary projection continuously across map tiles.
    // The original UVs still own the class mask, borders and alpha.
    let drift = in.macro_noise.xy;
    projection += vec3f(drift.x, drift.x - drift.y, drift.y) * vec3f(24., 9., 24.);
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
    var final_color = vec4<f32>(0.0);
    var taint_glow = vec3f(0.);
    let mottle = surface_noise(in.world_position.xz * 0.33);
    var dent = vec4f(0.);
    let mixed = quilt_at(in.world_position, proj_dx, proj_dy, axes, footprint);
    final_color = vec4f(mixed.albedo, 1.);

    // C++ HeightMap.cpp:1889/1980-2001 — doCloud = UseCloudMap && !NIGHT,
    // noise/lightmap = UseLightMap. Packed in camera.position.w as bit0/bit1.
    // Sample smooth low-frequency interpolated value noise rather than raw
    // per-fragment white noise so clouds drift softly and mountains never
    // strobe or shimmer while the camera moves.
    // Class weights follow the unlit material palette across blended tiles.
    // Modulate contrast, leaving palette, geometry and baked lighting intact.
    let a = final_color.rgb;
    // Same tile classes as contact, traction and scorch. Tint alone
    // cannot tell shadowed snow from concrete or a dune from dry soil.
    let sand = mixed.kind.x;
    let snow = mixed.kind.y;
    let hard = saturate(mixed.kind.z + mixed.kind.w);
    let earth = saturate(1. - sand - snow - hard);
    let green = smoothstep(0.01, 0.14, a.g - max(a.r, a.b)) * earth;
    let ground = in.world_position.xz;
    let fine = 1.0 - smoothstep(0.18, 0.68, footprint);
    let near = 1.0 - smoothstep(0.55, 2.2, footprint);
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
    // Cliffs are cut in stone, not wallpapered: beds of uneven height, each
    // broken into blocks of its own, lit along their upper lips.
    let face = smoothstep(0.035, 0.25, 1.0 - abs(in.normal.y));
    let outcrop = face * rock * (1. - smoothstep(1.4, 4.5, footprint));
    // Single-top cells have normal.y >= 0.97 at every corner, so face is zero.
    if (!single_top && outcrop > 0.001) {
        let p = in.world_position;
        let sides = axes.x + axes.z;
        var cut = vec3f(0.);
        if axes.x > 0.02 { cut += axes.x * cliff_cut(vec2f(p.z, p.y + 0.10 * p.x), footprint); }
        if axes.z > 0.02 { cut += axes.z * cliff_cut(vec2f(p.x + 41., p.y - 0.07 * p.z), footprint); }
        cut /= max(sides, 0.02);
        let level = dot(stone, vec3f(0.25, 0.63, 0.12));
        // Keep the hue of this map's rock, drop the smear of its photograph.
        let hue = mix(vec3f(1.04, 1., 0.93), stone / max(level, 0.05), 0.42);
        let body = hue * (0.17 + 0.62 * level) * (1. + 0.42 * cut.x);
        let hewn = body * (1. + 0.62 * cut.y) * (1. - 0.72 * cut.z);
        stone = mix(stone, hewn, outcrop * 0.85 * smoothstep(0.02, 0.22, sides));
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
    let cover = max(mixed.grass, painted_cover(a));
    let breakup = (0.86 * pocket + 0.47 * mottle) * cover * (1.0 - cover);
    var danger = vec2f(-60.);
    if local_effects && ground_memory_params.light.w > 0. { danger = danger_at(ground); }
    let dead = danger.x > DEAD_DEPTH;
    var memory = vec4f(0.);
    if local_effects && ground_memory_params.size.x > 0. {
        memory = ground_memory_at(ground);
        // Thrown earth leaves tongues and islands, never a compass circle.
        // Read a burnt area again through a warp that grows with the burn.
        let burnt = max(memory.a, memory.r);
        if burnt > 0.01 && !dead {
            let push = vec2f(pocket, surface_noise(ground * 0.052 + 61.)) + 0.55 * surface_noise(ground * 0.11 + 3.);
            memory = mix(memory, ground_memory_at(ground + 46. * push), smoothstep(0.01, 0.12, burnt));
        }
    }
    let pressed = saturate(max(memory.a, memory.b) + memory.g * 0.33);
    let turf = select(saturate(cover + breakup - pressed * cover * (1. - cover)) * (1.0 - slope) * earth, 0., dead);
    // Cool shaded growth and straw tips share a broad root zone across
    // adjacent tiles. Keep the luminance of the authored grass.
    let season = smoothstep(-0.38, 0.41, 0.64 * swell + pocket + mottle * 0.24 + memory.g * 0.5);
    let leaf_tone = mix(vec3f(1.09, 0.935, 0.82), vec3f(0.80, 0.975, 0.96), season);
    let value = dot(stone, vec3f(0.25, 0.63, 0.12));
    stone = mix(stone, mix(stone, vec3f(value), 0.17) * leaf_tone, turf);
    let has_relief = local_effects && relief_enabled();
    var worn = 0.;
    if has_relief {
        dent = relief_smooth(ground);
        // No blast draws a circle. Bend its outline with the ground's own
        // detail, and leave worn tracks exactly where they were driven.
        let dug = smoothstep(0.03, 0.4, abs(dent.x + dent.y)) * (1. - saturate(2. * dent.y));
        if dug > 0. {
            dent = relief_smooth(ground + dug * (4.5 * vec2f(pocket, -pocket) + 2.0 * vec2f(mottle, mottle)));
        }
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
    if snow > 0. && !dead {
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
    let powder = select(1., 0., dead) * (sand + snow) * near * (1. - slope)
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
        let growth_patch = turf_patch(ground);
        let crest = wind_crest(ground) * (1. - saturate(flow.z));
        var grass = painted_turf(stone, growth, growth_patch, crest);
        let grain = 1. - smoothstep(0.13, 0.48, footprint);
        if grain > 0. { grass *= 1. + 0.16 * grain * turf_grain(ground, growth_patch, mottle); }
        stone = mix(stone, grass, standing);
        if flow.z > 0.002 {
            stone = rotor_laid_turf(stone, in.world_position, standing, footprint, flow);
        }
    }
    // Ash hides every other mark, but not ground that still glows.
    let has_memory_val = any(memory != vec4f(0.)) && (!dead || memory.r > 0.5);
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
    // Stones lie where nothing grows, in drifts between bare patches.
    let bare = (1. - green) * (1. - turf) * (1. - hard) * (1. - 0.85 * snow) * (1. - slope) * near;
    if bare > 0.05 && !dead && in.coastal_exposure.y < 0.4 {
        let drift = smoothstep(-0.05, 0.42, pocket + 0.5 * mottle);
        let share = bare * (0.02 + 0.20 * drift) * mix(1., 0.6, sand);
        let sun = ground_memory_params.light.xz;
        let big = pebbles(ground * 0.13 + 5., sun, share * 0.4, footprint * 0.13);
        let small = pebbles(ground * 0.34, sun, share * 1.3, footprint * 0.34);
        let pick = select(small, big, big.x > 0.);
        let level = dot(stone, vec3f(0.25, 0.63, 0.12));
        stone *= 1. - 0.36 * max(big.z, small.z) * near;
        stone = mix(stone, mix(vec3f(level), stone, 0.5) * pick.y * vec3f(0.98, 0.95, 0.92), pick.x * 0.9 * near);
    }
    let relief = fine * grain * (0.06 + 0.10 * rock)
        + near * (0.08 * mottle + 0.058 * sand * ripples * fine + 0.10 * slope * strata);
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
            stone = mix(stone, stone * vec3f(0.2, 0.19, 0.18), (0.85 - 0.30 * max(sand, rock)) * soot);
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
    // A blast opens the ground: fresh earth in the bowl, pale crumbs on the rim.
    let level_change = dent.x + dent.y;
    if abs(level_change) > 0.05 && hard < 1. {
        let open = smoothstep(0.35, 1.7, -level_change + 0.35 * mottle) * (1. - hard);
        let thrown = smoothstep(0.08, 0.5, level_change + 0.12 * mottle + 0.1 * grain) * (1. - hard);
        let tone = dot(stone, vec3f(0.3, 0.55, 0.15));
        let earth_tone = mix(vec3f(0.62, 0.47, 0.33), vec3f(0.95, 0.76, 0.55), sand) * (0.10 + 0.72 * tone);
        stone = mix(stone, earth_tone * (1. + 0.16 * mottle + 0.12 * grain), 0.62 * open);
        stone = mix(stone, earth_tone * (1.28 + 0.30 * grain), 0.55 * thrown * (1. - 0.6 * snow));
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
        let stained = contaminate(stone, dot(a, vec3f(0.30, 0.56, 0.14)), ground, danger, footprint);
        stone = stained.albedo;
        taint_glow = stained.glow;
    }
    final_color = vec4f(stone * (1.0 + (relief + crystals) * (1. - 0.72 * compression * (sand + snow))) + glow, final_color.a);
    final_color = vec4f(final_color.rgb * in.detail_env.y, final_color.a);

    // Modulate by baked vb.diffuse (doTheDynamicLight). Do not fake-N·L again.
    var lit_color = vec4<f32>(final_color.rgb * in.color.rgb, final_color.a * in.color.a);
    // Vertex lights already supply broad illumination. Resolve the local
    // bounce inside each pulse here, including flashes smaller than one tile.
    if local_effects {
        lit_color = vec4f(ground_light(in.world_position, in.normal, final_color.rgb, lit_color.rgb), lit_color.a);
    }
    if (local_effects && relief_enabled()) {
        lit_color = vec4f(lit_color.rgb * relief_shade(ground, in.normal, footprint, dent), lit_color.a);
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
    if (fog_span <= 0.0) {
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

// A cliff face at (along, up). x: tone of this block, y: light on its lips
// and slopes, z: depth of the crack at its edge.
fn cliff_cut(at: vec2f, footprint: f32) -> vec3f {
    let sway = surface_noise(at * vec2f(0.023, 0.031));
    let rough = surface_noise(at * vec2f(0.13, 0.19) + 7.);
    let fine = surface_noise(at * vec2f(0.41, 0.55) + 31.) * (1. - smoothstep(0.35, 1.3, footprint));
    // Faults come first. Each slab between two of them has slipped, so no bed
    // runs on across the whole face.
    let across = at.x * 0.034 + 0.9 * sway + 0.24 * rough + 0.012 * at.y;
    let slab = floor(across);
    let u = across - slab;
    let own = surface_corners(vec2f(slab, 11.));
    // Beds dip one way in this slab and are thick or thin by turns.
    let bed = at.y * (0.05 + 0.055 * own.x) + own.y * 9. + (own.z - 0.5) * 1.3 * u + 0.55 * sway + 0.30 * rough + 0.10 * fine;
    let row = floor(bed);
    let v = bed - row;
    let block = surface_corners(vec2f(slab * 3. + 5., row + 57.));
    let fade = 1. - smoothstep(0.7, 2.6, footprint);
    // Weather has closed most joints. The rest open and die out again.
    let worn = smoothstep(-0.12, 0.34, surface_noise(at * 0.057 + 19.) + 0.5 * fine);
    let gap = 0.035 + 0.03 * footprint + 0.05 * abs(fine);
    let under = (1. - smoothstep(0., gap * 2.6, v)) * (0.25 + 0.75 * worn);
    let side = (1. - smoothstep(0., gap * 0.9, min(u, 1. - u))) * worn;
    // A bed juts out: its brow takes the light, its foot lies in shade.
    let jut = 0.35 + 0.65 * block.w;
    let brow = (smoothstep(0.35, 0.92, v) - 1.1 * (1. - smoothstep(0.05, 0.42, v))) * jut;
    let tilt = (own.w - 0.5) * 1.1 + (u - 0.5) * (own.x - 0.5) * 1.3;
    return vec3f((block.x - 0.5) * 0.55 + 0.8 * rough + 0.45 * sway,
        0.5 * brow + 0.55 * tilt + 0.9 * fine, max(under, side) * fade * 0.85);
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
