//! Decal System for projecting textures onto geometry
//!
//! Port of decalsys.cpp and decalmsh.cpp
//! Implements decal projection, clipping, and lifetime management.

use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::Arc;

/// Decal ID type
pub type DecalId = u32;

/// Decal material properties
#[derive(Debug, Clone)]
pub struct DecalMaterial {
    /// Texture ID
    pub texture_id: u64,
    /// Blend mode
    pub blend_mode: DecalBlendMode,
    /// Color tint
    pub color_tint: Vec4,
    /// UV scale
    pub uv_scale: Vec2,
    /// UV offset
    pub uv_offset: Vec2,
}

impl DecalMaterial {
    /// Create new decal material
    pub fn new(texture_id: u64) -> Self {
        Self {
            texture_id,
            blend_mode: DecalBlendMode::Alpha,
            color_tint: Vec4::ONE,
            uv_scale: Vec2::ONE,
            uv_offset: Vec2::ZERO,
        }
    }
}

/// Decal blend modes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecalBlendMode {
    /// Alpha blending
    Alpha,
    /// Additive blending
    Additive,
    /// Multiplicative blending
    Multiply,
    /// Opaque (no blending)
    Opaque,
}

/// Decal structure
/// Port of C++ DecalClass (decalsys.cpp lines 172-201)
#[derive(Debug, Clone)]
pub struct Decal {
    /// Unique decal ID (decalsys.cpp line 150-153)
    pub id: DecalId,
    /// Decal position in world space
    pub position: Vec3,
    /// Decal surface normal
    pub normal: Vec3,
    /// Decal size (width, height)
    pub size: Vec2,
    /// Decal orientation (right vector)
    pub right: Vec3,
    /// Decal orientation (up vector)
    pub up: Vec3,
    /// Material properties
    pub material: DecalMaterial,
    /// Lifetime remaining (seconds)
    pub lifetime: f32,
    /// Fade time before death (seconds)
    pub fade_time: f32,
    /// Current opacity (0.0 to 1.0)
    pub opacity: f32,
    /// Creation time
    pub creation_time: f32,
}

impl Decal {
    /// Create new decal
    /// Port of DecalGeneratorClass constructor (decalsys.cpp lines 172-183)
    pub fn new(
        id: DecalId,
        position: Vec3,
        normal: Vec3,
        size: Vec2,
        material: DecalMaterial,
        lifetime: f32,
    ) -> Self {
        // Generate orthonormal basis from normal
        let (right, up) = Self::generate_basis(normal);

        Self {
            id,
            position,
            normal,
            size,
            right,
            up,
            material,
            lifetime,
            fade_time: 2.0, // Default 2 second fade
            opacity: 1.0,
            creation_time: 0.0,
        }
    }

    /// Generate orthonormal basis from normal vector
    fn generate_basis(normal: Vec3) -> (Vec3, Vec3) {
        // Choose a vector that's not parallel to normal
        let temp = if normal.y.abs() > 0.9 {
            Vec3::X
        } else {
            Vec3::Y
        };

        let right = temp.cross(normal).normalize();
        let up = normal.cross(right).normalize();

        (right, up)
    }

    /// Get decal projection matrix (world to decal space)
    /// Port of decalsys.cpp Set_Mesh_Transform (lines 261-290)
    pub fn get_projection_matrix(&self) -> Mat4 {
        // Build transform from decal space to world space
        let rotation = Mat3::from_cols(self.right, self.up, self.normal);
        let transform = Mat4::from_rotation_translation(
            glam::Quat::from_mat3(&rotation),
            self.position,
        );

        // Invert to get world to decal space
        transform.inverse()
    }

    /// Update decal lifetime
    /// Port of decalsys.cpp Update (lines 250-280)
    pub fn update(&mut self, delta_time: f32) {
        self.lifetime -= delta_time;

        // Calculate opacity based on fade time
        if self.lifetime < self.fade_time {
            self.opacity = (self.lifetime / self.fade_time).max(0.0);
        }
    }

    /// Check if decal is expired
    pub fn is_expired(&self) -> bool {
        self.lifetime <= 0.0
    }

    /// Get current alpha value
    pub fn get_alpha(&self) -> f32 {
        self.opacity * self.material.color_tint.w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decal_creation() {
        let material = DecalMaterial::new(1);
        let decal = Decal::new(
            0,
            Vec3::ZERO,
            Vec3::Y,
            Vec2::new(2.0, 2.0),
            material,
            10.0,
        );

        assert_eq!(decal.id, 0);
        assert_eq!(decal.position, Vec3::ZERO);
        assert_eq!(decal.lifetime, 10.0);
        assert_eq!(decal.opacity, 1.0);
    }

    #[test]
    fn test_decal_update() {
        let material = DecalMaterial::new(1);
        let mut decal = Decal::new(
            0,
            Vec3::ZERO,
            Vec3::Y,
            Vec2::new(2.0, 2.0),
            material,
            5.0,
        );

        decal.fade_time = 2.0;
        decal.update(3.0);

        assert_eq!(decal.lifetime, 2.0);
        assert_eq!(decal.opacity, 1.0); // Still above fade threshold

        decal.update(1.0);
        assert_eq!(decal.lifetime, 1.0);
        assert_eq!(decal.opacity, 0.5); // In fade period
    }

    #[test]
    fn test_decal_expiration() {
        let material = DecalMaterial::new(1);
        let mut decal = Decal::new(
            0,
            Vec3::ZERO,
            Vec3::Y,
            Vec2::new(2.0, 2.0),
            material,
            1.0,
        );

        assert!(!decal.is_expired());

        decal.update(2.0);
        assert!(decal.is_expired());
    }

    #[test]
    fn test_decal_projection_matrix() {
        let material = DecalMaterial::new(1);
        let decal = Decal::new(
            0,
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::Y,
            Vec2::new(2.0, 2.0),
            material,
            10.0,
        );

        let proj = decal.get_projection_matrix();

        // Point at decal center should transform to near origin
        let local = proj.transform_point3(decal.position);
        assert!(local.length() < 0.1);
    }

    #[test]
    fn test_decal_blend_modes() {
        assert_ne!(DecalBlendMode::Alpha, DecalBlendMode::Additive);
        assert_eq!(DecalBlendMode::Alpha, DecalBlendMode::Alpha);
    }
}
