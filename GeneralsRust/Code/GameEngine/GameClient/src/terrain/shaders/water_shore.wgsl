// Enhanced shallow-water optics shared by the sea, standing-water and
// trapezoid passes. Every caller sits behind the surface-detail bit
// (camera mode 4); Classic never reaches these functions. `depth` is the
// water column above the bed. A negative column marks an unsampled plane.

// Depth colour: a sunlit sandy bed lifts the first few units towards a pale
// turquoise, then the column deepens to blue-green as red and green are
// absorbed. Scale the lift by the baked water light so night stays dark.
fn water_depth_colour(rgb: vec3f, tint: vec3f, depth: f32, night: bool) -> vec3f {
    if (depth < 0.0) { return rgb; }
    let day = select(1.0, 0.25, night);
    if painted_ground() {
        // Painted: one clean ramp from pale turquoise over the bed to deep
        // teal. Waves keep their light as a gain on that ramp, not as grime.
        let ramp = mix(vec3f(0.40, 0.77, 0.70), vec3f(0.06, 0.31, 0.44), 1.0 - exp(-0.13 * depth));
        let luma = vec3f(0.25, 0.60, 0.15);
        let gain = clamp(dot(rgb, luma) / max(dot(tint, luma), 0.05), 0.0, 1.6);
        return mix(rgb, tint * ramp * day * (0.72 + 0.75 * gain), 0.78);
    }
    let shoal = 1.0 - smoothstep(0.0, 5.5, depth);
    let lifted = mix(rgb, tint * vec3f(0.55, 0.86, 0.80) * day + rgb * 0.45, 0.32 * shoal * shoal);
    let absorbed = exp(-max(depth - 4.0, 0.0) * vec3f(0.050, 0.020, 0.012));
    let deep = smoothstep(6.0, 26.0, depth);
    return mix(lifted, lifted * mix(vec3f(1.0), absorbed, 0.85), deep);
}

// Clear shallows: the column, not the painted coverage, decides how much of
// the bed shows through. Never thins the dry boundary or deep water.
fn water_depth_clarity(opacity: f32, depth: f32) -> f32 {
    if (depth < 0.0) { return opacity; }
    let clear = 1.0 - smoothstep(0.4, 4.5, depth);
    if painted_ground() {
        // Close over the bed, so turf painted under a lake never shows.
        return max(opacity * (1.0 - 0.38 * clear), 0.97 * smoothstep(0.8, 6.5, depth));
    }
    return opacity * (1.0 - 0.38 * clear * smoothstep(0.0, 0.4, depth));
}

// Shoreline foam band where the column runs out. The swell breathes the
// run-up in and out; wakes, rotor wash and churned water widen it.
// `stir` is 0..1 from the wake/flow and ground-memory churn fields.
fn water_shore_foam(p: vec2f, time: f32, depth: f32, swell: vec3f, stir: f32, detail: f32) -> f32 {
    if (depth < 0.0) { return 0.0; }
    let surge = 0.5 + 0.5 * sin(time * 0.83 + dot(p, vec2f(0.011, 0.017)) + swell.x * 7.0);
    let reach = 0.7 + 1.0 * surge + 1.8 * stir;
    if (depth > reach + 0.6) { return 0.0; }
    let band = 1.0 - smoothstep(0.0, reach, depth);
    let lace = sea_facets(p * 0.23 + swell.yx * 3.0 + time * vec2f(0.10, -0.07));
    let fine = sea_facets(p * 0.71 - time * vec2f(0.05, 0.12) + lace);
    let resolve = 1.0 - smoothstep(0.5, 1.4, length(fwidth(p * 0.71)));
    let froth = smoothstep(-0.30, 0.62, lace.x + 0.55 * fine.y * resolve + 0.3 * detail);
    // A thin receding line trails the run-up a little offshore.
    let line = 1.0 - smoothstep(0.0, 0.32, abs(depth - 0.85 * reach));
    // The dry rim stays bare: no foam painted onto the beach itself.
    let wet = smoothstep(0.0, 0.2, depth);
    return saturate((band * 0.78 + line * 0.4 * surge) * froth) * wet;
}

// The passes draw over the already-shaded bed and cannot sample it, so
// refract the column instead. A tilted surface bends the view ray by about
// a quarter of the slope (water index 1.33); the bed then appears at the
// column found that far along the local depth gradient.
fn water_refraction_offset(slope: vec2f, depth: f32) -> vec2f {
    return slope * 0.25 * clamp(depth, 0.0, 12.0);
}

fn water_refracted_depth(depth: f32, p: vec3f, slope: vec2f) -> f32 {
    if (depth < 0.0) { return depth; }
    // World-space depth gradient from screen derivatives.
    let px = dpdx(p.xz);
    let py = dpdy(p.xz);
    let dx = dpdx(depth);
    let dy = dpdy(depth);
    let det = px.x * py.y - px.y * py.x;
    var gradient = vec2f(0.0);
    if (abs(det) > 1e-6) {
        gradient = vec2f(dx * py.y - dy * px.y, px.x * dy - py.x * dx) / det;
    }
    gradient = clamp(gradient, vec2f(-1.5), vec2f(1.5));
    return max(depth + dot(gradient, water_refraction_offset(slope, depth)), 0.0);
}

// Caustics: the wave lens focuses sunlight into a moving net on the bed.
// Seen through the shallow column only, and filtered once it aliases.
fn water_caustics(p: vec2f, time: f32, depth: f32, slope: vec2f) -> f32 {
    if (depth < 0.0) { return 0.0; }
    let q = p * 0.19 + slope * 2.6;
    let a = sea_facets(q + time * vec2f(0.21, -0.13));
    let b = sea_facets(q * 1.37 - time * vec2f(0.09, 0.24) + a * 0.6);
    let ridge = 1.0 - abs(a.x + b.y) * 0.9;
    let net = pow(saturate(ridge), 5.0);
    let resolve = 1.0 - smoothstep(0.6, 1.6, length(fwidth(q)));
    let column = smoothstep(0.15, 0.9, depth) * (1.0 - smoothstep(2.5, 9.0, depth));
    return net * column * resolve;
}

// Optical water column, blue emission, remaining coverage and missing depth.
// Only the renderer sees this short cavity. No dry path opens for a tank.
fn flash_column(p: vec3f, bed: f32) -> vec4f {
    let calm = vec4f(bed, 0., 1., 0.);
    if (camera.water_bursts[0].w == 0. || bed == 0.) { return calm; }
    var blue = 0.;
    var loss = 0.;
    for (var i = 0u; i < 8u; i++) {
        let site = camera.water_bursts[i];
        if (site.w == 0.) { break; }
        let delta = p - site.xyz;
        let d2 = dot(delta.xz, delta.xz);
        if (abs(delta.y) > 2. || d2 >= 10816.) { continue; }
        let t = site.w - 1.;
        // Light precedes the slower displacement. Keep the centre blue-white
        // for a few frames, with a softer cobalt falloff in the outer water.
        blue += (1. - smoothstep(0.035, 0.39, t)) * (1. - smoothstep(0., 10816., d2));
        let local = t - sqrt(d2) * 0.006;
        let fill = smoothstep(0.48, 3.14, t);
        let r = 88. - 59. * fill;
        loss += smoothstep(0.03, 0.45, local) * (1. - fill) * (1. - smoothstep(0., r*r, d2));
    }
    if ((loss > 0. || blue > 0.) && wind_ceiling(p) < 1e29) { return calm; }
    let removed = select(min(7.5, 5.5 * loss), 0., bed < 0.);
    let depth = select(bed, max(0., bed - removed), removed > 0.);
    let op = select(1., smoothstep(0., 0.55, depth), removed > 0.);
    let scatter = select(smoothstep(0., 3., depth), 0.54, bed < 0.);
    return vec4f(depth, scatter * min(1.3, blue), op, removed);
}

fn flash_water(rgb: vec3f, col: vec4f) -> vec3f {
    return rgb + col.y * (vec3f(0.015, 0.47, 1.95) + col.y * vec3f(0.19, 0.58, 0.63));
}
