// What nuclear fallout and spilled toxins do to a surface. Terrain and roads
// share it, so a stain crosses from one to the other without a seam. The
// ground memory only says how much landed; every edge is drawn here.
struct Contaminated {
    albedo: vec3f,
    // Light the surface gives off, added after the sun and lamps.
    glow: vec3f,
}

fn taint_hash(i: vec2f) -> vec2f {
    let q = fract(vec3f(i.xyx) * vec3f(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.xx + r.yz) * r.zy);
}

// Contamination spreads in tongues. Read the coarse grid through a slow warp
// so none of its straight edges survive.
fn taint_drift(p: vec2f) -> vec2f {
    return p + 26. * vec2f(surface_noise(p * 0.031 + 5.1), surface_noise(p * 0.031 + 71.7))
             + 7. * vec2f(surface_noise(p * 0.13 + 23.), surface_noise(p * 0.13 + 41.));
}

// Distance to the nearest crack of a random tiling (x) and a per-tile seed (y).
fn taint_cracks(p: vec2f) -> vec2f {
    let i = floor(p);
    let f = p - i;
    var near = vec2f(0.);
    var best = 8.;
    var seed = 0.;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let o = vec2f(f32(x), f32(y));
            let h = taint_hash(i + o);
            let r = o + h - f;
            let d = dot(r, r);
            if d < best { best = d; near = r; seed = h.x; }
        }
    }
    var edge = 8.;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let o = vec2f(f32(x), f32(y));
            let r = o + taint_hash(i + o) - f;
            let apart = r - near;
            let gap = dot(apart, apart);
            if gap > 1e-4 { edge = min(edge, dot(0.5 * (near + r), apart * inverseSqrt(gap))); }
        }
    }
    return vec2f(edge, seed);
}

// `taint.x` is fallout, `taint.y` toxin, both 0..1.
fn contaminate(base: vec3f, p: vec2f, taint: vec2f, footprint: f32) -> Contaminated {
    var out = Contaminated(base, vec3f(0.));
    let broad = surface_noise(p * 0.037 + 3.7);
    let mid = surface_noise(p * 0.16 + 11.3);
    let fine = surface_noise(p * 0.83) * (1. - smoothstep(0.5, 1.6, footprint));
    let value = dot(base, vec3f(0.30, 0.56, 0.14));
    if taint.x > 0.004 {
        let load = taint.x + (0.42 * broad + 0.26 * mid + 0.12 * fine) * smoothstep(0., 0.25, taint.x);
        let crust = smoothstep(0.10, 0.52, load);
        // Heat fused the grains into a dull, pale glass.
        let glass = vec3f(0.50, 0.52, 0.41) * (0.30 + 0.78 * value) * (1. + 0.34 * fine + 0.22 * mid);
        out.albedo = mix(base, glass, mix(0.55, 0.88, smoothstep(0.35, 0.9, load)) * crust);
        let warp = vec2f(mid, surface_noise(p * 0.16 + 47.)) * 0.42;
        let crack = taint_cracks(p * 0.095 + warp + 0.05 * fine);
        let width = 0.012 + 0.030 * smoothstep(0.4, 0.95, load) * (0.75 + mid);
        let soft = 0.075 * footprint;
        let line = (1. - smoothstep(width, width + 0.022 + soft, crack.x)) * width / (width + 0.4 * soft);
        let halo = exp(-11. * crack.x);
        out.albedo *= 1. - 0.45 * line * crust;
        // Slow waves of light wander through the cracks.
        let wave = sin(camera.time * 0.8 + 11. * broad + 6.3 * crack.y);
        let breath = 0.60 + 0.28 * wave + 0.12 * sin(camera.time * 2.1 + 9. * mid);
        let live = smoothstep(0.32, 0.88, load) * smoothstep(-0.20, 0.26, broad + 0.6 * mid);
        out.glow = (vec3f(0.50, 0.66, 0.20) * line + vec3f(0.17, 0.26, 0.05) * halo) * live * breath;
    }
    if taint.y > 0.004 {
        // Liquid pools in the hollows of the noise and beads at its rim.
        let swirl = surface_noise(vec2f(dot(p, vec2f(0.061, 0.044)), dot(p, vec2f(-0.044, 0.061))) + 0.8 * mid);
        let level = taint.y + (0.80 * swirl + 0.42 * broad + 0.16 * mid + 0.06 * fine) * smoothstep(0., 0.2, taint.y);
        let pool = smoothstep(0.42, 0.50 + 0.02 * footprint, level);
        let stain = smoothstep(0.06, 0.46, level);
        let depth = smoothstep(0.44, 0.95, level);
        out.albedo = mix(out.albedo, out.albedo * vec3f(0.70, 0.80, 0.40), 0.75 * stain);
        let liquid = mix(vec3f(0.36, 0.42, 0.11), vec3f(0.13, 0.20, 0.05), depth);
        out.albedo = mix(out.albedo, liquid, 0.86 * pool);
        // A bright meniscus at the rim, then slow oily bands across the pool.
        let rim = pool * (1. - smoothstep(0.50, 0.60, level));
        let flow = vec2f(camera.time * 0.13, -camera.time * 0.09);
        let skin = surface_noise(vec2f(dot(p, vec2f(0.10, 0.07)), dot(p, vec2f(-0.07, 0.10))) + flow + 1.6 * mid + swirl);
        let band = 1. - smoothstep(0.02, 0.09 + 0.02 * footprint, abs(skin));
        out.albedo += (vec3f(0.30, 0.36, 0.12) * rim * 0.7 + vec3f(0.17, 0.25, 0.16) * band * pool * (0.4 + 0.6 * depth));
        // Bubbles swell, thin and burst, each on its own clock.
        if footprint < 1.4 {
            let q = p * 0.22;
            let id = floor(q);
            let h = taint_hash(id + 7.);
            let age = fract(camera.time * (0.35 + 0.4 * h.x) + h.y);
            let r = length(fract(q) - 0.3 - 0.4 * h) * 4.5;
            let size = 0.25 + 0.95 * age;
            let ring = 1. - smoothstep(0.10, 0.34, abs(r - size));
            out.albedo += vec3f(0.42, 0.52, 0.16) * ring * pool * (1. - age) * step(0.45, h.x);
        }
        out.glow += vec3f(0.05, 0.10, 0.01) * pool;
    }
    return out;
}
