//! Shadow Rendering System
//!
//! Provides dynamic shadow mapping with support for multiple shadow casters,
//! cascaded shadow maps, and soft shadows.

use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{
    BindGroup, BindGroupLayout, Buffer, BufferUsages, Device, Extent3d, Queue, Sampler,
    SamplerBindingType, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureView, TextureViewDescriptor,
};

use super::EffectsError;

/// Shadow map resolution
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowMapResolution {
    Low = 512,
    Medium = 1024,
    High = 2048,
    Ultra = 4096,
}

/// Shadow quality settings
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowQuality {
    /// No shadows
    None,
    /// Hard shadows, single shadow map
    Low,
    /// Soft shadows with PCF
    Medium,
    /// Cascaded shadow maps with PCF
    High,
    /// CSM with PCF and high resolution
    Ultra,
}

impl ShadowQuality {
    /// Get shadow map resolution for this quality
    pub fn resolution(self) -> ShadowMapResolution {
        match self {
            ShadowQuality::None => ShadowMapResolution::Low,
            ShadowQuality::Low => ShadowMapResolution::Low,
            ShadowQuality::Medium => ShadowMapResolution::Medium,
            ShadowQuality::High => ShadowMapResolution::High,
            ShadowQuality::Ultra => ShadowMapResolution::Ultra,
        }
    }

    /// Get number of cascades
    pub fn cascade_count(self) -> u32 {
        match self {
            ShadowQuality::High => 3,
            ShadowQuality::Ultra => 4,
            _ => 1,
        }
    }
}

/// Shadow caster configuration
#[derive(Debug, Clone)]
pub struct ShadowCaster {
    /// Light position
    pub position: Vec3,

    /// Light direction (for directional lights)
    pub direction: Vec3,

    /// Is directional light (vs point light)
    pub is_directional: bool,

    /// Shadow map index
    pub shadow_map_index: usize,

    /// Projection matrix for shadow mapping
    pub projection: Mat4,

    /// View matrix for shadow mapping
    pub view: Mat4,

    /// Shadow bias to prevent acne
    pub bias: f32,

    /// Shadow intensity (0.0 = no shadow, 1.0 = full shadow)
    pub intensity: f32,

    /// Maximum shadow distance
    pub max_distance: f32,
}

impl ShadowCaster {
    /// Create a directional shadow caster
    pub fn directional(
        direction: Vec3,
        shadow_map_index: usize,
        frustum_size: f32,
        near: f32,
        far: f32,
    ) -> Self {
        let dir_normalized = direction.normalize();

        // Create orthographic projection for directional light
        let projection = Mat4::orthographic_rh(
            -frustum_size,
            frustum_size,
            -frustum_size,
            frustum_size,
            near,
            far,
        );

        // Create view matrix looking along light direction
        let position = Vec3::ZERO - dir_normalized * (far / 2.0);
        let target = Vec3::ZERO;
        let up = if dir_normalized.y.abs() < 0.9 {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            Vec3::new(1.0, 0.0, 0.0)
        };

        let view = Mat4::look_at_rh(position, target, up);

        Self {
            position,
            direction: dir_normalized,
            is_directional: true,
            shadow_map_index,
            projection,
            view,
            bias: 0.005,
            intensity: 0.7,
            max_distance: far,
        }
    }

    /// Create a point light shadow caster
    pub fn point(position: Vec3, shadow_map_index: usize, range: f32) -> Self {
        // Use perspective projection for point light
        let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, 1.0, 0.1, range);

        // Default view matrix (will be updated per face for cubemap)
        let view = Mat4::look_at_rh(
            position,
            position + Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(0.0, 1.0, 0.0),
        );

        Self {
            position,
            direction: Vec3::new(0.0, -1.0, 0.0),
            is_directional: false,
            shadow_map_index,
            projection,
            view,
            bias: 0.01,
            intensity: 0.6,
            max_distance: range,
        }
    }

    /// Update view matrix for a specific direction
    pub fn update_view(&mut self, target: Vec3, up: Vec3) {
        self.view = Mat4::look_at_rh(self.position, target, up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shadow_caster_directional() {
        crate::test_support::ensure_ambient_host();
        let caster = ShadowCaster::directional(Vec3::new(0.0, -1.0, 0.0), 0, 50.0, 0.1, 100.0);

        assert!(caster.is_directional);
        assert_eq!(caster.shadow_map_index, 0);
        assert_eq!(caster.max_distance, 100.0);
    }

    #[test]
    fn test_shadow_caster_point() {
        crate::test_support::ensure_ambient_host();
        let caster = ShadowCaster::point(Vec3::new(0.0, 10.0, 0.0), 1, 50.0);

        assert!(!caster.is_directional);
        assert_eq!(caster.shadow_map_index, 1);
        assert_eq!(caster.max_distance, 50.0);
    }

}
