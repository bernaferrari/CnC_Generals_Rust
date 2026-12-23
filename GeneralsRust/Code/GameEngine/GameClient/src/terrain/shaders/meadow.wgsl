// Four loose fans per triangle, three blades per fan. A world-space seed
// keeps the roots fixed through culling, streaming and draw reordering.
struct MeadowOut {
    @builtin(position) clip: vec4f,
    @location(0) color: vec4f,
}

// One immutable patch per terrain triangle. Blade order is fixed because
// adjacent translucent tips must blend in the same order on every GPU.
struct Blade {
    root: vec4f,
    offsets: vec4f,
    base_color: vec4f,
    tip_color: vec4f,
}

fn meadow_blade(a: vec3f, la: vec4f, b: vec3f, lb: vec4f,
                c: vec3f, lc: vec4f, index: u32) -> Blade {
    let culled = Blade();
    let center = (a + b + c) / 3.;
    let clip = camera.view_proj * vec4f(center, 1.);
    let scale = abs(camera.view_proj[1].y) / max(clip.w, 0.001);
    let lod = smoothstep(0.0011, 0.0036, scale);
    if lod == 0. || clip.w <= 0. || any(abs(clip.xy) > vec2f(clip.w * 1.2)) { return culled; }

    let fan = f32(index / 9u);
    let blade = f32((index / 3u) % 3u) - 1.;
    var seed = fract(center.xzx * vec3f(0.1031, 0.11369, 0.13787));
    seed += dot(seed, seed.yzx + 19.19);
    let random = fract((seed.xxy + seed.yzz) * seed.zyx + fan * vec3f(0.755, 0.570, 0.414));
    var uv = random.xy;
    if uv.x + uv.y > 1. { uv = 1. - uv; }
    // Pull each root slightly toward a different corner. Even on a seam
    // siblings stay together, within their original terrain triangle.
    let corner = vec3f(max(-blade, 0.), 1. - abs(blade), max(blade, 0.));
    let weights = mix(vec3f(1. - uv.x - uv.y, uv), corner, 0.043);
    let tint = la * weights.x + lb * weights.y + lc * weights.z;
    var root = a * weights.x + b * weights.y + c * weights.z;
    let ground = root.xz;
    let pocket = surface_noise(ground * 0.073);
    let growth = tint.a + pocket * 0.32 * smoothstep(0., 0.35, tint.a);
    var density = smoothstep(0.04, 0.8, growth - random.z * 0.24);
    if density <= 0.001 { return culled; }
    density *= 1. - foundation_pressure(root);
    if density <= 0.001 { return culled; }
    if ground_memory_params.size.x > 0. {
        let memory = ground_memory_at(ground);
        density *= 1. - saturate(memory.b + memory.a + memory.r);
    }
    if relief_enabled() {
        let relief = relief_sample(ground);
        root.y += clamp(relief.x, -RELIEF_MAX_SINK, 0.);
        density *= 1. - smoothstep(0.06, 0.72, relief.y);
    }
    if density <= 0.001 { return culled; }
    // Three different world-space blade planes. A turn of the camera can
    // reveal the edges of individual leaves without flattening the clump.
    let direction = random.xy * 2. - 1.;
    let axis = direction * inverseSqrt(max(dot(direction, direction), 0.0001));
    let across = vec2f(-axis.y, axis.x);
    let width = axis * (1. - 0.5 * abs(blade)) + across * (0.866 * blade);
    let variation = fract(random.z + blade * 0.38197);
    var upright = 1.;
    let height = density * (2.18 + pocket + 1.21 * variation - 0.28 * abs(blade));
    let base = width * (0.39 + 0.12 * variation);
    var flow = vec3f(0.);
    if (u32(camera.position.w) & 8u) != 0u { flow = surface_flow(root, root, 0.6); }
    upright = 1. - 0.88 * saturate(flow.z);
    let motion = meadow_motion(ground, pocket, flow);
    let lean = across * (0.10 + 0.15 * variation) + axis * (0.24 * blade);
    let offset = height * (lean * upright + motion.xy * 0.76);
    if painted_ground() {
        // Taller, wider leaves that start in the turf's own colour, so a
        // field reads as one soft mass and only the lit tips stand out.
        let crest = wind_crest(ground);
        let axis = select(vec2f(0.86, 0.51), camera.foliage_wind.xy,
            dot(camera.foliage_wind.xy, camera.foliage_wind.xy) > 0.25);
        let tall = height * 1.05;
        let sway = tall * (lean * upright + motion.xy * 0.76 + axis * (0.10 + 0.38 * crest) * upright);
        let growth_tone = 0.63 * pocket + 0.18 * variation - 0.09;
        // Corner tint is the ground light, not its colour.
        let sun = painted_sun(tint.rgb);
        let turf = painted_turf(vec3f(0.36, 0.45, 0.20), root, 0.9, growth_tone, saturate(flow.z)) * sun;
        let tip = turf * (1.07 + 0.13 * variation) + crest * sun * vec3f(0.055, 0.060, 0.015);
        return Blade(vec4f(root, tall * upright), vec4f(base * 1.25, sway),
            vec4f(turf * 0.90, lod * density * 0.38),
            vec4f(tip, lod * density * upright * 0.80));
    }
    let light = saturate(0.42 + pocket * 0.72 + variation * 0.36 + motion.z * 0.18);
    let color = mix(vec3f(0.30, 0.73, 0.39), vec3f(0.92, 1.21, 0.55), light);
    return Blade(vec4f(root, height * upright), vec4f(base, offset),
        vec4f(vec3f(0.23, 0.56, 0.24) * tint.rgb, lod * density * 0.29),
        vec4f(color * tint.rgb, lod * density * upright * 0.80));
}

fn blade_vertex(b: Blade, index: u32) -> MeadowOut {
    if b.root.w == 0. { return MeadowOut(vec4f(2., 2., 2., 1.), vec4f(0.)); }
    let tip = index % 3u == 2u;
    let side = select(-1., 1., index % 3u == 1u);
    let offset = select(b.offsets.xy * side, b.offsets.zw, tip);
    let pos = b.root.xyz + vec3f(offset.x, select(0., b.root.w, tip) - 0.08, offset.y);
    return MeadowOut(camera.view_proj * vec4f(pos, 1.), select(b.base_color, b.tip_color, tip));
}

// Inline render-pass callers have no command encoder. Share the exact
// evaluation with the native frame's compute entry point.
@vertex
fn vs_meadow(@location(0) a: vec3f, @location(1) la: vec4f,
             @location(2) b: vec3f, @location(3) lb: vec4f,
             @location(4) c: vec3f, @location(5) lc: vec4f,
             @builtin(vertex_index) index: u32) -> MeadowOut {
    return blade_vertex(meadow_blade(a, la, b, lb, c, lc, index), index);
}

struct PatchCorner { p: vec3f, tint: u32 }
@group(3) @binding(0) var<storage, read> corners: array<PatchCorner>;
@group(3) @binding(1) var<storage, read_write> blades: array<Blade>;

@compute @workgroup_size(64)
fn prepare_meadow(@builtin(global_invocation_id) id: vec3u) {
    let base = (id.x / 12u) * 3u;
    if base >= arrayLength(&corners) { return; }
    let a = corners[base];
    let b = corners[base + 1u];
    let c = corners[base + 2u];
    blades[id.x] = meadow_blade(a.p, unpack4x8unorm(a.tint),
        b.p, unpack4x8unorm(b.tint), c.p, unpack4x8unorm(c.tint), (id.x % 12u) * 3u);
}

@vertex
fn vs_prepared_meadow(@location(0) root: vec4f, @location(1) offsets: vec4f,
                      @location(2) base: vec4f, @location(3) tip: vec4f,
                      @builtin(vertex_index) index: u32) -> MeadowOut {
    return blade_vertex(Blade(root, offsets, base, tip), index);
}

@fragment
fn fs_meadow(in: MeadowOut) -> @location(0) vec4f {
    return in.color;
}
