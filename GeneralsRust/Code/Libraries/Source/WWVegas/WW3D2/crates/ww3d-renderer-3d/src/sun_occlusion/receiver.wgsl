struct ReceiverUniform {
    world_from_clip: mat4x4f,
    rect: vec4f,
    scissor: vec4u,
    toward_sun: vec4f,
}
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var mask: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> receiver: ReceiverUniform;

// Match SunShadowReceivers::world_at, including fractional viewport edges.
fn occluded(pixel: vec2u) -> bool {
    let bounds = receiver.scissor;
    if any(pixel < bounds.xy) || any(pixel - bounds.xy >= bounds.zw) { return false; }
    let uv = (vec2f(pixel) + 0.5 - receiver.rect.xy) / receiver.rect.zw;
    if any(uv < vec2f(0.)) || any(uv >= vec2f(1.)) { return false; }
    let z = textureLoad(depth, pixel, 0);
    if z >= 1. { return false; }
    let world = receiver.world_from_clip * vec4f(2.*uv.x - 1., 1. - 2.*uv.y, z, 1.);
    if world.w <= 0. { return false; }
    return blocked(world.xyz / world.w, receiver.toward_sun.xyz);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= textureDimensions(mask)) { return; }
    textureStore(mask, id.xy, vec4f(select(0., 1., occluded(id.xy))));
}
