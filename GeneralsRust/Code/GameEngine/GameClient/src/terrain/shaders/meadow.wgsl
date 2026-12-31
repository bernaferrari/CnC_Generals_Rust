// Standing grass. A compute pass grows curved blades wherever the ground map
// shows turf, only inside the view, into one shared buffer. They are solid
// and write depth, so wheels, boots and wrecks sit in them instead of on them.
//
// Nothing here is animated on its own. Every blade reads the same wind, wash,
// ruts, burns, poison and firelight as the ground it stands on.
const BLADES_PER_PATCH: u32 = 64u;

struct Blade {
    // Foot of the blade, then how high its tip stands.
    root: vec4f,
    // Where the tip hangs over the ground, then half the width as a vector.
    shape: vec4f,
    low: u32,
    high: u32,
    glow: u32,
    spare: u32,
}

struct PatchCorner { p: vec3f, tint: u32 }
@group(3) @binding(0) var<storage, read> corners: array<PatchCorner>;
@group(3) @binding(1) var<storage, read_write> blades: array<Blade>;
// One reusable page of candidates follows the indirect draw arguments.
// Keep both in one binding to stay within eight compute storage buffers.
struct PatchGrowth {
    live: vec2u,
    start: u32,
    candidates: array<Blade, 64>,
}
struct Stand {
    draw: vec4u,
    patches: array<PatchGrowth>,
}
@group(3) @binding(2) var<storage, read_write> stand: Stand;
var<workgroup> live_blades: array<atomic<u32>, 2>;

fn meadow_hash(p: vec2f, n: u32) -> vec3u {
    // Quarter units keep the seed exact however the chunk was built.
    var v = vec3u(bitcast<vec2u>(vec2i(round(p * 4.))), n) * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v ^= v >> vec3u(16u);
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return v;
}

// What the quilt shows at one point: its colour without the fine grain, and
// how much of it is turf. Follows the same wandering borders as `quilt_at`.
fn meadow_ground(p: vec2f) -> vec4f {
    let inv = bitcast<f32>(quilt[3]);
    var g = p * inv + bitcast<f32>(quilt[2]);
    let original = quilt_word(vec2i(floor(g + 0.5)));
    if (original & 128u) != 0u { return meadow_material(original & 63u, p); }
    let base = vec2i(floor(g));
    let t = g - floor(g);
    let loose = mix(mix(quilt_corner(base).w, quilt_corner(base + vec2i(1, 0)).w, t.x),
                    mix(quilt_corner(base + vec2i(0, 1)).w, quilt_corner(base + vec2i(1, 1)).w, t.x), t.y);
    g += loose * (2.6 * vec2f(surface_noise(p * 0.031 + 11.7), surface_noise(p * 0.031 - 47.3))
        + 0.85 * vec2f(surface_noise(p * 0.105 + 5.1), surface_noise(p * 0.105 + 83.9)));
    let c = floor(g + 0.5);
    let f = g - c;
    let near = quilt_corner(vec2i(c));
    let side = quilt_corner(vec2i(c + vec2f(select(-1., 1., f.x > 0.), 0.)));
    let up = quilt_corner(vec2i(c + vec2f(0., select(-1., 1., f.y > 0.))));
    let w = vec3f(1. - 0.5 * (abs(f.x) + abs(f.y)), 0.5 * abs(f.x), 0.5 * abs(f.y));
    var out = vec4f(0.);
    for (var i = 0; i < 3; i++) {
        let corner = select(select(up, side, i == 1), near, i == 0);
        let share = w[i];
        out += share * (1. - corner.z) * meadow_material(u32(corner.x), p);
        if corner.z > 0.01 { out += share * corner.z * meadow_material(u32(corner.y), p); }
    }
    return out;
}

fn meadow_material(id: u32, p: vec2f) -> vec4f {
    let s = bitcast<f32>(quilt[5u + 2u * id]);
    // The 16x16 level represents the same ground area on every preset.
    let lod = f32(textureNumLevels(ground_layers)) - 5.;
    let color = textureSampleLevel(ground_layers, ground_sampler, p * vec2f(s, -s), id, lod).rgb;
    let kind = quilt_kind(id);
    let soil = 1. - saturate(kind.x + kind.y + kind.z + kind.w);
    // Olive and straw meadows are grass too, only drier.
    let dry = 0.62 * smoothstep(-0.095, 0.03, (color.g - color.r) / max(color.g, 0.05))
        * smoothstep(0.10, 0.26, (color.g - color.b) / max(color.g, 0.05));
    return vec4f(color, max(max(quilt_grass(color), painted_cover(color)), dry) * soil);
}

fn grow_blade(patch_id: u32, n: u32) {
    let base = patch_id * 3u;
    if base + 2u >= arrayLength(&corners) { return; }
    let a = corners[base];
    let b = corners[base + 1u];
    let c = corners[base + 2u];
    let center = (a.p + b.p + c.p) / 3.;
    let clip = camera.view_proj * vec4f(center, 1.);
    // Leave room for a whole patch and its blades at the edge of the view.
    let slack = 14. * vec2f(length(camera.proj[0].xy), length(camera.proj[1].xy));
    if clip.w <= 0. || any(abs(clip.xy) > vec2f(clip.w) + slack) { return; }
    // Fewer, broader blades as they shrink, and none once they are a blur.
    let scale = length(vec3f(camera.view_proj[0].y, camera.view_proj[1].y, camera.view_proj[2].y)) / max(clip.w, 0.001);
    let cutoff = camera.sun_meadow.w;
    let near = smoothstep(cutoff, cutoff + 0.0037, scale);
    if near <= 0. { return; }

    // Allocate by projected triangle area. The screen spans four square
    // NDC units. Reserve headroom for edges and overlapping slopes, so a
    // distant field cannot exhaust the stand before nearby patches grow.
    // Differentiate the perspective divide at the centre of the triangle.
    let ab = camera.view_proj * vec4f(b.p - a.p, 0.);
    let ac = camera.view_proj * vec4f(c.p - a.p, 0.);
    let ndc = clip.xy / clip.w;
    let u = (ab.xy - ndc * ab.w) / clip.w;
    let v = (ac.xy - ndc * ac.w) / clip.w;
    let area = 0.5 * abs(u.x * v.y - u.y * v.x);
    let budget = 0.20 * area * f32(arrayLength(&blades));
    let wanted = min((0.12 + 0.88 * near) * f32(BLADES_PER_PATCH), budget);
    if f32(n) >= wanted { return; }
    let keep = wanted / f32(BLADES_PER_PATCH);

    // The low bits place roots and thin the stand. Reusing a barycentric
    // coordinate for yaw would comb every triangle in the same order.
    let seed = meadow_hash(center.xz, n);
    let traits = vec3f(seed >> vec3u(16u)) / 65535.;
    let random = vec4f(vec3f(seed & vec3u(0xffffu)) / 65535., traits.x);
    var uv = random.xy;
    if uv.x + uv.y > 1. { uv = 1. - uv; }
    let weights = vec3f(1. - uv.x - uv.y, uv);
    let tint = unpack4x8unorm(a.tint) * weights.x + unpack4x8unorm(b.tint) * weights.y
        + unpack4x8unorm(c.tint) * weights.z;
    if tint.a <= random.z * 0.9 + 0.03 { return; }
    var root = a.p * weights.x + b.p * weights.y + c.p * weights.z;
    let ground = root.xz;
    let soil = meadow_ground(ground);
    let lush = smoothstep(0.10, 0.50, soil.a) * smoothstep(0., 0.6, tint.a);
    if lush <= random.z { return; }

    let growth_patch = turf_patch(ground);
    let clump = growth_patch.clump;
    let field = growth_patch.field;
    // Keep boots visible and let the last blade grow in continuously.
    var height = (2.6 + 2.7 * clump + 1.7 * field + 2.1 * random.w) * smoothstep(0., 0.55, lush - random.z * 0.55);
    height *= near * smoothstep(0., 1., wanted - f32(n));

    // Walls keep their feet clear.
    height *= 1. - foundation_pressure(root);
    var burnt = 0.;
    var heat = 0.;
    var wet = 0.;
    var trodden = 0.;
    if ground_memory_params.size.x > 0. {
        let memory = ground_memory_at(ground + 9. * (random.xy - 0.5));
        heat = memory.r;
        wet = memory.g;
        burnt = smoothstep(0.06, 0.5, max(memory.a, memory.r) + 0.10 * (random.w - 0.5));
        trodden = 0.75 * smoothstep(0.12, 0.8, memory.b + 0.2 * (random.w - 0.5));
    }
    if relief_enabled() {
        let relief = relief_sample(ground);
        root.y += clamp(relief.x, -RELIEF_MAX_SINK, 0.);
        trodden = max(trodden, smoothstep(0.05, 0.55, relief.y));
        // The bowl of a crater is bare earth.
        height *= 1. - smoothstep(0.7, 1.8, -relief.x - relief.y);
    }
    // Fire leaves black stubble, and eats it where it burnt longest.
    if burnt > 0.12 + 0.88 * random.y { return; }
    height *= 1. - 0.80 * smoothstep(0., 0.7, burnt);
    if height < 0.35 { return; }
    atomicOr(&live_blades[n / 32u], 1u << (n % 32u));

    var flow = vec3f(0.);
    let moving = (u32(camera.position.w) & 8u) != 0u;
    if moving { flow = surface_flow(root, root, 0.6); }
    let press = saturate(flow.z);
    let motion = meadow_motion(ground, clump, flow);
    let crest = wind_crest(ground) * (1. - press) * (1. - 0.7 * trodden) * f32(moving);
    let wind = select(vec2f(0.86, 0.51), camera.foliage_wind.xy,
        dot(camera.foliage_wind.xy, camera.foliage_wind.xy) > 0.25);
    let turn = 6.2831853 * traits.y;
    let out = vec2f(cos(turn), sin(turn));
    // Neighbours in one clump lean together, each a little its own way.
    let comb = 0.53 * growth_patch.lean + vec2f(field, -clump) * 0.32;
    var bend = (0.16 + 0.30 * traits.z) * out + 0.55 * comb + 0.62 * motion.xy + wind * 0.44 * crest
        + trodden * (0.75 * out + 1.6 * comb);
    let reach = length(bend);
    bend *= min(1., 0.96 / max(reach, 0.001));
    let stands = sqrt(max(0.03, 1. - dot(bend, bend))) * (1. - 0.45 * press) * (1. - 0.5 * trodden);

    // Half turned to the viewer, so no blade is lost edge on.
    let right = normalize(vec2f(camera.view[0].x, camera.view[2].x) + vec2f(1e-5, 0.));
    var across = vec2f(-out.y, out.x);
    across = normalize(across * sign(dot(across, right) + 1e-4) + 0.8 * right);
    let width = (0.19 + 0.13 * traits.z) * min(2.1, inverseSqrt(keep)) * (0.6 + 0.4 * smoothstep(0.5, 2.5, height));

    // The turf's own colour at the foot, so a field reads as one soft mass.
    let mode = u32(camera.position.w + 0.5);
    let sun = painted_sun(tint.rgb) * sky_modulation(ground, mode);
    let growth = 0.38 * clump + 0.32 * field + 0.26 * (traits.z - 0.5);
    var turf = painted_turf(soil.rgb, growth, growth_patch, crest);
    let leafy = smoothstep(0.02, 0.45, max(quilt_grass(soil.rgb), painted_cover(soil.rgb)));
    turf = mix(soil.rgb * (1.04 + 0.5 * growth) + vec3f(-0.012, 0.012, -0.012), turf, 0.18 + 0.74 * leafy);
    turf *= mix(vec3f(1.), vec3f(0.72, 0.76, 0.74), wet);
    // Bruised stems show their pale undersides.
    turf = mix(turf, turf * vec3f(1.12, 1.08, 0.86) + vec3f(0.03, 0.028, 0.005), 0.8 * trodden);
    // Singed to straw first, then to charcoal.
    turf = mix(turf, vec3f(0.40, 0.29, 0.13) * (0.75 + 0.5 * random.w), smoothstep(0., 0.35, burnt));
    turf = mix(turf, vec3f(0.105, 0.086, 0.066) * (0.7 + 0.6 * random.w), smoothstep(0.35, 1., burnt));
    var glow = vec3f(0.);
    if ground_memory_params.light.w > 0. {
        let taint = ground_taint_at(taint_drift(ground));
        if max(taint.x, taint.y) > 0.01 {
            // Poison yellows the grass; fallout turns it to silver straw.
            let sick = smoothstep(0.02, 0.6, max(taint.x, taint.y));
            let straw = mix(vec3f(0.50, 0.47, 0.17), vec3f(0.50, 0.53, 0.50), step(taint.y, taint.x));
            turf = mix(turf, straw * (0.6 + 0.5 * random.w), 0.85 * sick);
        }
        // The edge must be as plain in long grass as on bare ground.
        let danger = danger_at(ground);
        let live = smoothstep(0., 12., danger.x);
        turf = mix(turf, vec3f(0.11, 0.105, 0.10) * (0.6 + 0.8 * random.w), 0.85 * live);
        let rim = danger_rim(danger.x, ground).x;
        turf *= 1. - 0.7 * saturate(rim);
        glow = vec3f(1.15, 0.66, 0.05) * rim * (0.5 + 0.7 * random.w);
        let sour = smoothstep(0., 10., danger.y);
        turf = mix(turf, vec3f(0.42, 0.40, 0.07) * (0.5 + 0.8 * random.w), 0.75 * sour);
        glow += vec3f(0.58, 0.88, 0.05) * froth_rim(danger.y, ground) * (0.4 + 0.7 * random.w);
    }
    // Tips smoulder while the ground under them is still hot.
    let ember = smoothstep(0.35, 0.95, heat) * step(0.45, random.w);
    glow += vec3f(0.95, 0.30, 0.05) * ember * (0.55 + 0.45 * sin(camera.time * 5. + 40. * random.x));

    let facing = dot(normalize(vec3f(out.x, 0.55, out.y)), ground_memory_params.light.xyz);
    let sheen = 1. + near * (0.09 * facing + 0.08 * (random.w - 0.5));
    var low = turf * sun * mix(0.93, 0.78, near);
    var high = turf * sun * sheen * 1.06 + sun * crest * (1. - burnt) * vec3f(0.030, 0.032, 0.012);
    let top = root + vec3f(bend.x, stands, bend.y) * height;
    high = ground_light(top, normalize(vec3f(bend.x, 1., bend.y)), turf, high);
    low = ground_light(root, vec3f(0., 1., 0.), turf, low);
    if (mode & 16u) != 0u {
        let cool = vec3f(1.) + vec3f(-0.035, 0.045, 0.13) * 1.2 * (1. - smoothstep(0.35, 0.95, max(tint.r, tint.g)));
        low *= cool;
        high *= cool;
    }

    stand.patches[patch_id].candidates[n] = Blade(vec4f(root - vec3f(0., 0.15, 0.), stands * height + 0.15),
        vec4f(bend * height, across * width),
        pack4x8unorm(vec4f(low, 1.)), pack4x8unorm(vec4f(high, 1.)), pack4x8unorm(vec4f(glow, 1.)), 0u);
}

// Even an empty patch must replace the last page's mask. Discarded
// candidates never reach the draw and need no clearing.
@compute @workgroup_size(64)
fn grow_meadow(@builtin(workgroup_id) at: vec3u, @builtin(local_invocation_index) n: u32) {
    grow_blade(at.x, n);
    workgroupBarrier();
    if n == 0u {
        stand.patches[at.x].live = vec2u(atomicLoad(&live_blades[0]), atomicLoad(&live_blades[1]));
    }
}

fn population(i: u32) -> u32 {
    let count = countOneBits(stand.patches[i].live);
    return count.x + count.y;
}

var<workgroup> starts: array<u32, 128>;

// One workgroup scans the page in map order, starting after the previous
// page. The same prefix determines which blades survive a full stand.
@compute @workgroup_size(128)
fn count_meadow(@builtin(local_invocation_index) lane: u32) {
    let count = arrayLength(&corners) / 3u;
    let stride = (count + 127u) / 128u;
    let first = lane * stride;
    let end = min(first + stride, count);
    var total = 0u;
    for (var i = first; i < end; i++) { total += population(i); }
    starts[lane] = total;
    workgroupBarrier();
    if lane == 0u {
        var cursor = stand.draw.y;
        for (var i = 0u; i < 128u; i++) {
            let length = starts[i];
            starts[i] = cursor;
            cursor += length;
        }
        stand.draw.y = min(cursor, arrayLength(&blades));
    }
    workgroupBarrier();
    var offset = starts[lane];
    for (var i = first; i < end; i++) {
        stand.patches[i].start = offset;
        offset += population(i);
    }
}

@compute @workgroup_size(64)
fn pack_meadow(@builtin(workgroup_id) at: vec3u, @builtin(local_invocation_index) n: u32) {
    let live = stand.patches[at.x].live;
    let word = live[n / 32u];
    let bit = 1u << (n % 32u);
    if (word & bit) == 0u { return; }
    let rank = countOneBits(word & (bit - 1u)) + select(0u, countOneBits(live.x), n >= 32u);
    let slot = stand.patches[at.x].start + rank;
    if slot < arrayLength(&blades) {
        blades[slot] = stand.patches[at.x].candidates[n];
    }
}

struct MeadowOut {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
}

// Two segments of a curved, tapering leaf as a five corner strip.
@vertex
fn vs_meadow(@builtin(vertex_index) corner: u32, @location(0) root: vec4f, @location(1) shape: vec4f,
             @location(2) low: vec4f, @location(3) high: vec4f, @location(4) glow: vec4f) -> MeadowOut {
    let t = 0.5 * f32(corner / 2u);
    let side = select(-1., 1., (corner & 1u) == 1u) * (1. - t * t);
    let over = shape.xy * t * sqrt(t) + shape.zw * side;
    // Rises first, then hangs over.
    let p = root.xyz + vec3f(over.x, root.w * t * (1.25 - 0.25 * t), over.y);
    let color = mix(low.rgb, high.rgb, t) + glow.rgb * t * t;
    // Fog is constant across a blade. Sample at the root before rasterization.
    var seen = sample_projected_shroud(meadow_shroud, meadow_shroud_sampler, meadow_sight, root.xz);
    if meadow_sight.enabled > 0.5 && all(meadow_sight.tint.rgb == vec3f(1.)) {
        // Same night floor as `fs_ground`.
        seen = max(seen, mix(vec3f(0.043, 0.060, 0.082), vec3f(0.145, 0.175, 0.215), meadow_sight.tint.w));
    }
    return MeadowOut(camera.view_proj * vec4f(p, 1.), color * seen);
}

@group(1) @binding(0) var meadow_shroud: texture_2d<f32>;
@group(1) @binding(1) var meadow_shroud_sampler: sampler;
@group(1) @binding(2) var<uniform> meadow_sight: ShroudParams;

@fragment
fn fs_meadow(in: MeadowOut) -> @location(0) vec4f {
    return vec4f(in.color, 1.);
}
