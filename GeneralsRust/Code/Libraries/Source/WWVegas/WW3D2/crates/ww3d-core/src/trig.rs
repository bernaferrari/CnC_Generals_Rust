//! WW3D's periodic and inverse trigonometric lookup tables.

use std::f32::consts::PI;
use std::sync::LazyLock;

/// Sample count in the original periodic sine lookup.
pub const SIN_TABLE_SIZE: usize = 1024;
/// Sample count in each original inverse lookup.
pub const ARC_TABLE_SIZE: usize = 1024;
const ARC_MIDPOINT: i32 = ARC_TABLE_SIZE as i32 / 2;

static SIN_TABLE: LazyLock<[f32; SIN_TABLE_SIZE]> =
    LazyLock::new(|| std::array::from_fn(|i| (i as f32 * 2.0 * PI / SIN_TABLE_SIZE as f32).sin()));

static ACOS_TABLE: LazyLock<[f32; ARC_TABLE_SIZE]> =
    LazyLock::new(|| std::array::from_fn(|i| arc_sample(i).acos()));
static ASIN_TABLE: LazyLock<[f32; ARC_TABLE_SIZE]> =
    LazyLock::new(|| std::array::from_fn(|i| arc_sample(i).asin()));

fn arc_sample(index: usize) -> f32 {
    (index as f32 - ARC_MIDPOINT as f32) * (1.0 / ARC_MIDPOINT as f32)
}

/// Precompute all three tables during explicit WWMath initialization.
pub fn initialize_tables() {
    LazyLock::force(&SIN_TABLE);
    LazyLock::force(&ACOS_TABLE);
    LazyLock::force(&ASIN_TABLE);
}

fn floor_index(value: f32) -> i32 {
    if value.is_finite() {
        value.floor() as i32
    } else {
        0
    }
}

/// Evaluate an angle in radians using the original WWMath lookup and interpolation.
pub fn fast_sin(angle: f32) -> f32 {
    let index = angle * (SIN_TABLE_SIZE as f32 / (2.0 * PI));
    let base = floor_index(index);
    let fraction = index - base as f32;
    let first = base as usize & (SIN_TABLE_SIZE - 1);
    let next = (first + 1) & (SIN_TABLE_SIZE - 1);
    (1.0 - fraction) * SIN_TABLE[first] + fraction * SIN_TABLE[next]
}

/// Evaluate the original interpolated arc cosine. Use scalar acos near the endpoints.
pub fn fast_acos(value: f32) -> f32 {
    if value.abs() > 0.975 {
        return value.acos();
    }
    interpolate_arc_table(value, &ACOS_TABLE)
}

/// Evaluate the original interpolated arc sine. Use scalar asin near the endpoints.
pub fn fast_asin(value: f32) -> f32 {
    if value.abs() > 0.975 {
        return value.asin();
    }
    interpolate_arc_table(value, &ASIN_TABLE)
}

fn interpolate_arc_table(value: f32, table: &[f32; ARC_TABLE_SIZE]) -> f32 {
    let scaled = value * ARC_MIDPOINT as f32;
    let base = floor_index(scaled);
    let fraction = scaled - base as f32;
    let first = (base + ARC_MIDPOINT) as usize;
    (1.0 - fraction) * table[first] + fraction * table[first + 1]
}
