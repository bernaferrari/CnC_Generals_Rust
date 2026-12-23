struct ParticleUniforms {
    view_matrix: mat4x4<f32>,
    projection_matrix: mat4x4<f32>,
    camera_position: vec3<f32>,
    time: f32,
    screen_size: vec2<f32>,
    particle_count: u32,
    source_z_up: u32,
    pulses: SurfacePulses,
    sunlight: vec4f,
};

@group(0) @binding(0)
var<uniform> uniforms: ParticleUniforms;

// The same world lights reach soot, dust and airborne grit. Evaluate
// attenuation after interpolation so a small source can light a large puff.
fn incident(pos: vec3f) -> vec3f {
    var energy = vec3f(0.);
    let cell = pulse_cell(pos.xy);
    var mask = uniforms.pulses.cells[cell / 4u][cell % 4u];
    while (mask != 0u) {
        let i = countTrailingZeros(mask);
        mask &= mask - 1u;
        let light = uniforms.pulses.lights[i];
        let delta = (pos - light.center_inv_range.xyz) * light.center_inv_range.w;
        let falloff = saturate(1. - dot(delta, delta));
        energy += light.rgb.xyz * falloff * falloff * (0.85 + 0.95 * falloff * falloff);
    }
    return energy / (1. + energy);
}

// Overlapping wisps accumulate optical depth. Illumination changes
// scattered color, while opacity depends only on the amount of soot.
fn smoke_coverage(thickness: f32) -> f32 {
    return 1. - exp2(-1.23 * max(0., thickness));
}
