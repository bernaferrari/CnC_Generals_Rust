// Shared by terrain and road materials. Keep coverage alpha intact so road
// shoulders blend with the same preview on the underlying terrain.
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

@group(0) @binding(0)
var<uniform> camera: Camera;

fn apply_placement(lit_color: vec4f, world_xz: vec2f) -> vec4f {
    if (camera.grid_step > 0.0) {
        let delta = world_xz - vec2f(camera.grid_x, camera.grid_z);
        let grid = vec2f(delta.x + delta.y, delta.x - delta.y) / camera.grid_step;
        let cell = round(grid);
        let uv = abs(grid - cell);
        let aa = clamp(fwidth(grid), vec2f(0.001), vec2f(0.16));
        // Signed distance to a softly clipped tile. A narrow shared seam
        // scales in screen pixels, so the corners stay legible when zoomed out.
        let corner = uv - vec2f(0.29);
        let inset = 0.21 - length(max(corner, vec2f(0.))) - min(max(corner.x, corner.y), 0.);
        let pixel = max(aa.x, aa.y);
        // Clip the rim too, leaving untouched terrain at four-way junctions.
        let coverage = smoothstep(-0.5 * pixel, 0.5 * pixel, inset);
        let face = smoothstep(0., 0.017 + pixel, inset);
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
        // Four tiles of context even around small structures. Fade the
        // outer ring before the edge of the 15 by 15 legality survey.
        let pitch = camera.grid_step * 0.707107;
        let extent = camera.grid_footprint.xy;
        // A circle around a single site becomes a capsule along a drag.
        // Quantize coverage per tile so the fringe never slices a diamond.
        let nearest = clamp(dot(local, stride) / max(dot(stride, stride), 1.0),
                            0., max(0., camera.grid_row.z - 1.));
        let distance_tiles = length(local - nearest * stride) / pitch;
        let radius = min(7.6, max(extent.x, extent.y) / pitch + 4.5);
        let fade = select(1. - smoothstep(radius - 1.65, radius, distance_tiles),
                          1., footprint_tile);
        let coord = vec2u(clamp(cell + vec2f(7.), vec2f(0.), vec2f(14.)));
        let bits = camera.grid_tiles[coord.y / 4u][coord.y % 4u];
        let surveyed = all(abs(cell) <= vec2f(7.)) && camera.fog_range.z != 1.;
        let state = select(0u, (bits >> (2u * coord.x)) & 3u, surveyed);
        let bright = smoothstep(0.61, 0.93, dot(lit_color.rgb, vec3f(0.24, 0.62, 0.14)));
        let stone = mix(vec3f(0.65, 0.67, 0.66), vec3f(0.32, 0.37, 0.40), bright);
        let blocked = select(state == 2u, !valid, footprint_tile);
        let color = select(vec3f(0.015, 0.67, 0.085), vec3f(0.61, 0.035, 0.027), blocked);
        let guide = select(stone, color, blocked || footprint_tile);
        let opacity = select(select(0.28, 0.54, state == 1u), 0.72, blocked);
        let fill = mix(lit_color.rgb, guide, select(opacity, 0.8, footprint_tile));
        let inked = mix(lit_color.rgb * 0.28, fill, face);
        var tinted = mix(lit_color.rgb, inked, fade * coverage);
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
        return vec4f(tinted, lit_color.a);
    }
    return lit_color;
}
