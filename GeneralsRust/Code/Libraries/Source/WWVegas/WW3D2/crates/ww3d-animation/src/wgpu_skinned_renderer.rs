//! WGPU Skinned Mesh Renderer
//!
//! Provides GPU-accelerated rendering for W3D skinned meshes with skeletal animation.
//! Implements vertex skinning on the GPU using bone matrices in uniform buffers.
//!
//! Reference: Modern GPU skinning techniques, wgpu best practices
use crate::skeletal_animation::{AnimatedModel, MAX_BONES, SkeletonState};
use crate::w3d_model_loader::{W3DMeshData, W3DModel};
use glam::Vec3;
use std::mem;
use wgpu::util::DeviceExt;

/// Vertex format for skinned meshes
/// Compatible with WGPU vertex buffers
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkinnedVertex {
    /// Position in model space
    pub position: [f32; 3],
    /// Normal vector
    pub normal: [f32; 3],
    /// Texture coordinates
    pub tex_coord: [f32; 2],
    /// Bone index (single bone per vertex in W3D format)
    pub bone_index: u32,
    /// Bone weight (always 1.0 in W3D)
    pub bone_weight: f32,
    /// Padding to align to 16 bytes
    pub _padding: [f32; 2],
}

impl SkinnedVertex {
    /// Get vertex buffer layout for WGPU
    pub fn desc<'a>() -> wgpu::VertexBufferLayout<'a> {
        wgpu::VertexBufferLayout {
            array_stride: mem::size_of::<SkinnedVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                // Position
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                // Normal
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 3]>() as wgpu::BufferAddress,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                // TexCoord
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 6]>() as wgpu::BufferAddress,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                // Bone Index
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 8]>() as wgpu::BufferAddress,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Uint32,
                },
                // Bone Weight
                wgpu::VertexAttribute {
                    offset: (mem::size_of::<[f32; 8]>() + mem::size_of::<u32>())
                        as wgpu::BufferAddress,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32,
                },
            ],
        }
    }
}

/// Uniform buffer for bone matrices
/// Must match shader layout exactly
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BoneMatricesUniform {
    /// Bone skinning matrices (up to MAX_BONES)
    pub matrices: [[f32; 16]; MAX_BONES],
}

impl Default for BoneMatricesUniform {
    fn default() -> Self {
        Self {
            matrices: [[0.0; 16]; MAX_BONES],
        }
    }
}

impl BoneMatricesUniform {
    /// Create from skeleton state
    pub fn from_skeleton(skeleton: &SkeletonState) -> Self {
        let mut uniform = Self::default();
        let matrices = skeleton.get_skinning_matrices();

        for (i, matrix) in matrices.iter().enumerate().take(MAX_BONES) {
            uniform.matrices[i] = matrix.to_cols_array();
        }

        uniform
    }

    /// Create from animated model
    pub fn from_model(model: &AnimatedModel) -> Self {
        Self::from_skeleton(&model.skeleton)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skinned_vertex_size() {
        // Ensure vertex struct is properly aligned
        assert_eq!(mem::size_of::<SkinnedVertex>(), 48);
        assert_eq!(mem::align_of::<SkinnedVertex>(), 4);
    }

    #[test]
    fn test_bone_uniform_size() {
        // Verify uniform buffer size
        let expected_size = MAX_BONES * 16 * 4; // 256 matrices * 16 floats * 4 bytes
        assert_eq!(mem::size_of::<BoneMatricesUniform>(), expected_size);
    }

    #[test]
    fn test_bone_uniform_creation() {
        let uniform = BoneMatricesUniform::default();
        // All matrices should be zero-initialized
        assert_eq!(uniform.matrices[0][0], 0.0);
        assert_eq!(uniform.matrices[MAX_BONES - 1][15], 0.0);
    }
}
