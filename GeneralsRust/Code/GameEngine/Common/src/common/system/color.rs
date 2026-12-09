//! Color and scalar range value types shared across Common subsystems.

pub use super::geometry::{ICoord2D, ICoord3D, IRegion2D, IRegion3D, RGBColor, Region2D, Region3D};

/// Packed ARGB/RGBA color alias matching C++ `Color`.
pub type Color = i32;

/// RGBA color with floating-point components in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RGBAColorReal {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

/// RGBA color with integer components.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RGBAColorInt {
    pub red: u32,
    pub green: u32,
    pub blue: u32,
    pub alpha: u32,
}

/// Inclusive floating-point `[lo, hi]` range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RealRange {
    pub lo: f32,
    pub hi: f32,
}

impl RealRange {
    /// C++ `RealRange::combine`.
    pub fn combine(&mut self, other: &RealRange) {
        self.lo = self.lo.min(other.lo);
        self.hi = self.hi.max(other.hi);
    }
}
