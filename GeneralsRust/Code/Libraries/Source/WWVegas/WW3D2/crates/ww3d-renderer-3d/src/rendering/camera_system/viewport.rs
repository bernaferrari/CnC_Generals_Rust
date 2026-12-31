//! Viewport Class - Screen space rectangle for camera rendering
//!
//! This module implements the ViewportClass from the original C++ code,
//! providing viewport management for screen rendering.

use glam::Vec2;

/// Viewport Class - Defines normalized screen space rectangle
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportClass {
    /// Minimum point (normalized coordinates)
    pub min: Vec2,
    /// Maximum point (normalized coordinates)
    pub max: Vec2,
}

impl ViewportClass {
    /// Create default viewport (full screen)
    pub fn new() -> Self {
        Self {
            min: Vec2::ZERO,
            max: Vec2::ONE,
        }
    }

    /// Create viewport from min/max points
    pub fn from_min_max(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    /// Get viewport width
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// Get viewport height
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// Get viewport size
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width(), self.height())
    }

    /// Pixel-space origin and extent shared by GPU culling and rasterization.
    /// Preserve the fractional viewport. Only the scissor uses integer pixels.
    pub(crate) fn attachment_rect(self, (width, height): (u32, u32)) -> [f32; 4] {
        let size = Vec2::new(width as f32, height as f32);
        let origin = self.min * size;
        let extent = (self.size() * size).max(Vec2::ONE);
        [origin.x, origin.y, extent.x, extent.y]
    }

    /// Get viewport center
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Check if point is inside viewport
    pub fn contains(&self, point: Vec2) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
    }

    /// Get aspect ratio
    pub fn aspect_ratio(&self) -> f32 {
        self.width() / self.height()
    }

}

impl Default for ViewportClass {
    fn default() -> Self {
        Self::new()
    }
}
