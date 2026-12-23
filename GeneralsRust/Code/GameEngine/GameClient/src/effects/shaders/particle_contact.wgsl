// Read opaque geometry in the same pixel as the sprite, including roofs,
// ridges and rubble. A 1x1 binding selects the terrain-only fallback.
@group(0) @binding(1) var opaque_depth: texture_depth_2d;

fn scene_distance(input: VertexOutput, depth: f32) -> f32 {
    let scene = textureLoad(opaque_depth, vec2i(input.position.xy), 0);
    let params = input.soft_depth;
    // From z_ndc = (A*z+B)/(C*z+D), using the reciprocal clip W.
    let rate = max(1e-8, abs(params.x - scene * params.y) * input.position.w);
    return (scene - depth) / rate;
}

fn contact(input: VertexOutput, depth: f32) -> f32 {
    let terrain = smoothstep(0.0, 1.0, min(input.clearance, input.overhead));
    let params = input.soft_depth;
    if params.z <= 0.0 || textureDimensions(opaque_depth).x == 1u {
        return terrain;
    }
    let gap = scene_distance(input, depth);
    return min(terrain, smoothstep(0.0, params.z, gap));
}
