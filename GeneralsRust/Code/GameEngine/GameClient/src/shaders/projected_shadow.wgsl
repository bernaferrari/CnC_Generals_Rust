struct Camera { view_proj: mat4x4<f32> };
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var shadow: texture_2d<f32>;
@group(1) @binding(1) var shadow_sampler: sampler;

struct ProjectedVertex {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>) -> ProjectedVertex {
    return ProjectedVertex(camera.view_proj * vec4<f32>(position, 1.0), uv);
}

@fragment
fn fs_main(in: ProjectedVertex) -> @location(0) vec4<f32> {
    // queueDecal covers whole terrain cells. Clamping the slightly gray
    // compressed border of ShadowI/ShadowD across the rest of a cell leaves
    // a moving rectangular seam. Fade only the outer half texel to white,
    // the neutral factor for W3D SC_MULTIPLICATIVE, independent of alpha.
    let sample_color = textureSample(shadow, shadow_sampler, in.uv);
    let dimensions = textureDimensions(shadow, 0);
    if all(dimensions == vec2<u32>(1u)) {
        return sample_color; // WW3D's solid missing-texture diagnostic
    }
    let edge = min(in.uv, vec2<f32>(1.0) - in.uv);
    let texels = edge * vec2<f32>(dimensions);
    let coverage = smoothstep(0.0, 0.5, min(texels.x, texels.y));
    return vec4<f32>(mix(vec3<f32>(1.0), sample_color.rgb, coverage), sample_color.a);
}
