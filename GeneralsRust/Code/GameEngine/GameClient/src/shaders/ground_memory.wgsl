// Enhanced ground memory (group 2 of the terrain and sea passes): heat, wetness, disturbance and scorch packed as
// RGBA8 per 16-unit cell. `size` is zero when nothing is bound (Classic).
// The relief fields describe the finer crater/rut grid read by the terrain
// pass (`ground_relief.wgsl`); `relief_size` is zero until the ground is marked.
// `light` points toward the sun (Y-up) for relighting dented ground.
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

fn ground_memory_cell(cell: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(ground_memory_params.size);
    let c = clamp(cell, vec2<i32>(0), size - 1);
    return unpack4x8unorm(ground_memory[u32(c.y * size.x + c.x)]);
}

// Bilinear between cell centres, matching `EnvironmentField::sample`.
fn ground_memory_at(ground: vec2<f32>) -> vec4<f32> {
    let g = (ground - ground_memory_params.origin) / 16.0 - 0.5;
    let base = floor(g);
    let f = g - base;
    let c = vec2<i32>(base);
    let near = mix(ground_memory_cell(c), ground_memory_cell(c + vec2<i32>(1, 0)), f.x);
    let far = mix(ground_memory_cell(c + vec2<i32>(0, 1)), ground_memory_cell(c + vec2<i32>(1, 1)), f.x);
    return mix(near, far, f.y);
}
