//! WW3D's interpolated sine for authored rendering effects.

use std::f32::consts::PI;
use std::sync::LazyLock;

pub const SIN_TABLE_SIZE: usize = 1024;

static SIN_TABLE: LazyLock<[f32; SIN_TABLE_SIZE]> =
    LazyLock::new(|| std::array::from_fn(|i| (i as f32 * 2.0 * PI / SIN_TABLE_SIZE as f32).sin()));

/// Evaluate an angle in radians using the original WWMath lookup and interpolation.
pub fn fast_sin(angle: f32) -> f32 {
    let index = angle * (SIN_TABLE_SIZE as f32 / (2.0 * PI));
    let base = if index.is_finite() {
        index.floor() as i32
    } else {
        0
    };
    let fraction = index - base as f32;
    let first = base as usize & (SIN_TABLE_SIZE - 1);
    let next = (first + 1) & (SIN_TABLE_SIZE - 1);
    (1.0 - fraction) * SIN_TABLE[first] + fraction * SIN_TABLE[next]
}
