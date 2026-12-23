// One world-oriented material shared by hot gas, smoke, steam and dust.
// Coordinates follow each emitter. The field wraps across all three axes.
@group(0) @binding(2) var lattice: texture_3d<f32>;
@group(0) @binding(3) var repeating: sampler;

fn eddy(point: vec3f) -> vec4f {
    return textureSampleLevel(lattice, repeating, point * (1. / 32.), 0.) * 2. - 1.;
}

struct AirRay {
    closest: vec3f,
    axis: vec3f,
    entry: f32,
    length: f32,
    coverage: f32,
    front_depth: f32,
}

// Intersect the actual eye ray with the unit sphere in scaled source
// space. A sloped support and an overhead deck can cut opposite ends of
// the same column. Clip both before evaluating light or extinction.
fn air_ray(input: VertexOutput) -> AirRay {
    // Authored ground films have a plane but no depth. Never allow a
    // grazing view to inflate that plane into a standing cloud.
    if input.local_radius.w <= 0. {
        let xy = input.tex_coord * 2. - 1.;
        let chord = sqrt(saturate(1. - dot(xy, xy)));
        let support = smoothstep(0., 1., min(input.clearance, input.overhead));
        return AirRay(vec3f(xy, 0.), vec3f(0., 0., 1.), chord, 2. * chord, support, 0.);
    }
    let q = input.local_radius.xyz;
    let inv_rate = inverseSqrt(max(1e-16, dot(input.eye_center.xyz, input.eye_center.xyz)));
    let axis = input.eye_center.xyz * inv_rate;
    let along = -dot(q, axis);
    let closest = q + along * axis;
    let chord = sqrt(saturate(1. - dot(closest, closest)));
    var front = chord;
    var back = -chord;
    let center = input.eye_center.w * input.position.w;
    if textureDimensions(opaque_depth).x > 1u {
        back = max(back, -scene_distance(input, center) / inv_rate - along);
    }
    let planes = vec2f(input.clearance, input.overhead);
    let slope = input.planes_axes.xy * inv_rate;
    if any(slope != vec2f(0.)) {
        let cut = -planes / select(vec2f(1.), slope, slope != vec2f(0.)) - along;
        let lower = select(vec2f(back), cut, slope > vec2f(0.));
        let upper = select(vec2f(front), cut, slope < vec2f(0.));
        back = max(back, max(lower.x, lower.y));
        front = min(front, min(upper.x, upper.y));
    }
    let mid = planes + slope * (along + 0.5 * (front + back));
    let support = smoothstep(0., 1., min(mid.x, mid.y));
    let depth = (along + front) * inv_rate;
    return AirRay(closest, axis, front, max(0., front - back), support, depth);
}

fn ray_sample(ray: AirRay, distance: f32) -> vec3f {
    return ray.closest + ray.axis * distance;
}

fn front_depth(input: VertexOutput, distance: f32) -> f32 {
    let center = input.eye_center.w * input.position.w;
    let dz = input.soft_depth.xy * (-sign(input.soft_depth.x) * distance * input.position.w);
    return saturate((center + dz.x) / max(0.0001, 1. + dz.y));
}

fn density_point(input: VertexOutput, distance: f32) -> vec3f {
    return input.local_radius.xyz + input.eye_center.xyz * distance;
}

fn material_seed(phase: vec3f) -> vec3f {
    return vec3f(phase.xy * vec2f(17.3, 13.6), phase.x * 9.8 - phase.z * 3.4);
}
