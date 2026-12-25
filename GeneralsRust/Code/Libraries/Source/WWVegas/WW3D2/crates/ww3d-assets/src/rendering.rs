use crate::animation::BoneTransform;
/// Rendering integration layer
///
/// This module provides the rendering backend abstraction for wgpu integration,
/// vertex/index buffer management, and GPU resource handling
use crate::material::{Material, Shader};
use crate::texture::TextureBase;
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::Arc;
use ww3d_core::errors::W3DResult;

/// Vertex format for mesh rendering
///
/// # Safety
///
/// This type is marked as `Pod` and `Zeroable` for safe byte conversion.
/// The #[repr(C)] ensures stable memory layout for GPU buffer uploads.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub color: Vec4,
}

/// GPU buffer handle
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BufferHandle(pub u64);

/// GPU texture handle
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureHandle(pub u64);

/// GPU pipeline handle
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PipelineHandle(pub u64);

/// Render command types
#[derive(Debug, Clone)]
pub enum RenderCommand {
    SetPipeline(PipelineHandle),
    SetVertexBuffer(BufferHandle),
    SetIndexBuffer(BufferHandle),
    SetTexture {
        stage: u32,
        handle: TextureHandle,
    },
    SetUniformBuffer {
        binding: u32,
        handle: BufferHandle,
    },
    DrawIndexed {
        index_count: u32,
        instance_count: u32,
        first_index: u32,
    },
    Draw {
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
    },
}

/// GPU mesh resource
#[derive(Debug)]
pub struct GpuMesh {
    pub vertex_buffer: BufferHandle,
    pub index_buffer: BufferHandle,
    pub index_count: u32,
    pub material: Option<Arc<Material>>,
}

/// GPU skinned mesh resource
#[derive(Debug)]
pub struct GpuSkinnedMesh {
    pub vertex_buffer: BufferHandle,
    pub index_buffer: BufferHandle,
    pub bone_buffer: BufferHandle,
    pub index_count: u32,
    pub bone_count: usize,
    pub material: Option<Arc<Material>>,
}

/// Rendering backend trait. Callers that share a backend across native threads
/// can require `Send + Sync` on their concrete type or trait object.
pub trait RenderBackend {
    /// Create vertex buffer
    fn create_vertex_buffer(&mut self, data: &[u8], size: u64) -> W3DResult<BufferHandle>;

    /// Create index buffer
    fn create_index_buffer(&mut self, data: &[u8], size: u64) -> W3DResult<BufferHandle>;

    /// Create uniform buffer
    fn create_uniform_buffer(&mut self, size: u64) -> W3DResult<BufferHandle>;

    /// Update buffer data
    fn update_buffer(&mut self, handle: BufferHandle, data: &[u8], offset: u64) -> W3DResult<()>;

    /// Create texture
    fn create_texture(&mut self, texture: &TextureBase) -> W3DResult<TextureHandle>;

    /// Create render pipeline
    fn create_pipeline(
        &mut self,
        shader: &Shader,
        vertex_layout: &str,
    ) -> W3DResult<PipelineHandle>;

    /// Destroy buffer
    fn destroy_buffer(&mut self, handle: BufferHandle);

    /// Destroy texture
    fn destroy_texture(&mut self, handle: TextureHandle);

    /// Destroy pipeline
    fn destroy_pipeline(&mut self, handle: PipelineHandle);

    /// Submit render commands
    fn submit_commands(&mut self, commands: &[RenderCommand]) -> W3DResult<()>;

    /// Begin frame
    fn begin_frame(&mut self);

    /// End frame
    fn end_frame(&mut self);
}

/// Renderer managing GPU resources and rendering through an exclusively borrowed backend.
///
/// The backend stays owned by its caller and can be borrowed again after the
/// renderer is dropped. Thread-safety follows the backend's own auto traits.
pub struct Renderer<'a, B: RenderBackend + ?Sized> {
    backend: &'a mut B,
    meshes: HashMap<String, GpuMesh>,
    skinned_meshes: HashMap<String, GpuSkinnedMesh>,
    textures: HashMap<String, TextureHandle>,
    pipelines: HashMap<u32, PipelineHandle>,
    #[allow(dead_code)] // C++ parity
    next_handle_id: u64,
}

impl<'a, B: RenderBackend + ?Sized> Renderer<'a, B> {
    pub fn new(backend: &'a mut B) -> Self {
        Self {
            backend,
            meshes: HashMap::new(),
            skinned_meshes: HashMap::new(),
            textures: HashMap::new(),
            pipelines: HashMap::new(),
            next_handle_id: 1,
        }
    }

    #[allow(dead_code)] // C++ parity
    fn allocate_handle(&mut self) -> u64 {
        let handle = self.next_handle_id;
        self.next_handle_id += 1;
        handle
    }

    /// Update bone transforms for skinned mesh
    ///
    /// # Safety
    ///
    /// This function uses `bytemuck::cast_slice` to safely convert Mat4 matrices to bytes.
    /// Mat4 from glam is a `Pod` type with well-defined memory layout.
    pub fn update_bone_transforms(
        &mut self,
        name: &str,
        transforms: &[BoneTransform],
    ) -> W3DResult<()> {
        if let Some(mesh) = self.skinned_meshes.get(name) {
            // Convert bone transforms to matrices
            let matrices: Vec<Mat4> = transforms.iter().map(|t| t.to_matrix()).collect();

            // Convert to bytes safely using bytemuck
            let bone_data: &[u8] = bytemuck::cast_slice(&matrices);

            self.backend.update_buffer(mesh.bone_buffer, bone_data, 0)?;
        }

        Ok(())
    }

    /// Get or create pipeline for shader
    pub fn get_or_create_pipeline(&mut self, shader: &Shader) -> W3DResult<PipelineHandle> {
        let shader_bits = shader.bits();

        if let Some(&handle) = self.pipelines.get(&shader_bits) {
            return Ok(handle);
        }

        let handle = self.backend.create_pipeline(shader, "default")?;
        self.pipelines.insert(shader_bits, handle);
        Ok(handle)
    }

    /// Draw mesh
    pub fn draw_mesh(&mut self, name: &str, _world_transform: Mat4) -> W3DResult<()> {
        // Extract data we need before borrowing self mutably
        let mesh_data = if let Some(mesh) = self.meshes.get(name) {
            let pipeline_shader = mesh
                .material
                .as_ref()
                .and_then(|m| m.primary_pass())
                .map(|p| p.shader);
            let textures: Vec<(usize, String)> = mesh
                .material
                .as_ref()
                .and_then(|m| m.primary_pass())
                .map(|p| {
                    p.textures
                        .iter()
                        .enumerate()
                        .filter_map(|(i, t)| t.as_ref().map(|tex| (i, tex.name.clone())))
                        .collect()
                })
                .unwrap_or_default();
            Some((
                mesh.vertex_buffer,
                mesh.index_buffer,
                mesh.index_count,
                pipeline_shader,
                textures,
            ))
        } else {
            None
        };

        if let Some((vb, ib, index_count, pipeline_shader, textures)) = mesh_data {
            let mut commands = Vec::new();

            // Set up pipeline
            if let Some(shader) = pipeline_shader {
                let pipeline = self.get_or_create_pipeline(&shader)?;
                commands.push(RenderCommand::SetPipeline(pipeline));
            }

            // Bind textures
            for (i, tex_name) in textures {
                if let Some(&handle) = self.textures.get(&tex_name) {
                    commands.push(RenderCommand::SetTexture {
                        stage: i as u32,
                        handle,
                    });
                }
            }

            // Set buffers
            commands.push(RenderCommand::SetVertexBuffer(vb));
            commands.push(RenderCommand::SetIndexBuffer(ib));

            // Draw
            commands.push(RenderCommand::DrawIndexed {
                index_count,
                instance_count: 1,
                first_index: 0,
            });

            self.backend.submit_commands(&commands)?;
        }

        Ok(())
    }

    /// Begin rendering frame
    pub fn begin_frame(&mut self) {
        self.backend.begin_frame();
    }

    /// End rendering frame
    pub fn end_frame(&mut self) {
        self.backend.end_frame();
    }

    /// Clear all resources
    pub fn clear(&mut self) {
        for (_, mesh) in self.meshes.drain() {
            self.backend.destroy_buffer(mesh.vertex_buffer);
            self.backend.destroy_buffer(mesh.index_buffer);
        }

        for (_, mesh) in self.skinned_meshes.drain() {
            self.backend.destroy_buffer(mesh.vertex_buffer);
            self.backend.destroy_buffer(mesh.index_buffer);
            self.backend.destroy_buffer(mesh.bone_buffer);
        }

        for (_, handle) in self.textures.drain() {
            self.backend.destroy_texture(handle);
        }

        for (_, handle) in self.pipelines.drain() {
            self.backend.destroy_pipeline(handle);
        }
    }

    /// Get mesh count
    pub fn mesh_count(&self) -> usize {
        self.meshes.len() + self.skinned_meshes.len()
    }

    /// Get texture count
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test that Vertex is properly Pod-compatible for safe byte conversion
    #[test]
    fn test_vertex_pod_safety() {
        let vertices = vec![
            Vertex {
                position: Vec3::new(1.0, 2.0, 3.0),
                normal: Vec3::new(0.0, 1.0, 0.0),
                uv: Vec2::new(0.5, 0.5),
                color: Vec4::new(1.0, 1.0, 1.0, 1.0),
            },
            Vertex {
                position: Vec3::new(4.0, 5.0, 6.0),
                normal: Vec3::new(0.0, 0.0, 1.0),
                uv: Vec2::new(0.25, 0.75),
                color: Vec4::new(0.5, 0.5, 0.5, 1.0),
            },
        ];

        // Safe conversion using bytemuck - this is what we use in upload_mesh
        let bytes: &[u8] = bytemuck::cast_slice(&vertices);

        // Verify size calculation is correct
        let expected_size = vertices.len() * std::mem::size_of::<Vertex>();
        assert_eq!(bytes.len(), expected_size);

        // Verify we can convert back safely
        let vertices_back: &[Vertex] = bytemuck::cast_slice(bytes);
        assert_eq!(vertices_back.len(), vertices.len());
        assert_eq!(vertices_back[0].position, vertices[0].position);
        assert_eq!(vertices_back[1].uv, vertices[1].uv);
    }

    /// Test that u32 indices can be safely converted to bytes
    #[test]
    fn test_index_buffer_pod_safety() {
        let indices: Vec<u32> = vec![0, 1, 2, 3, 4, 5];

        // Safe conversion using bytemuck
        let bytes: &[u8] = bytemuck::cast_slice(&indices);

        let expected_size = indices.len() * std::mem::size_of::<u32>();
        assert_eq!(bytes.len(), expected_size);

        // Verify round-trip
        let indices_back: &[u32] = bytemuck::cast_slice(bytes);
        assert_eq!(indices_back, indices.as_slice());
    }

    /// Test that Mat4 bone transforms can be safely converted to bytes
    #[test]
    fn test_bone_transform_pod_safety() {
        let matrices = vec![
            Mat4::IDENTITY,
            Mat4::from_scale(Vec3::new(2.0, 2.0, 2.0)),
            Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
        ];

        // Safe conversion using bytemuck
        let bytes: &[u8] = bytemuck::cast_slice(&matrices);

        let expected_size = matrices.len() * std::mem::size_of::<Mat4>();
        assert_eq!(bytes.len(), expected_size);

        // Verify round-trip
        let matrices_back: &[Mat4] = bytemuck::cast_slice(bytes);
        assert_eq!(matrices_back.len(), matrices.len());
        for (original, converted) in matrices.iter().zip(matrices_back.iter()) {
            assert_eq!(original, converted);
        }
    }

    /// Test that empty vertex arrays don't cause issues
    #[test]
    fn test_empty_vertex_buffer_safety() {
        let vertices: Vec<Vertex> = vec![];
        let bytes: &[u8] = bytemuck::cast_slice(&vertices);
        assert_eq!(bytes.len(), 0);
    }

}
