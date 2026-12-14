// Live water overlay. Group 0 is the same camera uniform as terrain
// (view_proj first). Group 1 is a single standing-water albedo if the
// pipeline created it; the host binds TWWater01 or a teal 1x1 fallback.
// Do not declare bindings 1-7 on group 0 — those are never created.

struct Camera {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    position: vec4<f32>,
    time: f32,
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

// C++ flat/trapezoid water pixel shader (setupFlatWaterShader /
// m_trapezoidWaterPixelShader, W3DWater.cpp): color = vertex diffuse * texture
// RGB (plus sparkle*noise in the trapezoid shader, handled by water_river.wgsl);
// alpha = vertex diffuse alpha * texture alpha. No fresnel, no alpha floor —
// WaterTransparency opacity comes from the ini waterDiffuse alpha byte.
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // C++ trapezoid pixel shader `mul r0, v0, t0`: vertex diffuse modulates
    // the sampled water texture in rgb AND alpha. No shader-side fallback
    // colour — a missing texture is a host binding decision, never a palette.
    let tex = textureSample(water_texture, water_sampler, in.tex_coords);
    var rgb = in.color * tex.rgb;
    let flags = i32(camera.position.w);
    if ((flags & 4) != 0) {
        let t = select(0.0, camera.time, (flags & 8) != 0);
        let swell = water_swell(in.world_position.xz, t);
        let cross_wave = textureSample(water_texture, water_sampler, crossing_uv(in.tex_coords, swell));
        rgb = mix(rgb, in.color * cross_wave.rgb, swell.z);
        let p = in.world_position.xz * 0.31 + swell.xy * 5.0;
        let bend = sin(p.y + t) + sin(0.73 * p.x - t);
        let caustic = abs(sin(p.x + bend) + cos(p.y - bend * 0.65));
        let resolve = 1.0 - smoothstep(0.3, 1.25, length(fwidth(p)));
        rgb += in.color * (0.105 * resolve * (1.0 - smoothstep(0.0, 0.24, caustic)));
    }
    let alpha = clamp(tex.a * in.alpha, 0.0, 1.0);
    return vec4<f32>(rgb, alpha);
}

// C++ BaseHeightMap.cpp:2456 (`renderShoreLines`): writes ONLY to destination
// alpha (`D3DCOLORWRITEENABLE_ALPHA`) so shoreline tiles never paint blue RGB
// squares onto dry beach sand.
@fragment
fn fs_shoreline_alpha(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, clamp(in.alpha, 0.0, 1.0));
}
