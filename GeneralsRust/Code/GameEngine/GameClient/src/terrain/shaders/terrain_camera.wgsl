// Shared layout of TerrainUniforms for ground, roads, trees and water.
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
    pulses: SurfacePulses,
    wakes: array<vec4f, 32>,
    coastal_rocks: array<vec4f, 8>,
    wash: array<array<vec4f, 32>, 3>,
    wash_weights: vec4f,
    flow_cells: array<vec4u, 64>,
    decks: array<array<vec4f, 3>, 32>,
    deck_cells: array<vec4u, 16>,
    wings: array<array<vec4f, 2>, 16>,
    wing_cells: array<vec4u, 8>,
    walls: array<array<vec4f, 2>, 32>,
    wall_masks: array<vec4u, 36>,
    sink_rings: array<vec4f, 16>,
    water_bursts: array<vec4f, 8>,
    foliage_wind: vec4f,
}

fn surface_mask(p: vec3f) -> u32 {
    let cell = pulse_cell(p.xz);
    return camera.pulses.cells[cell / 4u][cell % 4u];
}
