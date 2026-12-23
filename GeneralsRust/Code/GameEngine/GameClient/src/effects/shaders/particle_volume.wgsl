// One world-oriented material shared by hot gas, smoke, steam and dust.
// Coordinates follow each emitter. The field wraps across all three axes.
@group(0) @binding(2) var lattice: texture_3d<f32>;
@group(0) @binding(3) var repeating: sampler;

fn eddy(point: vec3f) -> vec4f {
    return textureSampleLevel(lattice, repeating, point * (1. / 32.), 0.) * 2. - 1.;
}

struct AirRay {
    entry: f32,
    length: f32,
    coverage: f32,
}

// Distances run from the near face toward the far face in units of radius.
// A wall halfway through a lobe receives half the column, and a wall in
// front receives none. Ground and ceiling clearance come from simulation.
fn air_ray(input: VertexOutput, r2: f32) -> AirRay {
    let chord = sqrt(saturate(1. - r2));
    var far = chord;
    let radius = input.local_radius.w;
    if radius > 0. && textureDimensions(opaque_depth).x > 1u {
        let center = input.eye_center.w * input.position.w;
        far = min(chord, scene_distance(input, center) / radius);
    }
    let support = smoothstep(0., 1., min(input.clearance, input.overhead));
    return AirRay(chord, max(0., chord + far), support);
}

fn density_point(input: VertexOutput, distance: f32) -> vec3f {
    return input.local_radius.xyz + input.eye_center.xyz * distance;
}

fn material_seed(phase: vec3f) -> vec3f {
    return vec3f(phase.xy * vec2f(17.3, 13.6), phase.x * 9.8 - phase.z * 3.4);
}
