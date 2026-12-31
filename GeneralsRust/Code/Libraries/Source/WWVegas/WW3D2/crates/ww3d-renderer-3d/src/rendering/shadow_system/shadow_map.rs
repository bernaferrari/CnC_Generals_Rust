//! Shadow Map Implementation
//!
//! Core shadow mapping functionality for different light types.

use glam::{Mat4, Vec3, Vec4};
use std::sync::Arc;
use wgpu::{BindGroup, BindGroupLayout, Device, Queue, Sampler, Texture, TextureView};

/// Shadow map quality levels
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShadowQuality {
    Low = 512,
    Medium = 1024,
    High = 2048,
    Ultra = 4096,
}

impl ShadowQuality {

    pub fn resolution(self) -> u32 {
        self as u32
    }
}

/// Shadow map filter modes
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShadowFilterMode {
    None,   // Hard shadows
    Pcf2x2, // 2x2 PCF
    Pcf4x4, // 4x4 PCF
    Pcf8x8, // 8x8 PCF
    Soft,   // Soft shadows with blur
}

/// Shadow bias settings
#[derive(Debug, Clone)]
pub struct ShadowBias {
    pub constant_bias: f32,
    pub slope_scale_bias: f32,
    pub normal_offset_bias: f32,
}

impl Default for ShadowBias {
    fn default() -> Self {
        Self {
            constant_bias: 0.005,
            slope_scale_bias: 0.5,
            normal_offset_bias: 0.01,
        }
    }
}

/// Base shadow map structure
pub struct ShadowMap {
    /// Shadow map texture
    pub texture: Arc<Texture>,
    /// Shadow map texture view
    pub view: Arc<TextureView>,
    /// Shadow map sampler
    pub sampler: Arc<Sampler>,
    /// Bind group for shadow sampling
    pub bind_group: Arc<BindGroup>,
    /// Bind group layout
    pub bind_group_layout: Arc<BindGroupLayout>,
    /// Shadow map size
    pub size: u32,
    /// Light view-projection matrix
    pub light_vp_matrix: Mat4,
    /// Quality level
    pub quality: ShadowQuality,
    /// Filter mode
    pub filter_mode: ShadowFilterMode,
    /// Bias settings
    pub bias: ShadowBias,
    /// Near plane
    pub near_plane: f32,
    /// Far plane
    pub far_plane: f32,
}

impl ShadowMap {
    /// Create a new shadow map
    pub fn new(device: &Device, quality: ShadowQuality, filter_mode: ShadowFilterMode) -> Self {
        let size = quality as u32;

        // Create shadow map texture
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Shadow Map Texture"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Create sampler based on filter mode
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Shadow Map Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: match filter_mode {
                ShadowFilterMode::None => wgpu::FilterMode::Nearest,
                _ => wgpu::FilterMode::Linear,
            },
            min_filter: match filter_mode {
                ShadowFilterMode::None => wgpu::FilterMode::Nearest,
                _ => wgpu::FilterMode::Linear,
            },
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 1.0,
            compare: Some(wgpu::CompareFunction::LessEqual),
            anisotropy_clamp: 1,
            border_color: None,
        });

        // Create bind group layout
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Shadow Map Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        // Create bind group
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Shadow Map Bind Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        Self {
            texture: Arc::new(texture),
            view: Arc::new(view),
            sampler: Arc::new(sampler),
            bind_group: Arc::new(bind_group),
            bind_group_layout: Arc::new(bind_group_layout),
            size,
            light_vp_matrix: Mat4::IDENTITY,
            quality,
            filter_mode,
            bias: ShadowBias::default(),
            near_plane: 0.1,
            far_plane: 100.0,
        }
    }

    /// Get shadow map statistics
    pub fn get_stats(&self) -> ShadowMapStats {
        ShadowMapStats {
            size: self.size,
            memory_usage: self.size * self.size * 4, // 4 bytes per depth pixel
            quality: self.quality,
            filter_mode: self.filter_mode,
        }
    }
}

/// Shadow map statistics
#[derive(Debug, Clone)]
pub struct ShadowMapStats {
    pub size: u32,
    pub memory_usage: u32,
    pub quality: ShadowQuality,
    pub filter_mode: ShadowFilterMode,
}

/// Primitive description for one shadow caster submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowCasterPrimitive {
    NonIndexed {
        vertex_count: u32,
        first_vertex: u32,
    },
    Indexed {
        index_count: u32,
        first_index: u32,
        base_vertex: i32,
    },
}

/// Render submission for a shadow-casting object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowCasterSubmission {
    pub primitive: ShadowCasterPrimitive,
    pub first_instance: u32,
    pub instance_count: u32,
}

impl ShadowCasterSubmission {
    /// Inspect a raw shadow queue entry on demand. This describes primitive
    /// counts, including skins, not the rigid sun occluders selected for stencil.
    pub fn from_mesh(mesh: &crate::rendering::mesh_system::MeshClass) -> Option<Self> {
        if !mesh.permits_scene_draw() || mesh.is_decal_instance {
            return None;
        }
        let model = mesh.model.as_ref()?;
        if model.index_count > 0 {
            return Some(Self::indexed_triangles(model.index_count));
        }
        let vertices = if model.vertex_count > 0 {
            model.vertex_count
        } else {
            (model.triangles.len() as u32).saturating_mul(3)
        };
        (vertices != 0).then(|| Self::triangles(vertices))
    }

    pub fn triangles(vertex_count: u32) -> Self {
        Self {
            primitive: ShadowCasterPrimitive::NonIndexed {
                vertex_count,
                first_vertex: 0,
            },
            first_instance: 0,
            instance_count: 1,
        }
    }

    pub fn indexed_triangles(index_count: u32) -> Self {
        Self {
            primitive: ShadowCasterPrimitive::Indexed {
                index_count,
                first_index: 0,
                base_vertex: 0,
            },
            first_instance: 0,
            instance_count: 1,
        }
    }

    pub fn is_renderable(&self) -> bool {
        if self.instance_count == 0 {
            return false;
        }
        match self.primitive {
            ShadowCasterPrimitive::NonIndexed { vertex_count, .. } => vertex_count > 0,
            ShadowCasterPrimitive::Indexed { index_count, .. } => index_count > 0,
        }
    }
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[test]
    fn test_shadow_map_creation() {
        // Note: This test would require a WGPU device, so it's just a structure test
        let bias = ShadowBias::default();
        assert_eq!(bias.constant_bias, 0.005);
        assert_eq!(bias.slope_scale_bias, 0.5);
        assert_eq!(bias.normal_offset_bias, 0.01);
    }

    #[test]
    fn test_shadow_quality_sizes() {
        assert_eq!(ShadowQuality::Low as u32, 512);
        assert_eq!(ShadowQuality::Medium as u32, 1024);
        assert_eq!(ShadowQuality::High as u32, 2048);
        assert_eq!(ShadowQuality::Ultra as u32, 4096);
    }

    #[test]
    fn test_shadow_caster_submission_validation() {
        assert!(ShadowCasterSubmission::triangles(3).is_renderable());
        assert!(ShadowCasterSubmission::indexed_triangles(6).is_renderable());

        let invalid = ShadowCasterSubmission {
            primitive: ShadowCasterPrimitive::NonIndexed {
                vertex_count: 0,
                first_vertex: 0,
            },
            first_instance: 0,
            instance_count: 1,
        };
        assert!(!invalid.is_renderable());
    }

    #[test]
    fn zero_instances_or_indices_do_not_draw() {
        assert!(!ShadowCasterSubmission::indexed_triangles(0).is_renderable());
        let mut submission = ShadowCasterSubmission::triangles(12);
        submission.instance_count = 0;
        assert!(!submission.is_renderable());
    }

    #[test]
    fn shadow_submission_prefers_indexed_geometry() {
        let mut mesh = crate::rendering::mesh_system::MeshClass::new();
        let mut model = crate::rendering::mesh_system::MeshModelClass::new("indexed");
        model.index_count = 36;
        model.vertex_count = 24;
        mesh.model = Some(Arc::new(model));

        let submission = ShadowCasterSubmission::from_mesh(&mesh).expect("submission");
        assert!(matches!(
            submission.primitive,
            ShadowCasterPrimitive::Indexed {
                index_count: 36,
                ..
            }
        ));
    }

    #[test]
    fn shadow_submission_falls_back_to_vertex_geometry() {
        let mut mesh = crate::rendering::mesh_system::MeshClass::new();
        let mut model = crate::rendering::mesh_system::MeshModelClass::new("vertex");
        model.index_count = 0;
        model.vertex_count = 18;
        mesh.model = Some(Arc::new(model));

        let submission = ShadowCasterSubmission::from_mesh(&mesh).expect("submission");
        assert!(matches!(
            submission.primitive,
            ShadowCasterPrimitive::NonIndexed {
                vertex_count: 18,
                ..
            }
        ));
    }

    #[test]
    fn shadow_submission_skips_hidden_or_decal_meshes() {
        let mut hidden = crate::rendering::mesh_system::MeshClass::new();
        hidden.is_hidden = true;
        hidden.model = Some(Arc::new(crate::rendering::mesh_system::MeshModelClass::new(
            "hidden",
        )));
        assert!(ShadowCasterSubmission::from_mesh(&hidden).is_none());

        let mut decal = crate::rendering::mesh_system::MeshClass::new();
        let mut model = crate::rendering::mesh_system::MeshModelClass::new("decal");
        model.index_count = 6;
        decal.model = Some(Arc::new(model));
        decal.is_decal_instance = true;
        assert!(ShadowCasterSubmission::from_mesh(&decal).is_none());
    }
}
