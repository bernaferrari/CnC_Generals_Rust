// C++ W3DWater.cpp:1799-1844 (`drawSea`):
// Stage 0 samples the 32-frame animated bump texture (`m_pBumpTexture[m_iBumpFrame]`)
// and standing water albedo modulated with vertex diffuse (`D3DTOP_MODULATE`).
// Stage 1 samples the bump-perturbed reflection texture (`D3DTOP_MODULATE`).

struct Camera {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    position: vec3<f32>,
}

struct SeaParams {
    bump_frame: u32,
    bump_scale: f32,
    reflection_strength: f32,
    _pad: f32,
}

struct WaterVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) alpha: f32,
    @location(4) packed_c: u32,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) alpha: f32,
}

@group(0) @binding(0)
var<uniform> camera: Camera;

@group(1) @binding(0)
var water_texture: texture_2d<f32>;
@group(1) @binding(1)
var water_sampler: sampler;
@group(1) @binding(2)
var bump_texture: texture_2d_array<f32>;
@group(1) @binding(3)
var reflection_texture: texture_2d<f32>;
@group(1) @binding(4)
var reflection_sampler: sampler;
@group(1) @binding(5)
var<uniform> sea: SeaParams;

@vertex
fn vs_main(vertex: WaterVertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = vertex.position;
    out.clip_position = camera.view_proj * vec4<f32>(vertex.position, 1.0);
    out.color = vertex.color;
    out.tex_coords = vertex.tex_coords;
    out.alpha = vertex.alpha;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let frame = i32(sea.bump_frame % 32u);
    let bump = textureSample(bump_texture, water_sampler, in.tex_coords, frame);
    let duv = (bump.rg * 2.0 - vec2<f32>(1.0, 1.0)) * sea.bump_scale;

    // Stage 0: standing water albedo + animated bump ripple luma modulated with vertex diffuse.
    let base = textureSample(water_texture, water_sampler, in.tex_coords + duv);
    let bump_luma = mix(0.88, 1.12, bump.b);
    let stage0 = in.color * base.rgb * bump_luma;

    // Stage 1: bump-perturbed sky/environment reflection modulated with stage 0.
    let refl_uv = clamp(in.tex_coords * 0.25 + duv, vec2<f32>(0.0), vec2<f32>(1.0));
    let refl = textureSample(reflection_texture, reflection_sampler, refl_uv);
    let modulated = stage0 * refl.rgb + refl.rgb * (0.12 * bump.b);
    let rgb = mix(stage0, modulated, clamp(sea.reflection_strength, 0.0, 1.0));
    let alpha = clamp(base.a * in.alpha, 0.0, 1.0);
    return vec4<f32>(rgb, alpha);
}
