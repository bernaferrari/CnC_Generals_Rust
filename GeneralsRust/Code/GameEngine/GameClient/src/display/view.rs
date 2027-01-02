//! Values shared by the viewport filters and world-to-screen callers.

use serde::{Deserialize, Serialize};

pub use game_engine::common::system::geometry::Coord3D;
pub use generals_presentation::viewport_filter::{FilterMode, FilterType};

pub type Point3 = Coord3D;

/// Basic 2D vector
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vector2 {
    pub x: f32,
    pub y: f32,
}

impl Vector2 {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn zero() -> Self {
        Self { x: 0.0, y: 0.0 }
    }

    /// Euclidean length (C++ `Coord2D::Length`).
    pub fn length(&self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

/// CPU description of the active viewport filter for Display compositing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewFilterComposite {
    pub filter: FilterType,
    pub mode: FilterMode,
    pub fade: f32,
    pub scroll_delta: Vector2,
    /// C++ `ScreenMotionBlurFilter::m_zoomToPos` when `setViewFilterPos` ran.
    pub zoom_to: Option<Point3>,
}
