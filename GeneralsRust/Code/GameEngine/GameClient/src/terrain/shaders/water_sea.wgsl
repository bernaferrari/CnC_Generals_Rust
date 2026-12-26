// C++ W3DWater.cpp:1799-1860 (`drawSea`):
// Stage 0 samples the 32-frame animated bump texture (`m_pBumpTexture[m_iBumpFrame]`)
// and standing water albedo modulated with vertex diffuse (`D3DTOP_MODULATE`).
// Stage 1 samples the bump-perturbed reflection texture using screen-space
// projected coordinates (`CV_TEXPROJ_0`, W3DWater.cpp:1854-1859) so there are
// zero seams across the tiled water patches.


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
    @location(5) depth: f32,
}

struct VertexOutput {
    @invariant @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) alpha: f32,
    @location(4) proj_clip: vec4<f32>,
    @location(5) fog_factor: f32,
    @location(6) depth: f32,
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
@group(1) @binding(6)
var mirror_texture: texture_2d<f32>;

@vertex
fn vs_main(vertex: WaterVertex) -> VertexOutput {
    var out: VertexOutput;
    let clip = camera.view_proj * vec4<f32>(vertex.position, 1.0);
    out.world_position = vertex.position;
    out.clip_position = clip;
    out.proj_clip = clip;
    out.color = water_diffuse(vertex.color);
    out.tex_coords = vertex.tex_coords;
    out.alpha = vertex.alpha;
    out.depth = vertex.depth;
    out.fog_factor = 0.0;
    let fog_span = camera.fog_range.y - camera.fog_range.x;
    if (fog_span > 0.0) {
        let fog_distance = distance(camera.position.xyz, vertex.position);
        out.fog_factor = clamp((fog_distance - camera.fog_range.x) / fog_span, 0.0, 1.0);
    }
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let flags = i32(camera.position.w);
    var swell = vec3f(0.0);
    var flow = vec3f(0.);
    var col = vec4f(in.depth, 0., 1., 0.);
    col = flash_column(in.world_position, in.depth);
    swell = water_swell(in.world_position.xz, select(0.0, camera.time, (flags & 8) != 0));
    flow = water_flow(in.world_position, col.x, swell);
    swell = vec3f(swell.xy - 0.047 * flow.xy, swell.z);
    let t = select(0.0, camera.time, (flags & 8) != 0);
    let p = in.world_position.xz;
    var surface = wind_sea(p, t, swell, flow);
    var churn = 0.0;
    if (ground_memory_params.size.x > 0.0) {
        churn = ground_memory_at(p).b;
        surface.slope += 0.6 * churn * vec2f(sin(dot(p, vec2f(0.41, 0.23)) - t * 5.3),
                                             sin(dot(p, vec2f(-0.19, 0.47)) - t * 4.1));
    }
    let bent = water_refracted_depth(col.x, in.world_position, surface.slope);
    var water = living_water(WaterPoint(in.world_position, in.color, col.x, bent,
        water_bank(in.world_position, col.x), saturate(churn + 0.6 * flow.z), t), surface);
    // Ships and shore mirrored in the swell.
    let at = in.proj_clip.xy / max(abs(in.proj_clip.w), 1e-4);
    let uv = vec2f(at.x * 0.5 + 0.5, 0.5 + at.y * 0.5) + surface.slope * vec2f(0.05, -0.05);
    let margin = min(uv, 1.0 - uv);
    let mirror = textureSample(mirror_texture, reflection_sampler, saturate(uv))
               * smoothstep(0.0, 0.04, min(margin.x, margin.y));
    water = vec4f(mix(water.rgb, mirror.rgb, 0.42 * mirror.a), water.a);
    var rgb = flash_water(water.rgb, col);
    if (camera.fog_range.y > camera.fog_range.x) { rgb = mix(rgb, camera.fog_color.rgb, in.fog_factor); }
    return vec4f(rgb, water.a * col.z);
}
