////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// FILE: trig.rs ///////////////////////////////////////////////////////////////
// Author: Michael S. Booth, March 1994
// Converted to Generals by Matthew D. Campbell, February 2002
// Fast trig functions using lookup tables
///////////////////////////////////////////////////////////////////////////////

use generals_game_domain::math::PortableMath as _;
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

/// C++ `Sin` under `DEFAULT_TRIG`: `sinf`.
pub fn fast_sin(angle: f32) -> f32 {
    angle.p_sin()
}

/// Normalize angle to [0, 2π)
pub fn normalize_angle(angle: f32) -> f32 {
    let mut result = angle % TAU;
    if result < 0.0 {
        result += TAU;
    }
    result
}

/// Distance between two points
pub fn distance(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{PI, TAU};

    #[test]
    fn test_deg_rad_conversion() {
        assert!((deg_to_rad(180.0) - PI).abs() < f32::EPSILON);
        assert!((rad_to_deg(PI) - 180.0).abs() < f32::EPSILON);
    }

}
