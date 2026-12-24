// Shared by terrain and road materials. Keep coverage alpha intact so road
// shoulders blend with the same preview on the underlying terrain.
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
        let corner_radius = 0.245;
        let corner = uv - vec2f(0.5 - corner_radius);
        let inset = corner_radius - length(max(corner, vec2f(0.))) - min(max(corner.x, corner.y), 0.);
        let pixel = max(aa.x, aa.y);
        // Clip the rim too, leaving untouched terrain at four-way junctions.
        let coverage = smoothstep(-0.5 * pixel, 0.5 * pixel, inset);
        let face = smoothstep(0., 0.014 + pixel, inset);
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
        // Survey bits describe alternative building centers. A tile partially
        // covered by the active footprint belongs to the preview instead.
        // Test overlap along both building axes and both diamond axes.
        let half_step = camera.grid_step * 0.5;
        let tile_support = half_step * max(abs(basis.x), abs(basis.y));
        let diag = abs(vec2f(relative.x + relative.y, relative.x - relative.y));
        let axes = abs(vec2f(basis.x - basis.y, basis.x + basis.y));
        let support = vec2f(dot(camera.grid_footprint.xy, axes),
                            dot(camera.grid_footprint.xy, axes.yx));
        let footprint_tile = camera.fog_range.z != 1. && outside < tile_support - 0.001
            && all(diag < support + vec2f(half_step - 0.001));
        // Keep whole tiles at uniform opacity. The radius is in tile steps,
        // capped inside the 15 by 15 survey. A dragged row forms a capsule.
        let pitch = camera.grid_step * 0.707107;
        let extent = camera.grid_footprint.xy;
        let nearest = clamp(dot(local, stride) / max(dot(stride, stride), 1.0),
                            0., max(0., camera.grid_row.z - 1.));
        let radial = local - nearest * stride;
        let radius = min(7.5 * pitch, max(extent.x, extent.y) + 4. * pitch);
        let in_survey = footprint_tile || dot(radial, radial) <= radius * radius;
        let coord = vec2u(clamp(cell + vec2f(7.), vec2f(0.), vec2f(14.)));
        let bits = camera.grid_tiles[coord.y / 4u][coord.y % 4u];
        let surveyed = all(abs(cell) <= vec2f(7.)) && camera.fog_range.z != 1.;
        let state = select(0u, (bits >> (2u * coord.x)) & 3u, surveyed);
        let bright = smoothstep(0.61, 0.93, dot(lit_color.rgb, vec3f(0.24, 0.62, 0.14)));
        let stone = mix(vec3f(0.65, 0.67, 0.66), vec3f(0.32, 0.37, 0.40), bright);
        let blocked = select(state == 2u, !valid, footprint_tile);
        let color = select(vec3f(0.015, 0.67, 0.085), vec3f(0.61, 0.035, 0.027), blocked);
        let guide = select(stone, color, blocked || footprint_tile);
        let opacity = select(0.54, 0.72, blocked);
        let fill = mix(lit_color.rgb, guide, select(opacity, 0.8, footprint_tile));
        let inked = mix(lit_color.rgb * 0.28, fill, face);
        var tinted = mix(lit_color.rgb, inked, select(0., coverage, in_survey));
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

fn procedural_corners(key: f32) -> vec4f {
    var h = fract((key + vec4f(0.0, 1.0, 113.0, 114.0)) * 0.1031);
    h = h * (h + 33.33);
    return fract(h * (2.0 * h));
}

fn surface_height_gradient(p: vec2f) -> vec3f {
    let i = floor(p);
    let f = fract(p);
    let t = f * f * (3.0 - 2.0 * f);
    let h = surface_corners(i);
    let row = mix(h.xz, h.yw, t.x);
    let slope = vec2f(mix(h.y - h.x, h.w - h.z, t.y), row.y - row.x);
    return vec3f(mix(row.x, row.y, t.y) - 0.5, slope * (6. * f * (1. - f)));
}

fn surface_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let t = f * f * (3.0 - 2.0 * f);
    let h = surface_corners(i);
    let row = mix(h.xz, h.yw, t.x);
    return mix(row.x, row.y, t.y) - 0.5;
}

// Loose stones lying on open ground, one at most per cell. x: how much of
// this point a stone covers, y: its shade under a sun along `sun`, z: the
// shadow it drops beside itself.
fn pebbles(p: vec2f, sun: vec2f, share: f32, pixel: f32) -> vec3f {
    let i = floor(p);
    let r = surface_corners(i);
    if r.x > share { return vec3f(0., 1., 0.); }
    let size = 0.16 + 0.22 * r.y;
    let q = p - i - 0.5 - (vec2f(r.z, r.w) - 0.5) * (0.9 - 2. * size);
    let lean = vec2f(q.x + 0.5 * (r.w - 0.5) * q.y, q.y * (1. + 0.7 * r.z));
    // Broken stone has corners.
    let d = mix(length(lean), max(abs(lean.x), abs(lean.y)) + 0.3 * min(abs(lean.x), abs(lean.y)), 0.6);
    let soft = 0.02 + 0.7 * pixel;
    let body = 1. - smoothstep(size - soft, size + soft, d);
    let lit = 1. + 0.55 * clamp(dot(q, sun) / size, -1., 1.) + 0.3 * (r.w - 0.5);
    let shade = (1. - smoothstep(size * 0.7, size * 1.25 + soft, length(q + sun * size * 0.65))) * (1. - body);
    return vec3f(body, lit, shade);
}
