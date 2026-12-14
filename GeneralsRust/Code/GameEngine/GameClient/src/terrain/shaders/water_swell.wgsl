// Continuous across patch boundaries and independent of the camera. Long
// oblique waves bend the original texture coordinates. The shorter pair
// shifts the balance between crossing ripples without rotating the shore.
fn water_swell(p: vec2f, time: f32) -> vec3f {
    let phase = p.x * vec4f(0.013, -0.007, 0.041, -0.029)
              + p.y * vec4f(0.005, 0.019, 0.023, 0.052)
              + time * vec4f(-0.21, 0.28, -0.47, 0.58);
    let long_wave = sin(phase.xy);
    let chop = sin(phase.zw + long_wave.yx * 1.3);
    return vec3f(long_wave * 0.137 + chop * 0.039,
                 0.5 + dot(chop, vec2f(0.15, 0.09)) + long_wave.x * 0.11);
}

// Rotate the secondary sample so prominent diagonals do not line up
// with the same features in the original tile.
fn crossing_uv(uv: vec2f, swell: vec3f) -> vec2f {
    return vec2f(dot(uv, vec2f(0.62, -0.47)), dot(uv, vec2f(0.47, 0.62)))
        - swell.yx + vec2f(0.38, 0.71);
}
