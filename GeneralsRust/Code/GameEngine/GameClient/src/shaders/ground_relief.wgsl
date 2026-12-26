// Enhanced ground relief (group 2, binding 2 of the terrain pass): crater bowls
// and worn ruts on a 5-unit grid, one `pack2x16snorm(crater / 8, rut / 2)` word
// per cell. Mirrors `generals_sim::environment::relief::GroundRelief`.
@group(2) @binding(2)
var<storage, read> ground_relief: array<u32>;

const RELIEF_CELL: f32 = 5.0;
const RELIEF_STEP: f32 = 3.75;
const CRATER_RANGE: f32 = 8.0;
const RUT_RANGE: f32 = 2.0;
// Deepest the mesh itself sinks. Coplanar overlays drawn with LessEqual stay
// visible above a downward dent, so rims are shading only.
const RELIEF_MAX_SINK: f32 = 3.5;

fn relief_enabled() -> bool {
    return ground_memory_params.relief_size.x > 0.0;
}

// (net height, rut depth) of one cell, world units.
fn relief_cell(cell: vec2<i32>) -> vec2<f32> {
    let size = vec2<i32>(ground_memory_params.relief_size);
    let c = clamp(cell, vec2<i32>(0), size - 1);
    let v = unpack2x16snorm(ground_relief[u32(c.y * size.x + c.x)]);
    return vec2<f32>(v.x * CRATER_RANGE - v.y * RUT_RANGE, v.y * RUT_RANGE);
}

// Bilinear between cell centres, matching `GroundRelief::height_at` in x,
// plus analytic (dh/dx, dh/dz) in zw from the exact same four reads.
fn relief_sample_with_grad(ground: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(ground_memory_params.relief_size);
    let g = (ground - ground_memory_params.relief_origin) / RELIEF_CELL - 0.5;
    let base = floor(g);
    let f = g - base;
    let c = vec2<i32>(base);
    let x0 = clamp(c.x, 0, size.x - 1);
    let x1 = clamp(c.x + 1, 0, size.x - 1);
    let y0 = clamp(c.y, 0, size.y - 1);
    let y1 = clamp(c.y + 1, 0, size.y - 1);
    let row0 = y0 * size.x;
    let row1 = y1 * size.x;
    let w00 = ground_relief[u32(row0 + x0)];
    let w10 = ground_relief[u32(row0 + x1)];
    let w01 = ground_relief[u32(row1 + x0)];
    let w11 = ground_relief[u32(row1 + x1)];
    if ((w00 | w10 | w01 | w11) == 0u) {
        return vec4<f32>(0.0);
    }
    let v00 = unpack2x16snorm(w00);
    let v10 = unpack2x16snorm(w10);
    let v01 = unpack2x16snorm(w01);
    let v11 = unpack2x16snorm(w11);
    let s00 = vec2<f32>(v00.x * CRATER_RANGE - v00.y * RUT_RANGE, v00.y * RUT_RANGE);
    let s10 = vec2<f32>(v10.x * CRATER_RANGE - v10.y * RUT_RANGE, v10.y * RUT_RANGE);
    let s01 = vec2<f32>(v01.x * CRATER_RANGE - v01.y * RUT_RANGE, v01.y * RUT_RANGE);
    let s11 = vec2<f32>(v11.x * CRATER_RANGE - v11.y * RUT_RANGE, v11.y * RUT_RANGE);
    let near = mix(s00, s10, f.x);
    let far = mix(s01, s11, f.x);
    let hr = mix(near, far, f.y);
    let dh_dx = mix(s10.x - s00.x, s11.x - s01.x, f.y) / RELIEF_CELL;
    let dh_dz = mix(s01.x - s00.x, s11.x - s10.x, f.x) / RELIEF_CELL;
    return vec4<f32>(hr.x, hr.y, dh_dx, dh_dz);
}

// The same ground rounded over nine cells, so neither its height nor its slope
// shows the grid. For shading only: the mesh and the units stand on the exact one.
fn relief_smooth(ground: vec2f) -> vec4f {
    if all(relief_sample_with_grad(ground) == vec4f(0.)) { return vec4f(0.); }
    let g = (ground - ground_memory_params.relief_origin) / RELIEF_CELL - 0.5;
    let base = floor(g + 0.5);
    let f = g - base;
    let c = vec2i(base);
    let wx = vec3f(0.5 * (0.5 - f.x) * (0.5 - f.x), 0.75 - f.x * f.x, 0.5 * (0.5 + f.x) * (0.5 + f.x));
    let wz = vec3f(0.5 * (0.5 - f.y) * (0.5 - f.y), 0.75 - f.y * f.y, 0.5 * (0.5 + f.y) * (0.5 + f.y));
    let dx = vec3f(f.x - 0.5, -2. * f.x, f.x + 0.5);
    let dz = vec3f(f.y - 0.5, -2. * f.y, f.y + 0.5);
    var sum = vec4f(0.);
    for (var j = 0; j < 3; j++) {
        let a = relief_cell(c + vec2i(-1, j - 1));
        let b = relief_cell(c + vec2i(0, j - 1));
        let d = relief_cell(c + vec2i(1, j - 1));
        let row = a * wx.x + b * wx.y + d * wx.z;
        let slope = a.x * dx.x + b.x * dx.y + d.x * dx.z;
        sum += vec4f(row * wz[j], slope * wz[j], row.x * dz[j]);
    }
    return vec4f(sum.xy, sum.zw / RELIEF_CELL);
}

// Bilinear between cell centres, matching `GroundRelief::height_at` in x.
fn relief_sample(ground: vec2<f32>) -> vec2<f32> {
    return relief_sample_with_grad(ground).xy;
}

fn relief_height(ground: vec2<f32>) -> f32 {
    return relief_sample(ground).x;
}

// Ground-plane gradient by central differences, matching `GroundRelief::slope_at`.
fn relief_slope(ground: vec2<f32>) -> vec2<f32> {
    let dx = vec2<f32>(RELIEF_STEP, 0.0);
    let dz = vec2<f32>(0.0, RELIEF_STEP);
    return vec2<f32>(relief_height(ground + dx) - relief_height(ground - dx),
                     relief_height(ground + dz) - relief_height(ground - dz)) / (2.0 * RELIEF_STEP);
}

// Shared by the base mesh, its shroud replay and projected shadows.
fn ground_vertex(position: vec3f) -> vec3f {
    if !relief_enabled() { return position; }
    return position + vec3f(0., relief_sink(position.xz), 0.);
}

// How far the mesh sinks into a bowl or rut; never raised.
fn relief_sink(ground: vec2<f32>) -> f32 {
    return clamp(relief_height(ground), -RELIEF_MAX_SINK, 0.0);
}

// Relight the baked vertex lighting with the dent's normal: the sun-facing
// flank brightens, the far flank and the deepest bowl darken. The grid rounds
// a bowl off, so its walls are lit steeper than they are stored. The near wall
// throws a shadow of its own. Returns 1 on flat or unmarked ground, so
// undisturbed terrain is unchanged.
fn relief_shade(ground: vec2f, normal: vec3<f32>, footprint: f32, dent_and_grad: vec4f) -> f32 {
    // Use the same four cells and analytic gradient that supplied the surface compression.
    if (all(dent_and_grad.xy == vec2<f32>(0.0))) {
        return 1.0;
    }
    // Sub-pixel dents average out rather than sparkle in the distance.
    let resolve = 1.0 - smoothstep(1.5, 4.0, footprint);
    if resolve <= 0. { return 1.0; }
    let h = dent_and_grad.x;
    let dug = smoothstep(0.15, 0.9, abs(h + dent_and_grad.y));
    let slope = dent_and_grad.zw * (1. + 2.6 * dug);
    let n0 = normalize(normal);
    let n1 = normalize(n0 + vec3<f32>(-slope.x, 0.0, -slope.y));
    let l = ground_memory_params.light.xyz;
    let base = 0.4 + 0.6 * max(dot(n0, l), 0.0);
    var bent = 0.4 + 0.6 * max(dot(n1, l), 0.0);
    if h < -0.35 && l.y > 0.05 {
        // How far the rim toward the sun stands above the ray to it.
        let flat_sun = l.xz / max(length(l.xz), 0.01);
        let climb = min(l.y / max(length(l.xz), 0.01), 1.2) * 0.42;
        let near = relief_height(ground + flat_sun * 5.0) - h - 5.0 * climb;
        let far = relief_height(ground + flat_sun * 11.0) - h - 11.0 * climb;
        bent = mix(bent, 0.4, 0.75 * smoothstep(-0.3, 0.7, max(near, far)));
    }
    let cavity = 1.0 - 0.24 * smoothstep(0.3, 3.2, -h);
    return mix(1.0, clamp(bent / max(base, 0.05), 0.42, 1.5) * cavity, resolve);
}
