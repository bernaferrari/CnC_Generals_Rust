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
