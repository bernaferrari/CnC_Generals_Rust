// Four loose fans per triangle, three blades per fan. A world-space seed
// keeps the roots fixed through culling, streaming and draw reordering.
struct MeadowOut {
    @builtin(position) clip: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn vs_meadow(@location(0) a: vec3f, @location(1) la: vec4f,
             @location(2) b: vec3f, @location(3) lb: vec4f,
             @location(4) c: vec3f, @location(5) lc: vec4f,
             @builtin(vertex_index) index: u32) -> MeadowOut {
    let culled = MeadowOut(vec4f(2., 2., 2., 1.), vec4f(0.));
    let center = (a + b + c) / 3.;
    let clip = camera.view_proj * vec4f(center, 1.);
    let scale = abs(camera.view_proj[1].y) / max(clip.w, 0.001);
    let lod = smoothstep(0.0011, 0.0036, scale);
    if lod == 0. || clip.w <= 0. || any(abs(clip.xy) > vec2f(clip.w * 1.2)) { return culled; }

    let fan = f32(index / 9u);
    let blade = f32((index / 3u) % 3u) - 1.;
    let tip = select(0., 1., index % 3u == 2u);
    var seed = fract(center.xzx * vec3f(0.1031, 0.11369, 0.13787));
    seed += dot(seed, seed.yzx + 19.19);
    let random = fract((seed.xxy + seed.yzz) * seed.zyx + fan * vec3f(0.755, 0.570, 0.414));
    var uv = fract(random.xy + blade * vec2f(0.037, -0.023));
    if uv.x + uv.y > 1. { uv = 1. - uv; }
    let weights = vec3f(1. - uv.x - uv.y, uv);
    let tint = la * weights.x + lb * weights.y + lc * weights.z;
    var root = a * weights.x + b * weights.y + c * weights.z;
    let ground = root.xz;
    let pocket = surface_noise(ground * 0.073);
    var density = smoothstep(0.04, 0.8, tint.a + pocket * 0.32 - random.z * 0.24);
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
    var flow = vec3f(0.);
    if (u32(camera.position.w) & 8u) != 0u { flow = surface_flow(root, root, 0.6); }
    let motion = meadow_motion(ground, pocket, flow);
    let upright = 1. - 0.88 * saturate(flow.z);
    let height = density * (1.65 + pocket + 0.79 * random.z - abs(blade) * 0.34);
    let right = vec2f(camera.view[0].x, camera.view[2].x);
    let spread = blade * 0.55 + random.x * 0.54 - 0.22;
    let side = select(-1., 1., index % 3u == 1u);
    let offset = right * (side * 0.23 * (1. - tip) + spread * tip)
        + motion.xy * tip * height * 0.76;
    let pos = root + vec3f(offset.x, tip * height * upright - 0.08, offset.y);
    let light = saturate(0.43 + pocket * 0.72 + random.z * 0.34 + motion.z * 0.18);
    let leaf = mix(vec3f(0.20, 0.56, 0.32), vec3f(0.88, 1.06, 0.40), light);
    let color = mix(vec3f(0.095, 0.32, 0.20), leaf, tip);
    return MeadowOut(camera.view_proj * vec4f(pos, 1.),
        vec4f(color * tint.rgb, lod * density * upright * (0.47 + 0.46 * tip)));
}

@fragment
fn fs_meadow(in: MeadowOut) -> @location(0) vec4f {
    return in.color;
}
