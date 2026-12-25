//! Statistical helper functions (ported from GameClient/Statistics.cpp).

/// Normalize a value from min/max to 0..1.
pub fn normalize(value: f32, min_range: f32, max_range: f32) -> f32 {
    (value - min_range) / (max_range - min_range)
}

