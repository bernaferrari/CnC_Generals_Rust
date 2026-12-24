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
    return p + 30. * vec2f(surface_noise(p * 0.035 + 5.1), surface_noise(p * 0.035 + 71.7));
}

// `taint.x` is fallout, `taint.y` toxin, both 0..1.
fn contaminate(base: vec3f, p: vec2f, taint: vec2f, footprint: f32) -> Contaminated {
    var out = Contaminated(base, vec3f(0.));
    let broad = surface_noise(p * 0.037 + 3.7);
    let mid = surface_noise(p * 0.16 + 11.3);
    let fine = surface_noise(p * 0.83) * (1. - smoothstep(0.5, 1.6, footprint));
    let value = dot(base, vec3f(0.30, 0.56, 0.14));
    if taint.x > 0.004 {
        // Fallout is fine ash. It settles soft and even over whatever was
        // there and catches the light of the curtains standing on it.
        let ash = smoothstep(0.03, 0.85, taint.x * (1. + 0.30 * broad));
        let bed = vec3f(0.27, 0.26, 0.25) * (0.40 + 1.15 * value) * (1. + 0.22 * mid + 0.22 * fine);
        out.albedo = mix(base, bed, 0.70 * ash);
        let cool = mix(vec3f(0.03, 0.26, 0.15), vec3f(0.05, 0.20, 0.24), smoothstep(0.35, 0.97, taint.x));
        let drift = surface_noise(p * 0.021 + vec2f(0.05, -0.04) * camera.time);
        out.glow = cool * ash * (0.06 + 0.34 * smoothstep(-0.15, 0.5, drift));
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
