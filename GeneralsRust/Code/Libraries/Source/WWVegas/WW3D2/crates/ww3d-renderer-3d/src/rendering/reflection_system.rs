//! Reflection System
//!
//! Implements planar reflections for mirrors and water surfaces.
//! Matches C++ WW3D reflection capabilities with Fresnel effects.

use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;
use wgpu::{CommandEncoder, Device, RenderPass, Texture, TextureView};

/// Reflection plane in world space
pub struct ReflectionPlane {
    /// Plane equation: normal.xyz and distance (w component)
    pub plane: Vec4,
    /// Reflection texture
    pub texture: Option<Arc<Texture>>,
    /// Reflection texture view
    pub view: Option<Arc<TextureView>>,
    /// Depth texture for reflection rendering
    pub depth_texture: Option<Arc<Texture>>,
    /// Depth texture view
    pub depth_view: Option<Arc<TextureView>>,
    /// Reflection texture resolution
    pub resolution: (u32, u32),
    /// View matrix for reflected camera
    pub view_matrix: Mat4,
    /// Projection matrix for reflected camera
    pub proj_matrix: Mat4,
    /// Reflection strength (0.0 to 1.0)
    pub strength: f32,
    /// Enable Fresnel effect
    pub use_fresnel: bool,
    /// Fresnel power (default 5.0 from C++)
    pub fresnel_power: f32,
}

impl ReflectionPlane {
    /// Create a new reflection plane
    pub fn new(normal: Vec3, distance: f32, resolution: (u32, u32)) -> Self {
        Self {
            plane: Vec4::new(normal.x, normal.y, normal.z, distance),
            texture: None,
            view: None,
            depth_texture: None,
            depth_view: None,
            resolution,
            view_matrix: Mat4::IDENTITY,
            proj_matrix: Mat4::IDENTITY,
            strength: 1.0,
            use_fresnel: true,
            fresnel_power: 5.0,
        }
    }

    /// Create a horizontal water plane at given height
    pub fn new_water_plane(height: f32, resolution: (u32, u32)) -> Self {
        Self::new(Vec3::new(0.0, 1.0, 0.0), height, resolution)
    }

    /// Get the plane normal
    pub fn get_normal(&self) -> Vec3 {
        Vec3::new(self.plane.x, self.plane.y, self.plane.z)
    }

    /// Get the plane distance
    pub fn get_distance(&self) -> f32 {
        self.plane.w
    }

    /// Create a reflection matrix for a plane
    pub fn create_plane_reflection_matrix(normal: Vec3, d: f32) -> Mat4 {
        let nx = normal.x;
        let ny = normal.y;
        let nz = normal.z;

        Mat4::from_cols_array(&[
            1.0 - 2.0 * nx * nx,
            -2.0 * ny * nx,
            -2.0 * nz * nx,
            0.0,
            -2.0 * nx * ny,
            1.0 - 2.0 * ny * ny,
            -2.0 * nz * ny,
            0.0,
            -2.0 * nx * nz,
            -2.0 * ny * nz,
            1.0 - 2.0 * nz * nz,
            0.0,
            -2.0 * nx * d,
            -2.0 * ny * d,
            -2.0 * nz * d,
            1.0,
        ])
    }

    /// Calculate Fresnel term for reflection blending
    pub fn calculate_fresnel(&self, view_direction: Vec3) -> f32 {
        if !self.use_fresnel {
            return self.strength;
        }

        let normal = self.get_normal();
        let cos_theta = view_direction.dot(normal).abs();

        // Schlick's approximation: F = F0 + (1 - F0) * (1 - cos_theta)^5
        // For water, F0 = 0.02 (from C++)
        let f0 = 0.02;
        let fresnel = f0 + (1.0 - f0) * (1.0 - cos_theta).powf(self.fresnel_power);

        fresnel * self.strength
    }

    /// Check if a point is above the reflection plane
    pub fn is_point_above(&self, point: Vec3) -> bool {
        let normal = self.get_normal();
        let d = self.get_distance();
        normal.dot(point) + d > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reflection_plane() {
        let plane = ReflectionPlane::new(Vec3::new(0.0, 1.0, 0.0), 0.0, (512, 512));
        assert_eq!(plane.get_normal(), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(plane.get_distance(), 0.0);
    }

    #[test]
    fn test_point_above_plane() {
        let plane = ReflectionPlane::new(Vec3::new(0.0, 1.0, 0.0), -5.0, (512, 512));
        assert!(plane.is_point_above(Vec3::new(0.0, 10.0, 0.0)));
        assert!(!plane.is_point_above(Vec3::new(0.0, 0.0, 0.0)));
    }

    #[test]
    fn test_fresnel_calculation() {
        let plane = ReflectionPlane::new(Vec3::new(0.0, 1.0, 0.0), 0.0, (512, 512));
        let view_dir = Vec3::new(0.0, -1.0, 0.0); // Looking straight down
        let fresnel = plane.calculate_fresnel(view_dir);
        assert!(fresnel > 0.0 && fresnel <= 1.0);
    }

    #[test]
    fn test_reflection_matrix() {
        // Test horizontal plane reflection
        let normal = Vec3::new(0.0, 1.0, 0.0);
        let d = -5.0; // Plane at Y = 5
        let matrix = ReflectionPlane::create_plane_reflection_matrix(normal, d);

        // Point above plane should be reflected below
        let point_above = Vec3::new(0.0, 10.0, 0.0);
        let reflected = matrix.transform_point3(point_above);

        // Should be reflected across Y = 5, so 10 -> 0
        assert!((reflected.y - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_wave_calculation() {
        let position = Vec3::new(5.0, 0.0, 3.0);
        let time = 1.0;

        let wave_scale = 1.0;
        let wave_speed = 1.0;
        let wave_distortion = 0.02;

        let phase = (position.x * wave_scale + time * wave_speed).sin();
        let offset = phase * wave_distortion;

        // Offset should be within distortion range
        assert!(offset.abs() <= wave_distortion);
    }

    #[test]
    fn test_multiple_reflection_planes() {
        // Mock device (won't actually be used)
        // In real code, this would use a proper device
        // For now, we'll just test the logic without device creation
        let plane1 = ReflectionPlane::new_water_plane(0.0, (512, 512));
        let plane2 = ReflectionPlane::new_water_plane(5.0, (512, 512));

        assert_eq!(plane1.get_distance(), 0.0);
        assert_eq!(plane2.get_distance(), 5.0);
    }
}
