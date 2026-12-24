//! Enhanced crater relief and height-aware tile transitions through the
//! shipped terrain pipeline. Classic must stay pixel-identical.
use super::*;
use generals_sim::environment::EnvironmentField;
use generals_sim::material::Material;

/// Top-down over x, z in [20, 60] at 256 px (same view as the scorch tests).
fn top_down() -> Mat4 {
    Mat4::from_cols_array_2d(&[
        [0.05, 0.0, 0.0, 0.0], [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.05, 0.0, 0.0], [-2.0, -2.0, 0.5, 1.0],
    ])
}

fn luma(pixels: &[u8], column: usize, row: usize) -> f32 {
    let i = row * 256 * 4 + column * 4;
    (f32::from(pixels[i]) + f32::from(pixels[i + 1]) + f32::from(pixels[i + 2])) / 3.
}

fn mean(pixels: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let mut sum = 0.;
    for row in y0..y1 {
        for column in x0..x1 {
            sum += luma(pixels, column, row);
        }
    }
    sum / ((x1 - x0) * (y1 - y0)) as f32
}
