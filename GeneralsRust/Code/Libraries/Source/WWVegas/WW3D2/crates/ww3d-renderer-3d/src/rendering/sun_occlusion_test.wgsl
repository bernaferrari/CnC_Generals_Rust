// A single rigid triangle is enough to prove the frame contract. Production
// implementations can replace this intersection with an acceleration structure.
struct Scene {
    world_from_clip: mat4x4f,
    rect: vec4f,
    toward_sun: vec4f,
    a: vec4f,
    b: vec4f,
    c: vec4f,
}
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var mask: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> scene: Scene;

fn blocked(origin: vec3f) -> bool {
    let e1 = scene.b.xyz - scene.a.xyz;
    let e2 = scene.c.xyz - scene.a.xyz;
    let p = cross(scene.toward_sun.xyz, e2);
    let det = dot(e1, p);
    if abs(det) < 1e-7 { return false; }
    let delta = origin - scene.a.xyz;
    let q = cross(delta, e1);
    let u = dot(delta, p) / det;
    let v = dot(scene.toward_sun.xyz, q) / det;
    let t = dot(e2, q) / det;
    return u >= 0. && v >= 0. && u + v <= 1. && t > 0.;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= textureDimensions(mask)) { return; }
    let uv = (vec2f(id.xy) + 0.5 - scene.rect.xy) / scene.rect.zw;
    let z = textureLoad(depth, id.xy, 0);
    var hit = false;
    if z < 1. && all(uv >= vec2f(0.)) && all(uv < vec2f(1.)) {
        let world = scene.world_from_clip * vec4f(2.*uv.x - 1., 1. - 2.*uv.y, z, 1.);
        if world.w > 0. { hit = blocked(world.xyz / world.w); }
    }
    textureStore(mask, id.xy, vec4f(select(0., 1., hit)));
}
