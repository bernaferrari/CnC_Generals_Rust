// Road overlay shader (W3DRoadBuffer.cpp RoadType::applyTexture + GRADIENT_MODULATE).
// Live terrain path records these draws through `record_road_draws`.
// Bind group 0 = camera. Bind group 1 = road albedo + repeat sampler.


struct RoadVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) road_width: f32,
    @location(4) packed_diffuse: u32,
}

struct TankTrackVertex {
    @location(0) position: vec3<f32>,
    @location(1) diffuse: u32,
    @location(2) tex_coords: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) tex_coords: vec2<f32>,
    @location(2) road_width: f32,
    @location(3) world_xz: vec2f,
}


@group(1) @binding(0)
var road_texture: texture_2d<f32>;
@group(1) @binding(1)
var road_sampler: sampler;

@vertex
fn vs_main(vertex: RoadVertex) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(vertex.position, 1.0);
    out.world_xz = vertex.position.xz;
    out.color = vertex.color;
    out.tex_coords = vertex.tex_coords;
    out.road_width = vertex.road_width;
    return out;
}

@vertex
fn vs_tank_track(vertex: TankTrackVertex) -> VertexOutput {
    let diffuse = vertex.diffuse;
    return VertexOutput(
        camera.view_proj * vec4<f32>(vertex.position.xzy, 1.0),
        vec3<f32>(f32((diffuse >> 16u) & 255u), f32((diffuse >> 8u) & 255u), f32(diffuse & 255u)) / 255.0,
        vertex.tex_coords,
        f32(diffuse >> 24u) / 255.0,
        vertex.position.xy,
    );
}

fn fs_main_color(in: VertexOutput) -> vec4f {
    // C++ SC_ALPHA_DETAIL GRADIENT_MODULATE: vertex lighting * texture.
    // Overlay VB already stores W3DRoadBuffer do_road_dynamic_light in color;
    // road_width remains the edge/coverage alpha (0..1).
    // Unlit bake (diffuse=0) or a missing/black albedo would otherwise draw
    // pitch-black strips. Floor lighting and substitute gravel if the sample
    // has no chroma/luma (INI miss / 2x2 black).
    let tex = textureSample(road_texture, road_sampler, in.tex_coords);
    let tex_luma = dot(tex.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let gravel = vec3<f32>(0.47, 0.43, 0.37);
    let albedo = select(tex.rgb, gravel, tex_luma < 0.04);
    let lit = max(in.color, vec3<f32>(0.35));
    let alpha = clamp(in.road_width, 0.0, 1.0) * tex.a;
    return vec4<f32>(lit * albedo, alpha);
}

fn fs_texture_diffuse_color(in: VertexOutput) -> vec4f {
    // Authored roads, scorches, bibs and tracks modulate texture by diffuse
    // and coverage. Missing bib art keeps the stand-in tint and alpha.
    let tex = textureSample(road_texture, road_sampler, in.tex_coords);
    return tex * vec4<f32>(in.color, in.road_width);
}

// Fixed world coordinates keep the aggregate continuous across road bends.
fn road_detail(color: vec4f, p: vec2f) -> vec4f {
    let scale = length(fwidth(p));
    if ((u32(camera.position.w) & 4u) == 0u) { return color; }
    let grit = surface_noise(p * 2.1) * (1.0 - smoothstep(0.18, 0.52, scale));
    let wear = surface_noise(p * 0.28) * (1.0 - smoothstep(0.6, 2.0, scale));
    var tint = vec3f(1.0);
    if ((u32(camera.position.w) & 16u) != 0u) {
        let dim = 1.0 - smoothstep(0.22, 0.72, max(color.r, color.g));
        tint += vec3f(-0.035, 0.045, 0.13) * dim;
    }
    return vec4f(color.rgb * tint * (1.0 + 0.17 * grit + 0.085 * wear), color.a);
}

@fragment
fn fs_scorch(in: VertexOutput) -> @location(0) vec4f {
    let soot = fs_texture_diffuse_color(in);
    let scale = length(fwidth(in.world_xz));
    if ((u32(camera.position.w) & 4u) == 0u) { return soot; }
    // BaseHeightMap uses a 3x3 atlas with half-tile gutters. Keep each
    // mark inside its authored coverage even on a sloping receiver.
    let uv = in.tex_coords * 4.0 - 0.5;
    let p = uv - 1.5 * round(uv / 1.5);
    let ash = surface_noise(in.world_xz * 1.3) * (1.0 - smoothstep(0.24, 0.8, scale));
    let fracture = surface_noise(in.world_xz * 0.47);
    let r = length(p) + 0.032 * fracture + 0.014 * ash;
    let bowl = 1.0 - smoothstep(0.06, 0.32, r);
    let rim = 1.0 - smoothstep(0.012, 0.084, abs(r - 0.32));
    let light = dot(p, vec2f(-1.7, 2.2));
    // A charred core with an uneven ridge of pale ejecta. Keep the
    // damaged footprint fixed in the world as the viewer zooms.
    let cracks = (1.0 - smoothstep(0.01, 0.065, abs(fracture + ash * 0.23)))
        * (1.0 - smoothstep(0.28, 1.2, scale));
    let relief = 1.0 - bowl * (0.31 + 0.24 * cracks)
        + rim * (0.21 * light + 0.16 * smoothstep(0.04, 0.36, ash)) + 0.30 * ash;
    let edge = smoothstep(0.22, 0.46, r);
    return vec4f(soot.rgb * relief, soot.a * (1.0 - edge * (0.24 + 0.42 * fracture)));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return fs_main_color(in);
}

@fragment
fn fs_main_placement(in: VertexOutput) -> @location(0) vec4<f32> {
    return apply_placement(road_detail(fs_main_color(in), in.world_xz), in.world_xz);
}

@fragment
fn fs_texture_diffuse(in: VertexOutput) -> @location(0) vec4<f32> {
    return fs_texture_diffuse_color(in);
}

@fragment
fn fs_texture_diffuse_placement(in: VertexOutput) -> @location(0) vec4<f32> {
    return apply_placement(road_detail(fs_texture_diffuse_color(in), in.world_xz), in.world_xz);
}

// Preserve the original track sequence, UV direction and clock-driven fade.
// Vary contact in world space so the tread stays planted as the camera pans.
@fragment
fn fs_track(in: VertexOutput) -> @location(0) vec4f {
    let mark = fs_texture_diffuse_color(in);
    if ((u32(camera.position.w) & 4u) == 0u) { return mark; }
    let span = length(fwidth(in.world_xz));
    let soil = surface_noise(in.world_xz*1.7) * (1.0 - smoothstep(0.24,0.82,span));
    let across = abs(fract(in.tex_coords.x) - 0.5);
    let shoulder = smoothstep(0.27,0.5,across);
    let pressure = (1.0 - 0.16*shoulder) * (1.0 + soil*0.36);
    return vec4f(mark.rgb*(0.96 + 0.13*soil), saturate(mark.a*pressure));
}

// Resolve individual crystal arms only when the projected flake is large
// enough. Preserve the image's total coverage at normal camera distances.
@fragment
fn fs_snow(in: VertexOutput) -> @location(0) vec4f {
    let flake = fs_texture_diffuse_color(in);
    if ((u32(camera.position.w) & 4u) == 0u) { return flake; }
    let p = in.tex_coords - 0.5;
    let pixel = max(0.001,length(fwidth(p)));
    let resolve = 1.0 - smoothstep(0.064,0.24,pixel);
    let q = abs(p);
    let arm = min(q.y,abs(dot(q,vec2f(0.8660254,-0.5))));
    let crystal = 1.0 - smoothstep(0.015,0.025 + pixel,arm);
    let edge = smoothstep(0.17,0.50,length(p));
    let detail = (1.0 - crystal)*edge*resolve;
    return vec4f(flake.rgb*(1.0 + 0.12*crystal*resolve),flake.a*(1.0 - 0.58*detail));
}
