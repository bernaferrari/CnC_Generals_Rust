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
    let size = vec2<i32>(ground_memory_params.size);
    let g = (ground - ground_memory_params.origin) / 16.0 - 0.5;
    let base = floor(g);
    let f = g - base;
    let c = vec2<i32>(base);
    let x0 = clamp(c.x, 0, size.x - 1);
    let x1 = clamp(c.x + 1, 0, size.x - 1);
    let y0 = clamp(c.y, 0, size.y - 1);
    let y1 = clamp(c.y + 1, 0, size.y - 1);
    let row0 = y0 * size.x;
    let row1 = y1 * size.x;
    let w00 = ground_memory[u32(row0 + x0)];
    let w10 = ground_memory[u32(row0 + x1)];
    let w01 = ground_memory[u32(row1 + x0)];
    let w11 = ground_memory[u32(row1 + x1)];
    if ((w00 | w10 | w01 | w11) == 0u) {
        return vec4<f32>(0.0);
    }
    let near = mix(unpack4x8unorm(w00), unpack4x8unorm(w10), f.x);
    let far = mix(unpack4x8unorm(w01), unpack4x8unorm(w11), f.x);
    return mix(near, far, f.y);
}
