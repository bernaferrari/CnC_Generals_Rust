// Coordinates stay Z-up across receivers. Each bit points to a light whose
// footprint intersects this 64-unit cell. Check exact range after lookup.
struct ScatterLight {
    center_inv_range: vec4f,
    rgb: vec4f,
}
struct SurfacePulses {
    lights: array<ScatterLight, 32>,
    inner_radii: array<vec4f, 8>,
    cells: array<vec4u, 16>,
}
fn pulse_cell(xy: vec2f) -> u32 {
    let cell = vec2u(vec2i(floor(xy / 64.0)) & vec2i(7));
    return cell.y * 8u + cell.x;
}
