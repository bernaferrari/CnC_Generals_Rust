// Terrain Shader for Command & Conquer Generals
// Handles terrain rendering with multi-texturing support

struct Camera {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    position: vec4<f32>,
    time: f32,
    grid_x: f32,
    grid_z: f32,
    grid_step: f32,
    fog_color: vec4<f32>,
    fog_range: vec4<f32>,
    grid_footprint: vec4<f32>,
    grid_tiles: array<vec4<u32>, 4>,
    grid_row: vec4<f32>,
}
struct TerrainVertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) blend_indices: vec4<u32>,
    @location(4) blend_weights: vec4<f32>,
    @location(5) color: vec4<f32>,
    @location(6) blend_tex_coords: vec2<f32>,
    @location(7) blend_texture_slot: u32,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) blend_weights: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) fog_factor: f32,
    // Bound texture-class slot of each blend weight; the four corners of a
    // cell carry the same slots (sorted by slot), so flat is exact.
    @location(6) @interpolate(flat) blend_indices: vec4<u32>,
    @location(7) blend_tex_coords: vec2<f32>,
    @location(8) @interpolate(flat) blend_texture_slot: u32,
}

@group(0) @binding(0)
var<uniform> camera: Camera;

@group(1) @binding(0)
var terrain_texture_0: texture_2d<f32>;
@group(1) @binding(1)
var terrain_texture_1: texture_2d<f32>;
@group(1) @binding(2)
var terrain_texture_2: texture_2d<f32>;
@group(1) @binding(3)
var terrain_texture_3: texture_2d<f32>;
@group(1) @binding(4)
var terrain_texture_4: texture_2d<f32>;
@group(1) @binding(5)
var terrain_texture_5: texture_2d<f32>;
@group(1) @binding(6)
var terrain_texture_6: texture_2d<f32>;
@group(1) @binding(7)
var terrain_texture_7: texture_2d<f32>;
@group(1) @binding(8)
var terrain_texture_8: texture_2d<f32>;
@group(1) @binding(9)
var terrain_texture_9: texture_2d<f32>;
@group(1) @binding(10)
var terrain_texture_10: texture_2d<f32>;
@group(1) @binding(11)
var terrain_texture_11: texture_2d<f32>;
@group(1) @binding(12)
var terrain_texture_12: texture_2d<f32>;
@group(1) @binding(13)
var terrain_texture_13: texture_2d<f32>;
@group(1) @binding(14)
var terrain_texture_14: texture_2d<f32>;
@group(1) @binding(15)
var terrain_texture_15: texture_2d<f32>;
@group(1) @binding(16)
var terrain_sampler: sampler;

@vertex
fn vs_main(vertex: TerrainVertex) -> VertexOutput {
    var out: VertexOutput;
    
    let world_position = vertex.position;
    out.world_position = world_position;
    out.clip_position = camera.view_proj * vec4<f32>(world_position, 1.0);
    out.normal = vertex.normal;
    out.tex_coords = vertex.tex_coords;
    out.blend_weights = vertex.blend_weights;
    out.blend_indices = vertex.blend_indices;
    out.blend_tex_coords = vertex.blend_tex_coords;
    out.blend_texture_slot = vertex.blend_texture_slot;
    // C++ HeightMap VB `diffuse` already includes doTheDynamicLight.
    out.color = vertex.color;
    // DX8Wrapper sets FOGVERTEXMODE=LINEAR and enables range fog when supported.
    // Compute on vertices so raster interpolation follows that original phase.
    out.fog_factor = 0.0;
    let fog_span = camera.fog_range.y - camera.fog_range.x;
    if (fog_span > 0.0) {
        let fog_distance = distance(camera.position.xyz, world_position);
        out.fog_factor = clamp((fog_distance - camera.fog_range.x) / fog_span, 0.0, 1.0);
    }
    
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return shade_terrain(in);
}

@fragment
fn fs_extra_blend(in: VertexOutput) -> @location(0) vec4<f32> {
    // C++ TerrainTex.cpp uploads ground RGB with opaque A1. The extra blend
    // samples that atlas and takes coverage from the authored vertex alpha.
    return vec4<f32>(shade_terrain(in).rgb, in.color.a);
}

fn shade_terrain(in: VertexOutput) -> vec4<f32> {
    let weight_sum = in.blend_weights.x + in.blend_weights.y + in.blend_weights.z + in.blend_weights.w;
    let blend = select(in.blend_weights, vec4<f32>(1.0, 0.0, 0.0, 0.0), weight_sum <= 0.0);
    // Explicit gradients keep sampling valid inside the slot switch
    // (non-uniform control flow).
    let ddx = dpdx(in.tex_coords);
    let ddy = dpdy(in.tex_coords);
    let blend_ddx = dpdx(in.blend_tex_coords);
    let blend_ddy = dpdy(in.blend_tex_coords);
    // Single-material tiles normally use the first weight. Keep that
    // sample out of the loop while retaining the blend's summation order.
    var final_color = vec4<f32>(0.0);
    if (blend.x > 0.0) {
        let is_blend = in.blend_texture_slot == 0u;
        let uv = select(in.tex_coords, in.blend_tex_coords, is_blend);
        let dx = select(ddx, blend_ddx, is_blend);
        let dy = select(ddy, blend_ddy, is_blend);
        final_color = sample_slot(in.blend_indices.x, uv, dx, dy) * blend.x;
    }
    if any(blend.yzw > vec3<f32>(0.0)) {
        for (var i = 1u; i < 4u; i = i + 1u) {
            let w = blend[i];
            if (w > 0.0) {
                let is_blend = i == in.blend_texture_slot;
                let uv = select(in.tex_coords, in.blend_tex_coords, is_blend);
                let dx = select(ddx, blend_ddx, is_blend);
                let dy = select(ddy, blend_ddy, is_blend);
                final_color = final_color + sample_slot(in.blend_indices[i], uv, dx, dy) * w;
            }
        }
    }

    // C++ HeightMap.cpp:1889/1980-2001 — doCloud = UseCloudMap && !NIGHT,
    // noise/lightmap = UseLightMap. Packed in camera.position.w as bit0/bit1.
    // Sample smooth low-frequency interpolated value noise rather than raw
    // per-fragment white noise so clouds drift softly and mountains never
    // strobe or shimmer while the camera moves.
    let mode = i32(camera.position.w + 0.5);
    if ((mode & 1) != 0) {
        let cloud_uv = in.world_position.xz * 0.004 + vec2<f32>(camera.time * -0.025, camera.time * -0.035);
        let cloud = 0.80 + 0.20 * smooth_fbm(cloud_uv);
        final_color = vec4<f32>(final_color.rgb * cloud, final_color.a);
    }
    if ((mode & 2) != 0) {
        let noise_uv = in.world_position.xz * 0.015;
        let noise = 0.90 + 0.10 * smooth_value_noise(noise_uv + vec2<f32>(17.0, 9.0));
        final_color = vec4<f32>(final_color.rgb * noise, final_color.a);
    }

    // Modulate by baked vb.diffuse (doTheDynamicLight). Do not fake-N·L again.
    var lit_color = vec4<f32>(final_color.rgb * in.color.rgb, final_color.a * in.color.a);
    // SceneClass defaults FogEnabled=false. The receiving visual admits a
    // nonzero range explicitly; a color alone never enables terrain fog.
    // DX8 linear range fog: original color weight=(end-distance)/(end-start).
    let fog_span = camera.fog_range.y - camera.fog_range.x;
    if (fog_span > 0.0) {
        let fog_factor = in.fog_factor;
        lit_color = vec4<f32>(mix(lit_color.rgb, camera.fog_color.rgb, fog_factor), lit_color.a);
    }
    // Terrain only. Roads, buildings, units and the ghost draw over this
    // material. Derivatives keep strokes stable as the camera tilts or zooms.
    if (camera.grid_step > 0.0) {
        let delta = in.world_position.xz - vec2f(camera.grid_x, camera.grid_z);
        let grid = vec2f(delta.x + delta.y, delta.x - delta.y) / camera.grid_step;
        let cell = round(grid);
        let uv = abs(grid - cell);
        let aa = clamp(fwidth(grid), vec2f(0.001), vec2f(0.16));
        // A single fine seam separates adjoining diamonds. No empty gutters.
        let edge = min((0.5 - uv.x) / aa.x, (0.5 - uv.y) / aa.y);
        let seam = 1.0 - smoothstep(0.05, 0.88, edge);
        let freehand = camera.fog_range.z == 0. && camera.grid_row.z > 1.;
        let tile_center = vec2f(cell.x + cell.y, cell.x - cell.y) * (0.5 * camera.grid_step);
        let local = select(tile_center, delta, freehand);
        let basis = camera.grid_footprint.zw;
        // Project to the closest member of the drag preview without a loop.
        let stride = camera.grid_row.xy;
        let site = clamp(round(dot(local, stride) / max(dot(stride, stride), 1.0)),
                         0., max(0., camera.grid_row.z - 1.));
        let relative = local - site * stride;
        let offset = abs(vec2f(dot(relative, vec2f(basis.x, -basis.y)), dot(relative, basis.yx)));
        let margin = offset - camera.grid_footprint.xy;
        let outside = max(margin.x, margin.y);
        let dragging = camera.grid_row.z > 1.;
        let valid = select(camera.fog_range.z > 0.,
            (u32(camera.grid_row.w) & (1u << u32(site))) != 0u, dragging);
        let footprint_tile = outside < 3.0 && camera.fog_range.z != 1.;
        // Keep one continuous field around the footprint. The half-span
        // follows the building size with a minimum two-cell context band.
        let pitch = camera.grid_step * 0.707107;
        let extent = camera.grid_footprint.xy;
        let surround = max(extent, vec2f(2. * pitch));
        let band = max(margin.x - surround.x, margin.y - surround.y);
        let fade = 1.0 - smoothstep(-0.9 * pitch, 0.65 * pitch, band);
        let coord = vec2u(clamp(cell + vec2f(7.), vec2f(0.), vec2f(14.)));
        let bits = camera.grid_tiles[coord.y / 4u][coord.y % 4u];
        let surveyed = all(abs(cell) <= vec2f(7.)) && camera.fog_range.z != 1.;
        let state = select(0u, (bits >> (2u * coord.x)) & 3u, surveyed);
        let bright = smoothstep(0.35, 0.74, dot(lit_color.rgb, vec3f(0.24, 0.62, 0.14)));
        let stone = mix(vec3f(0.88, 0.88, 0.83), vec3f(0.28, 0.30, 0.32), bright);
        let blocked = select(state == 2u, !valid, footprint_tile);
        let color = select(vec3f(0.03, 0.76, 0.11), vec3f(0.72, 0.035, 0.018), blocked);
        let guide = select(stone, color, blocked || footprint_tile);
        let opacity = select(select(0.28, 0.45, state == 1u), 0.65, blocked);
        let fill = mix(lit_color.rgb, guide, select(opacity, 0.73, footprint_tile));
        let inked = mix(fill, vec3f(0.025, 0.036, 0.034), 0.56 * seam);
        var tinted = mix(lit_color.rgb, inked, fade);
        if freehand {
            // Preserve sub-cell spacing and facing without a tiled surround.
            let feather = max(length(aa) * pitch, 0.5);
            let interior = 1.0 - smoothstep(-feather, feather, outside);
            let border = 1.0 - smoothstep(0., 1.5 * feather, abs(outside));
            tinted = mix(lit_color.rgb, color, 0.38 * interior + 0.55 * border);
        }
        // A shared row continues beyond the footprint. Keep the alignment
        // cue on the ground, visible between sites but clear of the model.
        let row = camera.fog_range.w;
        if abs(row) >= 3.0 {
            let along = select(grid.y, grid.x, row > 0.);
            let across = select(grid.x, grid.y, row > 0.);
            let width = select(aa.x, aa.y, row > 0.);
            let stroke = 1.0 - smoothstep(0.0, 1.65 * width, abs(across));
            let reach = clamp(abs(row) + 1.0, 6.0, 14.0);
            let ends = 1.0 - smoothstep(reach - 2.0, reach, abs(along));
            let ink = mix(vec3f(0.52, 0.97, 1.0), vec3f(0.02, 0.31, 0.39), bright);
            tinted = mix(tinted, ink, stroke * ends * smoothstep(0., 5., outside) * 0.88);
        }
        lit_color = vec4f(tinted, lit_color.a);
    }
    return lit_color;
}

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn smooth_value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn smooth_fbm(p: vec2<f32>) -> f32 {
    let n0 = smooth_value_noise(p);
    let n1 = smooth_value_noise(p * 2.03 + vec2<f32>(31.4, 17.8));
    return n0 * 0.65 + n1 * 0.35;
}

fn sample_slot(slot: u32, uv: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> vec4<f32> {
    switch slot {
        case 1u: { return textureSampleGrad(terrain_texture_1, terrain_sampler, uv, ddx, ddy); }
        case 2u: { return textureSampleGrad(terrain_texture_2, terrain_sampler, uv, ddx, ddy); }
        case 3u: { return textureSampleGrad(terrain_texture_3, terrain_sampler, uv, ddx, ddy); }
        case 4u: { return textureSampleGrad(terrain_texture_4, terrain_sampler, uv, ddx, ddy); }
        case 5u: { return textureSampleGrad(terrain_texture_5, terrain_sampler, uv, ddx, ddy); }
        case 6u: { return textureSampleGrad(terrain_texture_6, terrain_sampler, uv, ddx, ddy); }
        case 7u: { return textureSampleGrad(terrain_texture_7, terrain_sampler, uv, ddx, ddy); }
        case 8u: { return textureSampleGrad(terrain_texture_8, terrain_sampler, uv, ddx, ddy); }
        case 9u: { return textureSampleGrad(terrain_texture_9, terrain_sampler, uv, ddx, ddy); }
        case 10u: { return textureSampleGrad(terrain_texture_10, terrain_sampler, uv, ddx, ddy); }
        case 11u: { return textureSampleGrad(terrain_texture_11, terrain_sampler, uv, ddx, ddy); }
        case 12u: { return textureSampleGrad(terrain_texture_12, terrain_sampler, uv, ddx, ddy); }
        case 13u: { return textureSampleGrad(terrain_texture_13, terrain_sampler, uv, ddx, ddy); }
        case 14u: { return textureSampleGrad(terrain_texture_14, terrain_sampler, uv, ddx, ddy); }
        case 15u: { return textureSampleGrad(terrain_texture_15, terrain_sampler, uv, ddx, ddy); }
        default: { return textureSampleGrad(terrain_texture_0, terrain_sampler, uv, ddx, ddy); }
    }
}
