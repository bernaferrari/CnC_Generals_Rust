// A single rigid triangle exercises the same receiver pass as hardware rays.
struct Triangle {
    a: vec4f,
    b: vec4f,
    c: vec4f,
}
@group(0) @binding(3) var<uniform> triangle: Triangle;

fn blocked(origin: vec3f, toward_sun: vec3f) -> bool {
    let e1 = triangle.b.xyz - triangle.a.xyz;
    let e2 = triangle.c.xyz - triangle.a.xyz;
    let p = cross(toward_sun, e2);
    let det = dot(e1, p);
    if abs(det) < 1e-7 { return false; }
    let delta = origin - triangle.a.xyz;
    let q = cross(delta, e1);
    let u = dot(delta, p) / det;
    let v = dot(toward_sun, q) / det;
    let t = dot(e2, q) / det;
    return u >= 0. && v >= 0. && u + v <= 1. && t > 0.;
}
