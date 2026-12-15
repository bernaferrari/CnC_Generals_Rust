struct ScatterLight {
    center_inv_range: vec4f,
    rgb: vec4f,
};

struct ParticleUniforms {
    view_matrix: mat4x4<f32>,
    projection_matrix: mat4x4<f32>,
    camera_position: vec3<f32>,
    time: f32,
    screen_size: vec2<f32>,
    particle_count: u32,
    source_z_up: u32,
    lights: array<ScatterLight, 4>,
};

@group(0) @binding(0)
var<uniform> uniforms: ParticleUniforms;

// The same world lights reach soot, dust and airborne grit. Evaluate
// attenuation after interpolation so a small source can light a large puff.
fn incident(pos: vec3f) -> vec3f {
    var energy = vec3f(0.);
    for (var i = 0u; i < 4u; i++) {
        let light = uniforms.lights[i];
        if light.center_inv_range.w == 0. { break; }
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
