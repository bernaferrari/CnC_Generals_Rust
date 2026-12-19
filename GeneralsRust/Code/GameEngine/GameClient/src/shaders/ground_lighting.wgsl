// Local light is evaluated on the receiving material, before coverage blending.
// Vertex lighting still owns the broad falloff. Keep the same bounded response
// across terrain, roads, tracks and the disturbed soil over them.
fn ground_light(point: vec3f, normal: vec3f, albedo: vec3f, lit: vec3f) -> vec3f {
    var bounce = vec3f(0.);
    var mask = surface_mask(point);
    if mask == 0u { return lit; }
    while (mask != 0u) {
        let i = countTrailingZeros(mask);
        mask &= mask - 1u;
        let source = camera.pulses.lights[i].center_inv_range.xzyw;
        let d = (source.xyz - point) * source.w;
        let d2 = dot(d,d);
        if d2 >= 1.0 { continue; }
        let inside = 1. - d2;
        let falloff = inside * inside / (1. + 4. * d2);
        let facing = saturate(dot(normal, d) * inverseSqrt(d2 + 0.035));
        bounce += max(camera.pulses.lights[i].rgb.rgb, vec3f(0.)) * falloff * (0.22 + 0.49 * facing);
    }
    if all(bounce == vec3f(0.)) { return lit; }
    let incident = bounce * (0.27 + 0.73 * albedo);
    // Add the light, softly capped so stacked flashes cannot run away, then
    // roll the result onto a shoulder. Hue survives where a per-channel
    // limit would have pushed every channel toward white.
    let strength = max(incident.r, max(incident.g, incident.b));
    return light_rolloff(lit, lit + incident * (0.8 / (1. + 0.5 * strength)));
}
