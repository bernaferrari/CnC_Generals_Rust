//! LOD Object - Integrated into 3D Renderer
//!
//! This module defines objects that support multiple levels of detail
//! integrated with the 3D rendering pipeline.

use glam::{Mat4, Vec3};
use std::any::Any;
use std::sync::Arc;

/// Individual LOD level containing rendering information
#[derive(Debug, Clone)]
pub struct LodLevel {
    /// Mesh/geometry for this LOD level
    pub mesh: Option<Arc<dyn LodGeometry>>,
    /// Distance at which this LOD level becomes active
    pub distance_threshold: f32,
    /// Screen space threshold for this LOD level
    pub screen_space_threshold: f32,
    /// Render cost of this LOD level
    pub render_cost: f32,
    /// Quality value of this LOD level
    pub render_value: f32,
}

impl LodLevel {
    /// Create a new LOD level
    pub fn new(distance_threshold: f32, screen_space_threshold: f32) -> Self {
        Self {
            mesh: None,
            distance_threshold,
            screen_space_threshold,
            render_cost: 1.0,
            render_value: 1.0,
        }
    }

    /// Set the render cost
    pub fn with_cost(mut self, cost: f32) -> Self {
        self.render_cost = cost;
        self
    }
}

/// Trait for LOD geometry that can be rendered by the 3D renderer
pub trait LodGeometry:
    std::fmt::Debug + ww3d_core::ww3d::RenderSend + ww3d_core::ww3d::RenderSync
{
    fn as_any(&self) -> &dyn Any;
    /// Render object name used to instantiate geometry
    fn render_object_name(&self) -> &str;

    /// Get the bounding center
    fn bounding_center(&self) -> Vec3;

    /// Get the bounding radius
    fn bounding_radius(&self) -> f32;

    /// Get triangle count
    fn triangle_count(&self) -> usize;

    /// Get vertex count
    fn vertex_count(&self) -> usize;

    /// Render this geometry (placeholder for integration with render pipeline)
    fn render(&self) {
        // Default implementation - override in concrete types
    }

    fn transform_nodes(&self) -> &[TransformNodeInstance] {
        &[]
    }

    fn snap_points(&self) -> &[Vec3] {
        &[]
    }
}

#[derive(Debug, Clone)]
pub struct TransformNodeInstance {
    pub name: String,
    pub transform: Mat4,
}

