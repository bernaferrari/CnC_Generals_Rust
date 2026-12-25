/// Screen-space picking (ported from intersec.inl Get_Screen_Ray)
///
/// Generates rays from screen coordinates for mouse picking and selection
use glam::{Mat4, Vec3, Vec4};

/// Camera information for screen-space picking
#[derive(Debug, Clone)]
pub struct Camera {
    pub view_matrix: Mat4,
    pub projection_matrix: Mat4,
    pub viewport_width: f32,
    pub viewport_height: f32,
}

impl Camera {
    pub fn new(
        view_matrix: Mat4,
        projection_matrix: Mat4,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Self {
        Self {
            view_matrix,
            projection_matrix,
            viewport_width,
            viewport_height,
        }
    }
}

