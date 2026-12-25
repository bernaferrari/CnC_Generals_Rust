//! Uniform Buffer Management for WW3D Rendering
//!
//! This module defines the uniform buffer structures used in the rendering pipeline.
//! Uniforms are organized by update frequency:
//! - FrameUniforms: Updated once per frame (camera, lighting, fog)
//! - ObjectUniforms: Updated per object (model matrix, bone transforms)
//! - MaterialUniforms: Updated per material pass (colors, shininess)
//!
//! Reference: GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/dx8wrapper.h (shader state)

use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;
use wgpu::util::DeviceExt;

/// Per-object uniforms - updated per object/mesh
/// Contains transformation and skinning data
///
/// WGSL Layout:
/// ```wgsl
/// struct ObjectUniforms {
///     model_matrix: mat4x4<f32>,           // Offset: 0,    Size: 64
///     bone_matrices: array<mat4x4<f32>, 64>,  // Offset: 64,   Size: 4096
///     object_color: vec4<f32>,             // Offset: 4160, Size: 16
/// }
/// ```
/// Total size: 4176 bytes (padded to 4192 for alignment)
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ObjectUniforms {
    /// Model-to-world transformation matrix
    pub model_matrix: Mat4,

    /// Bone transformation matrices for skinning (up to 64 bones)
    /// C++ Reference: dx8wrapper.h MAX_VERTEX_SHADER_CONSTANTS
    pub bone_matrices: [Mat4; 64],

    /// Per-object color tint
    pub object_color: Vec4,
}

impl Default for ObjectUniforms {
    fn default() -> Self {
        Self {
            model_matrix: Mat4::IDENTITY,
            bone_matrices: [Mat4::IDENTITY; 64],
            object_color: Vec4::ONE,
        }
    }
}

impl ObjectUniforms {
    /// Create new object uniforms
    pub fn new(model_matrix: Mat4) -> Self {
        Self {
            model_matrix,
            bone_matrices: [Mat4::IDENTITY; 64],
            object_color: Vec4::ONE,
        }
    }

    /// Set object color tint
    pub fn with_color(mut self, color: Vec4) -> Self {
        self.object_color = color;
        self
    }

    /// Create a uniform buffer on the GPU
    pub fn create_buffer(&self, device: &wgpu::Device) -> wgpu::Buffer {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Object Uniforms Buffer"),
            contents: bytemuck::cast_slice(&[*self]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        })
    }

    /// Update an existing buffer
    pub fn update_buffer(&self, queue: &wgpu::Queue, buffer: &wgpu::Buffer) {
        queue.write_buffer(buffer, 0, bytemuck::cast_slice(&[*self]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_object_uniforms_size() {
        // Bone matrices: 64 * 64 bytes = 4096
        // Model matrix: 64 bytes
        // Object color: 16 bytes
        // Total: 4176 bytes
        assert_eq!(std::mem::size_of::<ObjectUniforms>(), 4176);
    }

    #[test]
    fn test_object_uniforms_with_bones() {
        let bones = vec![Mat4::from_scale(Vec3::new(2.0, 2.0, 2.0)); 32];
        let uniforms = ObjectUniforms::with_bones(Mat4::IDENTITY, &bones);

        assert_eq!(uniforms.bone_matrices[0], bones[0]);
        assert_eq!(uniforms.bone_matrices[31], bones[31]);
        assert_eq!(uniforms.bone_matrices[32], Mat4::IDENTITY); // Rest should be identity
    }

}
