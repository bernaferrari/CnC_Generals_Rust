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
    return p + 16. * vec2f(surface_noise(p * 0.035 + 5.1), surface_noise(p * 0.035 + 71.7));
}

// Where the ground still harms. Returns how far inside the edge a point
// lies, in world units, for fallout and for poison. The rules hurt whatever
// stands past zero, so this line is drawn where the danger starts and is
// never bent out of place by more than a pace. Quadratic weights over nine
// cells give a round contour of even width.
fn danger_at(ground: vec2f) -> vec2f {
    let size = vec2i(ground_memory_params.size);
    // Look before computing anything. The four cells around the point and
    // the warp reach no further than the nine read below.
    let near = vec2i(floor((ground - ground_memory_params.origin) * 0.0625));
    var least = vec2f(1.);
    var most = vec2f(0.);
    for (var k = 0; k < 9; k++) {
        let at = clamp(near + vec2i(k % 3, k / 3) - 1, vec2i(0), size - 1);
        let here = unpack4x8unorm(ground_memory[(at.y + size.y) * size.x + at.x]).zw;
        least = min(least, here);
        most = max(most, here);
    }
    // Clean all round, or evenly foul all round: no edge is near.
    let clean = most == vec2f(0.);
    let even = clean | (least - vec2f(0.083, 0.17) > 3.2 * (most - least) + 0.02);
    if all(even) { return select(vec2f(60.), vec2f(-60.), clean); }
    let g = (ground - ground_memory_params.origin) * 0.0625 - 0.5
        + 0.16 * vec2f(surface_noise(ground * 0.07 + 3.), surface_noise(ground * 0.07 - 9.));
    let mid = floor(g + 0.5);
    let f = g - mid;
    let wx = vec3f(0.5 * (0.5 - f.x) * (0.5 - f.x), 0.75 - f.x * f.x, 0.5 * (0.5 + f.x) * (0.5 + f.x));
    let wy = vec3f(0.5 * (0.5 - f.y) * (0.5 - f.y), 0.75 - f.y * f.y, 0.5 * (0.5 + f.y) * (0.5 + f.y));
    let sx = vec3f(f.x - 0.5, -2. * f.x, f.x + 0.5);
    let sy = vec3f(f.y - 0.5, -2. * f.y, f.y + 0.5);
    var dose = vec2f(0.);
    var along = vec2f(0.);
    var across = vec2f(0.);
    for (var y = 0; y < 3; y++) {
        let row = clamp(i32(mid.y) + y - 1, 0, size.y - 1) * size.x + size.x * size.y;
        for (var x = 0; x < 3; x++) {
            let word = ground_memory[row + clamp(i32(mid.x) + x - 1, 0, size.x - 1)];
            if word < 0x10000u { continue; }
            let here = unpack4x8unorm(word).zw;
            dose += here * wx[x] * wy[y];
            along += here * sx[x] * wy[y];
            across += here * wx[x] * sy[y];
        }
    }
    let slope = sqrt(along * along + across * across);
    var inside = (dose - vec2f(0.083, 0.17)) * 16. / max(slope, vec2f(0.02));
    // A small puddle covers three or four cells and would show their corners.
    // Liquid runs out in lobes, a few paces either way.
    if inside.y > -14. && inside.y < 14. {
        inside.y += 9. * surface_noise(ground * 0.058 + 17.) + 5. * surface_noise(ground * 0.15 - 31.);
    }
    return clamp(inside, vec2f(-60.), vec2f(60.));
}

// The burning rim of a dead zone: a hard outer side and a glow that leans in.
fn danger_rim(inside: f32, p: vec2f) -> f32 {
    if inside < -5. || inside > 45. { return 0.; }
    // Embers creep along it. It dims but is never quite out.
    let crawl = surface_noise(p * 0.11 + vec2f(0.7, -0.5) * camera.time) + 0.6 * surface_noise(p * 0.41 - 0.9 * camera.time);
    let lively = 0.30 + 0.85 * smoothstep(-0.45, 0.55, crawl);
    let core = exp2(-0.75 * inside * inside);
    let lean = select(0., 0.26 * exp2(-inside * 0.15), inside > 0.);
    return (core + lean) * lively;
}

// Poison ends in froth: bubbles that swell and burst along the edge.
fn froth_rim(inside: f32, p: vec2f) -> f32 {
    if inside < -7. || inside > 26. { return 0.; }
    let broken = 0.75 + 0.55 * surface_noise(p * 0.13 + camera.time * 0.2);
    var foam = 0.;
    // Two sizes, each thrown off its grid, so no row or column survives.
    for (var k = 0; k < 2; k++) {
        let q = p * (0.21 + 0.17 * f32(k)) + 0.35 * vec2f(surface_noise(p * 0.09), surface_noise(p * 0.09 + 40.));
        let own = taint_hash(floor(q) + 13. + 31. * f32(k));
        let age = fract(camera.time * (0.3 + 0.5 * own.x) + own.y);
        let size = (0.10 + 0.24 * own.x) * (0.4 + 0.6 * age);
        let away = length(fract(q) - 0.36 - 0.28 * own.yx);
        let ring = smoothstep(size, size - 0.07, away) * (0.35 + 0.65 * smoothstep(size - 0.16, size, away));
        foam += ring * step(0.35, own.y) * (1. - age * age);
    }
    let band = exp2(-0.010 * (inside - 4.) * (inside - 4.));
    let line = exp2(-0.5 * inside * inside);
    return (line * 0.60 + band * foam * 0.75) * broken;
}

// Deep inside a dead zone nothing of the old surface shows, so nothing of it
// need be worked out.
const DEAD_DEPTH: f32 = 26.;

// `value` is the brightness of the bare artwork under any char or growth.
fn contaminate(base: vec3f, value: f32, p: vec2f, danger: vec2f, footprint: f32) -> Contaminated {
    var out = Contaminated(base, vec3f(0.));
    // Most of a map is clean and must stay as cheap as if nothing happened.
    // Only a stain's own ragged edge needs the drift. `x` is fallout, `y` toxin.
    var at = p;
    if danger.x < DEAD_DEPTH || danger.y > -12. { at = taint_drift(p); }
    let taint = ground_taint_at(at);
    if max(taint.x, taint.y) <= 0.004 && max(danger.x, danger.y) <= -12. { return out; }
    let broad = surface_noise(p * 0.037 + 3.7);
    let mid = surface_noise(p * 0.16 + 11.3);
    let fine = surface_noise(p * 0.83) * (1. - smoothstep(0.5, 1.6, footprint));
    let live = smoothstep(0., 12., danger.x);
    if taint.x > 0.004 || danger.x > -12. {
        // Dead ground: grey ash over char, black where it still harms and
        // fading to a pale dust once it no longer does.
        let ash = smoothstep(0.03, 0.75, taint.x * (1. + 0.30 * broad));
        let flecks = smoothstep(0.10, 0.42, fine + 0.6 * mid);
        let bed = mix(vec3f(0.30, 0.29, 0.28), vec3f(0.115, 0.108, 0.105), live) * (0.45 + 0.55 * value) * (1. + 0.25 * mid)
            + vec3f(0.13, 0.13, 0.125) * flecks * (0.35 + 0.65 * live);
        out.albedo = mix(base, bed, max(0.62 * ash, live * mix(0.86, 1., smoothstep(12., DEAD_DEPTH, danger.x))));
        let rim = danger_rim(danger.x, p);
        out.albedo *= 1. - 0.8 * saturate(rim);
        out.glow = mix(vec3f(1.05, 0.40, 0.03), vec3f(1.35, 0.92, 0.22), smoothstep(0.45, 1.1, rim)) * rim;
        // Grains that decay flash for an instant, as they do on film.
        if live > 0. && footprint < 1.8 {
            let q = p * 0.55;
            let id = floor(q);
            let own = taint_hash(id + 3.);
            let beat = floor(camera.time * 8. + 9. * own.x);
            let roll = taint_hash(id + vec2f(beat * 1.37, beat * 0.71));
            let spot = 1. - smoothstep(0.10, 0.28, length(fract(q) - 0.3 - 0.4 * own));
            out.glow += vec3f(1.3, 0.92, 0.30) * spot * step(1. - 0.022 * taint.x * taint.x * live, roll.x) * (0.3 + 0.9 * roll.y);
        }
    }
    let sour = smoothstep(0., 10., danger.y);
    if taint.y > 0.004 || danger.y > -12. {
        // Liquid pools in the hollows of the noise and beads at its rim.
        let swirl = surface_noise(vec2f(dot(p, vec2f(0.061, 0.044)), dot(p, vec2f(-0.044, 0.061))) + 0.8 * mid);
        let level = taint.y + (0.80 * swirl + 0.42 * broad + 0.16 * mid + 0.06 * fine) * smoothstep(0., 0.2, taint.y);
        let pool = smoothstep(0.42, 0.50 + 0.02 * footprint, level);
        let stain = smoothstep(0.06, 0.46, level);
        let depth = smoothstep(0.44, 0.95, level);
        out.albedo = mix(out.albedo, out.albedo * vec3f(0.66, 0.80, 0.30), 0.85 * max(stain, sour));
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
        let froth = froth_rim(danger.y, p);
        out.albedo = mix(out.albedo, vec3f(0.30, 0.42, 0.05), saturate(0.7 * froth));
        out.glow += vec3f(0.36, 0.56, 0.03) * froth;
    }
    return out;
}
