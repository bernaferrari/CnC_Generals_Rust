// Enhanced ground memory (group 2 of the terrain and sea passes): heat, wetness, disturbance and scorch packed as
// RGBA8 per 16-unit cell. `size` is zero when nothing is bound (Classic).
// The relief fields describe the finer crater/rut grid read by the terrain
// pass (`ground_relief.wgsl`); `relief_size` is zero until the ground is marked.
// `light` points toward the sun (Y-up) for relighting dented ground. Its w is
// one once anything on the map is contaminated.
struct GroundMemory {
    origin: vec2<f32>,
    size: vec2<f32>,
    relief_origin: vec2<f32>,
    relief_size: vec2<f32>,
    light: vec4<f32>,
}
@group(2) @binding(0)
var<storage, read> ground_memory: array<u32>;
@group(2) @binding(1)
var<uniform> ground_memory_params: GroundMemory;

// Clamp one bilinear footprint and reuse both row offsets. Untouched
// regions skip all four packed color conversions and interpolation.
fn ground_memory_at(ground: vec2f) -> vec4f {
    let last = max(ground_memory_params.size - 1., vec2f(0.));
    let g = clamp((ground - ground_memory_params.origin) * 0.0625 - 0.5, vec2f(0.), last);
    let lo = vec2u(g);
    let hi = min(lo + 1u, vec2u(last));
    let rows = vec2u(lo.y, hi.y) * u32(ground_memory_params.size.x);
    let a = ground_memory[rows.x + lo.x];
    let b = ground_memory[rows.x + hi.x];
    let c = ground_memory[rows.y + lo.x];
    let d = ground_memory[rows.y + hi.x];
    if ((a | b | c | d) == 0u) { return vec4f(0.); }
    let f = fract(g);
    return mix(mix(unpack4x8unorm(a), unpack4x8unorm(b), f.x),
               mix(unpack4x8unorm(c), unpack4x8unorm(d), f.x), f.y);
}

// Fallout and toxin, stored after the whole grid of surface words.
fn ground_taint_at(ground: vec2f) -> vec2f {
    let last = max(ground_memory_params.size - 1., vec2f(0.));
    let g = clamp((ground - ground_memory_params.origin) * 0.0625 - 0.5, vec2f(0.), last);
    let lo = vec2u(g);
    let hi = min(lo + 1u, vec2u(last));
    let size = vec2u(ground_memory_params.size);
    let rows = vec2u(lo.y, hi.y) * size.x + size.x * size.y;
    let a = ground_memory[rows.x + lo.x];
    let b = ground_memory[rows.x + hi.x];
    let c = ground_memory[rows.y + lo.x];
    let d = ground_memory[rows.y + hi.x];
    if ((a | b | c | d) == 0u) { return vec2f(0.); }
    // Smooth weights hide the grid that bilinear ones would crease.
    let f = smoothstep(vec2f(0.), vec2f(1.), fract(g));
    return mix(mix(unpack4x8unorm(a).xy, unpack4x8unorm(b).xy, f.x),
               mix(unpack4x8unorm(c).xy, unpack4x8unorm(d).xy, f.x), f.y);
}
