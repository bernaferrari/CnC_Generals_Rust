//! Color and scalar range value types shared across Common subsystems.

pub use super::geometry::{ICoord2D, ICoord3D, IRegion2D, RGBColor, Region2D, Region3D};

/// Packed ARGB/RGBA color alias matching C++ `Color`.
pub type Color = i32;

/// RGBA color with integer components.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RGBAColorInt {
    pub red: u32,
    pub green: u32,
    pub blue: u32,
    pub alpha: u32,
}

