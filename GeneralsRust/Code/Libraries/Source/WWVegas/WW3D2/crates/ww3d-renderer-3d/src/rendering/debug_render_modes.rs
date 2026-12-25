//! Debug Render Modes
//!
//! Special rendering modes for debugging and visualization:
//! - Wireframe mode (mesh edges only)
//! - Normals visualization (RGB = XYZ)
//! - Collision mesh rendering
//! - LOD visualization (color-coded levels)
//! - Bounding box visualization
//!
//! Matches C++ WW3D debug rendering capabilities.

use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;
use wgpu::{Device, Queue, RenderPass};

/// Debug render mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugRenderMode {
    /// Normal rendering
    Normal,
    /// Wireframe only (edges)
    Wireframe,
    /// Render normals as colors (Red=X, Green=Y, Blue=Z)
    Normals,
    /// Show collision meshes
    Collision,
    /// Color-code LOD levels
    LodVisualization,
    /// Show bounding boxes
    BoundingBoxes,
    /// Overdraw visualization
    Overdraw,
    /// Texture coordinates (UV as RG)
    TextureCoordinates,
    /// Vertex colors
    VertexColors,
}

impl DebugRenderMode {
    /// Get human-readable name
    pub fn name(&self) -> &'static str {
        match self {
            DebugRenderMode::Normal => "Normal",
            DebugRenderMode::Wireframe => "Wireframe",
            DebugRenderMode::Normals => "Normals",
            DebugRenderMode::Collision => "Collision",
            DebugRenderMode::LodVisualization => "LOD Levels",
            DebugRenderMode::BoundingBoxes => "Bounding Boxes",
            DebugRenderMode::Overdraw => "Overdraw",
            DebugRenderMode::TextureCoordinates => "Texture Coordinates",
            DebugRenderMode::VertexColors => "Vertex Colors",
        }
    }

    /// Get description
    pub fn description(&self) -> &'static str {
        match self {
            DebugRenderMode::Normal => "Standard rendering",
            DebugRenderMode::Wireframe => "Show mesh edges only",
            DebugRenderMode::Normals => "Visualize normals as colors (R=X, G=Y, B=Z)",
            DebugRenderMode::Collision => "Show collision geometry",
            DebugRenderMode::LodVisualization => "Color-code LOD levels",
            DebugRenderMode::BoundingBoxes => "Show axis-aligned bounding boxes",
            DebugRenderMode::Overdraw => "Visualize overdraw (red = more layers)",
            DebugRenderMode::TextureCoordinates => "Show UV coordinates as colors",
            DebugRenderMode::VertexColors => "Display vertex colors",
        }
    }
}

/// LOD level colors (from C++)
pub const LOD_COLORS: [Vec3; 8] = [
    Vec3::new(1.0, 0.0, 0.0), // LOD 0: Red
    Vec3::new(0.0, 1.0, 0.0), // LOD 1: Green
    Vec3::new(0.0, 0.0, 1.0), // LOD 2: Blue
    Vec3::new(1.0, 1.0, 0.0), // LOD 3: Yellow
    Vec3::new(1.0, 0.0, 1.0), // LOD 4: Magenta
    Vec3::new(0.0, 1.0, 1.0), // LOD 5: Cyan
    Vec3::new(1.0, 0.5, 0.0), // LOD 6: Orange
    Vec3::new(0.5, 0.0, 1.0), // LOD 7: Purple
];

/// Performance HUD for displaying rendering statistics
#[derive(Debug, Clone)]
pub struct PerformanceHud {
    /// Show FPS counter
    pub show_fps: bool,
    /// Show triangle/vertex count
    pub show_geometry_stats: bool,
    /// Show draw call count
    pub show_draw_calls: bool,
    /// Show memory usage
    pub show_memory: bool,
    /// Show GPU time
    pub show_gpu_time: bool,
    /// Show frame graph info
    pub show_frame_graph: bool,
    /// Position on screen (0.0-1.0 normalized)
    pub position: (f32, f32),
    /// Text color
    pub color: Vec3,
    /// Background color
    pub background_color: Vec4,
}

impl Default for PerformanceHud {
    fn default() -> Self {
        Self {
            show_fps: true,
            show_geometry_stats: true,
            show_draw_calls: true,
            show_memory: false,
            show_gpu_time: false,
            show_frame_graph: false,
            position: (0.02, 0.02),          // Top-left with 2% margin
            color: Vec3::new(0.0, 1.0, 0.0), // Green text (classic debug style)
            background_color: Vec4::new(0.0, 0.0, 0.0, 0.7), // Semi-transparent black
        }
    }
}

impl PerformanceHud {
    /// Create a new performance HUD
    pub fn new() -> Self {
        Self::default()
    }

    /// Format statistics for display
    pub fn format_stats(&self, stats: &PerformanceStats) -> Vec<String> {
        let mut lines = Vec::new();

        if self.show_fps {
            lines.push(format!("FPS: {:.1}", stats.fps));
            lines.push(format!("Frame Time: {:.2}ms", stats.frame_time_ms));
        }

        if self.show_geometry_stats {
            lines.push(format!("Triangles: {}", stats.triangle_count));
            lines.push(format!("Vertices: {}", stats.vertex_count));
        }

        if self.show_draw_calls {
            lines.push(format!("Draw Calls: {}", stats.draw_calls));
            lines.push(format!("Batches: {}", stats.batch_count));
        }

        if self.show_memory {
            lines.push(format!(
                "Memory: {:.1} MB",
                stats.memory_usage_bytes as f32 / (1024.0 * 1024.0)
            ));
        }

        if self.show_gpu_time {
            lines.push(format!("GPU Time: {:.2}ms", stats.gpu_time_ms));
        }

        if self.show_frame_graph {
            lines.push(format!("Opaque: {}", stats.opaque_count));
            lines.push(format!("Alpha: {}", stats.alpha_count));
            lines.push(format!("Decals: {}", stats.decal_count));
        }

        lines
    }

}

/// Rendering performance statistics
#[derive(Debug, Clone, Default)]
pub struct PerformanceStats {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub triangle_count: u32,
    pub vertex_count: u32,
    pub draw_calls: u32,
    pub batch_count: u32,
    pub memory_usage_bytes: u64,
    pub gpu_time_ms: f32,
    pub opaque_count: u32,
    pub alpha_count: u32,
    pub decal_count: u32,
}

impl PerformanceStats {
    /// Create new empty statistics
    pub fn new() -> Self {
        Self::default()
    }

    /// Update FPS from delta time
    pub fn update_fps(&mut self, delta_time: f32) {
        if delta_time > 0.0 {
            self.fps = 1.0 / delta_time;
            self.frame_time_ms = delta_time * 1000.0;
        }
    }

    /// Reset counters for new frame
    pub fn reset_frame(&mut self) {
        self.triangle_count = 0;
        self.vertex_count = 0;
        self.draw_calls = 0;
        self.batch_count = 0;
        self.opaque_count = 0;
        self.alpha_count = 0;
        self.decal_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_modes() {
        assert_eq!(DebugRenderMode::Normal.name(), "Normal");
        assert_eq!(DebugRenderMode::Wireframe.name(), "Wireframe");
        assert_eq!(DebugRenderMode::Normals.name(), "Normals");
    }

    #[test]
    fn test_lod_colors() {
        assert_eq!(LOD_COLORS.len(), 8);
        assert_eq!(LOD_COLORS[0], Vec3::new(1.0, 0.0, 0.0)); // Red
        assert_eq!(LOD_COLORS[1], Vec3::new(0.0, 1.0, 0.0)); // Green
    }

    #[test]
    fn test_mode_cycling() {
        // Test that all debug render modes are defined correctly
        // without requiring a GPU device
        let modes = [
            DebugRenderMode::Normal,
            DebugRenderMode::Wireframe,
            DebugRenderMode::Normals,
            DebugRenderMode::Collision,
            DebugRenderMode::LodVisualization,
            DebugRenderMode::BoundingBoxes,
            DebugRenderMode::Overdraw,
            DebugRenderMode::TextureCoordinates,
            DebugRenderMode::VertexColors,
        ];

        assert_eq!(modes.len(), 9);

        // Verify each mode has a valid name and description
        for mode in &modes {
            assert!(!mode.name().is_empty());
            assert!(!mode.description().is_empty());
        }
    }
}
