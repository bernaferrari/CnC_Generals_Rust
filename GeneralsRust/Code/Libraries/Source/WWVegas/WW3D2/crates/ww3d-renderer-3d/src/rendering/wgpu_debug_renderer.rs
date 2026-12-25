//! WGPU Debug Renderer - Professional debugging and visualization tools
//!
//! This module provides comprehensive debugging capabilities for the WW3D engine:
//! - Wireframe rendering for mesh debugging
//! - Bounding box visualization
//! - Normal vector display
//! - Performance overlay
//! - Debug text rendering
//! - Collision shape visualization

use crate::core::error::{W3dError, RendererResult};
use crate::pluglib::Color;
use crate::rendering::wgpu_polygon_renderer::PolygonRenderMode;
// DX8 buffer types removed; use WGPU buffers directly via polygon renderer
use crate::core::WW3DFormat;
use crate::utils::mesh::W3dMesh;
use glam::{Mat4, Vec3, Vec4};
use crate::bounding_volumes::{AABox, OBBox, Sphere};

use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{Device, Queue};

/// Debug renderer configuration
#[derive(Debug, Clone)]
pub struct DebugRendererConfig {
    /// Enable wireframe rendering
    pub wireframe_enabled: bool,
    /// Enable bounding box display
    pub bounding_boxes_enabled: bool,
    /// Enable normal vector display
    pub normals_enabled: bool,
    /// Enable collision shape visualization
    pub collision_shapes_enabled: bool,
    /// Enable performance overlay
    pub performance_overlay: bool,
    /// Wireframe color
    pub wireframe_color: Color,
    /// Bounding box color
    pub bounding_box_color: Color,
    /// Normal vector color
    pub normal_color: Color,
    /// Normal vector length
    pub normal_length: f32,
    /// Debug text color
    pub text_color: Color,
    /// Maximum debug lines per frame
    pub max_debug_lines: u32,
}

impl Default for DebugRendererConfig {
    fn default() -> Self {
        Self {
            wireframe_enabled: false,
            bounding_boxes_enabled: false,
            normals_enabled: false,
            collision_shapes_enabled: false,
            performance_overlay: true,
            wireframe_color: Color::new(0.0, 1.0, 0.0, 1.0), // Green
            bounding_box_color: Color::new(1.0, 0.0, 0.0, 1.0), // Red
            normal_color: Color::new(0.0, 0.0, 1.0, 1.0),    // Blue
            normal_length: 0.1,
            text_color: Color::new(1.0, 1.0, 1.0, 1.0), // White
            max_debug_lines: 10000,
        }
    }
}

/// Debug rendering command
#[derive(Debug, Clone)]
pub enum DebugCommand {
    /// Draw a line between two points
    DrawLine {
        start: Vec3,
        end: Vec3,
        color: Color,
    },
    /// Draw a bounding box
    DrawBoundingBox {
        aabox: AABox,
        color: Color,
        transform: Option<Mat4>,
    },
    /// Draw an oriented bounding box
    DrawOBBox {
        obbox: OBBox,
        color: Color,
        transform: Option<Mat4>,
    },
    /// Draw a sphere
    DrawSphere {
        sphere: Sphere,
        color: Color,
        transform: Option<Mat4>,
    },
    /// Draw normal vectors for a mesh
    DrawNormals {
        mesh: Arc<W3dMesh>,
        color: Color,
        length: f32,
        transform: Option<Mat4>,
    },
    /// Draw debug text
    DrawText {
        text: String,
        position: Vec3,
        color: Color,
        scale: f32,
    },
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[test]
    fn test_debug_renderer_config_defaults() {
        let config = DebugRendererConfig::default();
        assert!(!config.wireframe_enabled);
        assert!(!config.bounding_boxes_enabled);
        assert!(!config.normals_enabled);
        assert!(!config.collision_shapes_enabled);
        assert!(config.performance_overlay);
        assert_eq!(config.max_debug_lines, 10000);
        assert_eq!(config.normal_length, 0.1);
    }

    #[test]
    fn test_debug_command_creation() {
        let start = Vec3::new(0.0, 0.0, 0.0);
        let end = Vec3::new(1.0, 1.0, 1.0);
        let color = Color::new(1.0, 0.0, 0.0, 1.0);

        let command = DebugCommand::DrawLine { start, end, color };

        match command {
            DebugCommand::DrawLine {
                start: s,
                end: e,
                color: c,
            } => {
                assert_eq!(s, start);
                assert_eq!(e, end);
                assert_eq!(c, color);
            }
            _ => panic!("Wrong command type"),
        }
    }
}
