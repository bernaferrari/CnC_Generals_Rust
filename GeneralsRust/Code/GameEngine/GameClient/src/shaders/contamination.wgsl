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
    // Fire runs further where there was more to burn, so a dead zone ends in
    // lobes and never in the clean circle its strength alone would draw.
    if inside.x > -20. && inside.x < 44. {
        inside.x += 13. * surface_noise(ground * 0.026 + 7.) + 7. * surface_noise(ground * 0.075 - 23.);
    }
    return clamp(inside, vec2f(-60.), vec2f(60.));
}

// The burning rim of a dead zone. x: how hot it burns here, y: light it
// throws on the ground beside it. Stretches flare up and die down, with
// coals between them that still say where the danger starts. Tongues lick
// inward and sparks go out one by one.
fn danger_rim(inside: f32, p: vec2f) -> vec2f {
    if inside < -12. || inside > 34. { return vec2f(0.); }
    let t = camera.time;
    let gait = surface_noise(p * 0.031 + vec2f(0.10, -0.07) * t) + 0.5 * surface_noise(p * 0.12 + vec2f(-0.33, 0.27) * t);
    let burn = smoothstep(-0.10, 0.42, gait);
    let lick = surface_noise(p * 0.24 + vec2f(0.55, 0.8) * t);
    let fine = surface_noise(p * 0.62 - vec2f(1.7, 1.1) * t);
    let flicker = 0.84 + 0.16 * sin(t * 9. + 11. * lick + p.x * 0.05);
    let wide = mix(0.6, 2.1, burn) * (1. + 1.1 * fine);
    let off = (inside + 3.2 * burn * (lick + 0.8 * fine)) / max(wide, 0.35);
    let core = exp2(-off * off) * mix(0.30 * smoothstep(-0.12, 0.22, fine + 0.4 * lick), 1.05, burn);
    // Tongues of fire, longest where it burns best.
    let reach = 2. + burn * 30. * smoothstep(-0.22, 0.40, lick + 0.6 * fine);
    let ahead = saturate(1. - inside / reach);
    let tongue = select(0., ahead * ahead * (0.25 + 0.75 * smoothstep(-0.25, 0.3, fine + 0.5 * ahead)), inside > 0.) * burn * 1.05;
    // What has burnt already glows in single coals.
    var coal = 0.;
    if inside > 0. {
        let q = p * 0.42;
        let own = taint_hash(floor(q) + 3.);
        let beat = fract(t * (0.12 + 0.2 * own.x) + own.y);
        let away = length(fract(q) - 0.3 - 0.4 * own.yx);
        coal = step(0.62, own.x) * smoothstep(0.24, 0.04, away) * (1. - beat) * (1. - beat) * exp2(-inside * 0.09);
    }
    let spill = (0.04 + 0.30 * burn) * select(exp2(inside * 0.32), exp2(-inside * 0.12), inside > 0.);
    return vec2f((core + tongue) * flicker + 0.8 * coal, spill * flicker);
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

// Ground that melted and cracked as it cooled. x: distance to the nearest
// crack in world units, y: a number of its own for every plate.
fn crust(p: vec2f) -> vec2f {
    let q = p / 21.;
    let cell = floor(q);
    var near = 9.;
    var next = 9.;
    var own = 0.;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2f(f32(x), f32(y));
            let h = taint_hash(c + 57.);
            let away = length(c + 0.1 + 0.8 * h - q);
            if away < near { next = near; near = away; own = h.x; } else { next = min(next, away); }
        }
    }
    return vec2f((next - near) * 10.5, own);
}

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
    // Char begins under the flames, ragged as they are.
    let live = smoothstep(-3., 15., danger.x + 7. * mid + 3. * fine);
    if taint.x > 0.004 || danger.x > -12. {
        // Dead ground: grey ash over char, black where it still harms and
        // fading to a pale dust once it no longer does.
        let ash = smoothstep(0.03, 0.75, taint.x * (1. + 0.30 * broad));
        // Drift finer dust across the first noise grid. A hard threshold on
        // one octave leaves a checkerboard over the whole blast footprint.
        let drift = mat2x2f(1.05, 0.73, -0.73, 1.05) * p + 1.4 * vec2f(broad, mid);
        let dust = surface_noise(drift) * (1. - smoothstep(0.3, 0.9, footprint));
        let flecks = smoothstep(-0.06, 0.56, 0.48 * fine + 0.62 * dust + 0.42 * mid + 0.30 * broad);
        // Stones, ruts and ripples of the old ground still show in the char.
        let relief = smoothstep(0.10, 0.62, value);
        var bed = mix(vec3f(0.30, 0.29, 0.28), vec3f(0.150, 0.138, 0.130), live) * mix(0.42, 1.55, relief) * (1. + 0.35 * mid + 0.25 * broad)
            + vec3f(0.105, 0.102, 0.094) * flecks * (0.35 + 0.65 * live);
        // Deep inside the ground melted and set again as dull green glass.
        let deep = smoothstep(8., 30., danger.x);
        let glass = deep * smoothstep(0.02, 0.30, broad + 0.55 * mid + 0.15 * fine);
        bed = mix(bed, vec3f(0.115, 0.160, 0.130) * mix(0.7, 1.7, relief), 0.75 * glass);
        out.albedo = mix(base, bed, max(0.62 * ash, live * mix(0.86, 1., smoothstep(12., DEAD_DEPTH, danger.x))));
        let rim = danger_rim(danger.x, p);
        let hot = rim.x;
        // Fire is no lamp: it covers what it burns, then goes from dull red
        // through orange to nearly white with its heat.
        let warm = out.albedo * vec3f(1.0, 0.42, 0.10) * rim.y;
        out.albedo *= 1. - 0.85 * saturate(hot);
        // It cracked as it cooled. What is left in the cracks still glows, in
        // slow waves that wander outward, brightest where the dose is highest.
        if deep > 0.01 {
            let plate = crust(p + vec2f(5.5 * mid + 0.8 * fine, 0.8 * fine - 4. * mid) + 14. * vec2f(broad, -broad));
            // Ash has drifted over much of it and hides the cracks there.
            let bare = smoothstep(-0.20, 0.22, broad + 0.8 * mid + 0.3 * dust);
            let open = smoothstep(-0.30, 0.30, broad + 0.5 * mid);
            let width = 0.30 + 0.9 * open + 0.5 * footprint;
            let crack = (1. - smoothstep(0.3 * width, width, plate.x)) * deep * bare;
            let beat = 0.5 + 0.5 * sin(camera.time * 1.1 - danger.x * 0.14 + 6. * broad);
            // Every plate lies a little differently, with a worn, lighter lip.
            let lip = smoothstep(width, width + 0.8, plate.x) * (1. - smoothstep(width + 0.8, width + 2.6, plate.x));
            out.albedo *= 1. + deep * bare * (0.30 * (plate.y - 0.5) + 0.22 * lip);
            out.albedo *= 1. - 0.72 * crack;
            let ember = open * smoothstep(0.10, 0.45, taint.x) * (0.35 + 0.65 * beat);
            out.glow = (vec3f(0.12, 0.66, 0.44) * crack + vec3f(0.012, 0.080, 0.054) * exp2(-0.45 * plate.x) * deep * bare) * ember;
        }
        // Beads of the glass catch the light.
        if footprint < 1.2 && glass > 0.05 {
            let q = p * 0.55;
            let own = taint_hash(floor(q) + 91.);
            let bead = smoothstep(0.16, 0.02, length(fract(q) - 0.2 - 0.6 * own)) * step(0.72, own.x);
            out.glow += vec3f(0.30, 0.52, 0.44) * bead * glass * pow(0.5 + 0.5 * sin(camera.time * (0.7 + own.y) + 40. * own.x), 6.);
        }
        out.glow += warm + mix(mix(vec3f(0.62, 0.10, 0.01), vec3f(1.15, 0.46, 0.05), smoothstep(0.12, 0.55, hot)),
            vec3f(1.45, 1.08, 0.46), smoothstep(0.62, 1.25, hot)) * min(hot, 1.5);
    }
    let sour = smoothstep(0., 10., danger.y);
    // Nothing stays liquid on ground that is still this hot.
    let wet = 1. - live;
    if wet > 0.02 && (taint.y > 0.004 || danger.y > -12.) {
        let dry = out;
        // Liquid pools in the hollows of the noise and beads at its rim.
        let swirl = surface_noise(vec2f(dot(p, vec2f(0.061, 0.044)), dot(p, vec2f(-0.044, 0.061))) + 0.8 * mid);
        let level = taint.y + (0.80 * swirl + 0.42 * broad + 0.16 * mid + 0.06 * fine) * smoothstep(0., 0.2, taint.y);
        let pool = smoothstep(0.42, 0.50 + 0.02 * footprint, level);
        let stain = smoothstep(0.06, 0.46, level);
        let depth = smoothstep(0.44, 0.95, level);
        out.albedo = mix(out.albedo, out.albedo * vec3f(0.62, 0.70, 0.42), 0.80 * max(stain, sour * (0.55 + 0.45 * smoothstep(-0.3, 0.3, mid + broad))));
        let liquid = mix(vec3f(0.19, 0.20, 0.08), vec3f(0.075, 0.092, 0.035), depth);
        out.albedo = mix(out.albedo, liquid, 0.86 * pool);
        // A bright meniscus at the rim, then slow oily bands across the pool.
        let rim = pool * (1. - smoothstep(0.50, 0.60, level));
        let flow = vec2f(camera.time * 0.13, -camera.time * 0.09);
        let skin = surface_noise(vec2f(dot(p, vec2f(0.10, 0.07)), dot(p, vec2f(-0.07, 0.10))) + flow + 1.6 * mid + swirl);
        let band = 1. - smoothstep(0.02, 0.09 + 0.02 * footprint, abs(skin));
        out.albedo += (vec3f(0.16, 0.20, 0.07) * rim * 0.6 + vec3f(0.08, 0.11, 0.07) * band * pool * (0.4 + 0.6 * depth));
        // Bubbles swell, thin and burst, each on its own clock.
        if footprint < 1.4 {
            let q = p * 0.22;
            let id = floor(q);
            let h = taint_hash(id + 7.);
            let age = fract(camera.time * (0.35 + 0.4 * h.x) + h.y);
            let r = length(fract(q) - 0.3 - 0.4 * h) * 4.5;
            let size = 0.25 + 0.95 * age;
            let ring = 1. - smoothstep(0.10, 0.34, abs(r - size));
            out.albedo += vec3f(0.24, 0.30, 0.10) * ring * pool * (1. - age) * step(0.45, h.x);
        }
        out.glow += vec3f(0.015, 0.028, 0.003) * pool;
        let froth = froth_rim(danger.y, p);
        out.albedo = mix(out.albedo, vec3f(0.30, 0.42, 0.05), saturate(0.7 * froth));
        out.glow += vec3f(0.13, 0.19, 0.03) * froth;
        out.albedo = mix(dry.albedo, out.albedo, wet);
        out.glow = mix(dry.glow, out.glow, wet);
    }
    return out;
}
