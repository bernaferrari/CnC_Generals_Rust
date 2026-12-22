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
const RELIEF_MAX_SINK: f32 = 2.0;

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
    let g = (ground - ground_memory_params.relief_origin) / RELIEF_CELL - 0.5;
    let base = floor(g);
    let f = g - base;
    let c = vec2<i32>(base);
    let s00 = relief_cell(c);
    let s10 = relief_cell(c + vec2<i32>(1, 0));
    let s01 = relief_cell(c + vec2<i32>(0, 1));
    let s11 = relief_cell(c + vec2<i32>(1, 1));
    let near = mix(s00, s10, f.x);
    let far = mix(s01, s11, f.x);
    let hr = mix(near, far, f.y);
    let dh_dx = mix(s10.x - s00.x, s11.x - s01.x, f.y) / RELIEF_CELL;
    let dh_dz = mix(s01.x - s00.x, s11.x - s10.x, f.x) / RELIEF_CELL;
    return vec4<f32>(hr.x, hr.y, dh_dx, dh_dz);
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

// How far the mesh sinks into a bowl or rut; never raised.
fn relief_sink(ground: vec2<f32>) -> f32 {
    return clamp(relief_height(ground), -RELIEF_MAX_SINK, 0.0);
}

// Relight the baked vertex lighting with the dent's normal: the sun-facing
// flank brightens, the far flank and the deepest bowl darken. Returns 1 on
// flat or unmarked ground, so undisturbed terrain is unchanged.
fn relief_shade(normal: vec3<f32>, footprint: f32, dent_and_grad: vec4f) -> f32 {
    // Use the same four cells and analytic gradient that supplied the surface compression.
    if (all(dent_and_grad.xy == vec2<f32>(0.0))) {
        return 1.0;
    }
    let h = dent_and_grad.x;
    let slope = dent_and_grad.zw;
    let n0 = normalize(normal);
    let n1 = normalize(n0 + vec3<f32>(-slope.x, 0.0, -slope.y));
    let l = ground_memory_params.light.xyz;
    let base = 0.4 + 0.6 * max(dot(n0, l), 0.0);
    let bent = 0.4 + 0.6 * max(dot(n1, l), 0.0);
    let cavity = 1.0 - 0.08 * saturate(-h / 2.5);
    // Sub-pixel dents average out rather than sparkle in the distance.
    let resolve = 1.0 - smoothstep(1.5, 4.0, footprint);
    return mix(1.0, clamp(bent / max(base, 0.05), 0.55, 1.45) * cavity, resolve);
}
