struct Camera { view_proj: mat4x4<f32> };
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var shadow: texture_2d<f32>;
@group(1) @binding(1) var shadow_sampler: sampler;

struct ProjectedVertex {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) lift: f32,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>,
           @location(2) lift: f32) -> ProjectedVertex {
    return ProjectedVertex(camera.view_proj * vec4<f32>(position, 1.0), uv, lift);
}

@fragment
fn fs_main(in: ProjectedVertex) -> @location(0) vec4<f32> {
    // queueDecal covers whole terrain cells. Clamping the slightly gray
    // compressed border of ShadowI/ShadowD across the rest of a cell leaves
    // a moving rectangular seam. Fade only the outer half texel to white,
    // the neutral factor for W3D SC_MULTIPLICATIVE, independent of alpha.
    // Filter the authored silhouette in the existing pass. The larger of
    // the screen pixel and the penumbra determines the mip, so high shadows
    // stay soft when zoomed in. Leave a contact band for small terrain steps.
    let dimensions = textureDimensions(shadow, 0);
    let size = vec2<f32>(dimensions);
    let dx = dpdx(in.uv) * size;
    let dy = dpdy(in.uv) * size;
    let lift = max(in.lift - 0.12, 0.0);
    let spread = lift / (lift + 2.0);
    let radius = 1.0 + 0.08 * min(size.x, size.y) * spread;
    // Half a mip of detail bias keeps small authored markings readable.
    let footprint = 0.5 * max(dot(dx, dx), dot(dy, dy));
    let level = min(3.0, 0.5 * log2(max(footprint, radius * radius)));
    let sample_color = textureSampleLevel(shadow, shadow_sampler, in.uv, level);
    if all(dimensions == vec2<u32>(1u)) {
        return sample_color; // WW3D's solid missing-texture diagnostic
    }
    let edge = min(in.uv, vec2<f32>(1.0) - in.uv);
    let texels = edge * size;
    let coverage = smoothstep(0.0, 0.5 * radius, min(texels.x, texels.y))
        * (1.0 - 0.50 * spread);
    return vec4<f32>(mix(vec3<f32>(1.0), sample_color.rgb, coverage), sample_color.a);
}
