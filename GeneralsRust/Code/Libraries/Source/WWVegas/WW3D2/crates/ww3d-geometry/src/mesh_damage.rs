//! Mesh Damage System
//!
//! Implements progressive mesh deformation for damage visualization on units and buildings.
//! This system allows vertices to morph from their original positions to damaged positions,
//! and vertex colors to transition to damaged colors, providing visual feedback for unit health.
//!
//! The C++ equivalent is in `meshdam.cpp/h` (though it was disabled with `#if 0`).

use crate::{MeshGeometry, Vector3};
use std::collections::HashMap;

/// RGB color structure for damage color morphing
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RGBColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RGBColor {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn white() -> Self {
        Self::new(255, 255, 255)
    }

    pub fn black() -> Self {
        Self::new(0, 0, 0)
    }

    /// Linear interpolation between two colors
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: (self.r as f32 + (other.r as f32 - self.r as f32) * t) as u8,
            g: (self.g as f32 + (other.g as f32 - self.g as f32) * t) as u8,
            b: (self.b as f32 + (other.b as f32 - self.b as f32) * t) as u8,
        }
    }

    /// Convert to normalized Vec3 (0-1 range)
    pub fn to_vec3(&self) -> Vector3 {
        Vector3::new(
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
        )
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgb_color_lerp() {
        let white = RGBColor::white();
        let black = RGBColor::black();

        let mid = white.lerp(&black, 0.5);
        assert_eq!(mid.r, 127);
        assert_eq!(mid.g, 127);
        assert_eq!(mid.b, 127);

        let full_white = white.lerp(&black, 0.0);
        assert_eq!(full_white, white);

        let full_black = white.lerp(&black, 1.0);
        assert_eq!(full_black, black);
    }

}
