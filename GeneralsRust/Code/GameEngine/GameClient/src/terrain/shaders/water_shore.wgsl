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

