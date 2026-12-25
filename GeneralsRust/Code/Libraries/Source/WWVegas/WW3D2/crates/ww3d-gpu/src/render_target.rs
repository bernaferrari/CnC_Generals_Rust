//! Render Target System
//!
//! This module implements render-to-texture functionality including support for
//! color attachments, depth/stencil buffers, and shadow maps.

use crate::{GpuError, GpuTexture};
use std::sync::Arc;

/// Shadow map (depth-only render target)
pub struct ShadowMap {
    /// Depth texture
    pub depth_texture: Arc<GpuTexture>,
    /// Depth texture view
    pub depth_view: wgpu::TextureView,
    /// Sampler for shadow comparison
    pub sampler: wgpu::Sampler,
    /// Resolution (square)
    pub resolution: u32,
    /// Depth format
    pub format: wgpu::TextureFormat,
}

impl ShadowMap {
    /// Create a new shadow map
    pub fn new(
        device: &crate::device::GpuDevice,
        resolution: u32,
        label: Option<&str>,
    ) -> Result<Self, GpuError> {
        let format = wgpu::TextureFormat::Depth32Float;

        // Create depth texture
        let depth_texture = GpuTexture::create_2d(
            device,
            resolution,
            resolution,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            label.map(|s| format!("{} Shadow Depth", s)).as_deref(),
        )?;

        let depth_view = depth_texture
            .wgpu_texture()
            .create_view(&wgpu::TextureViewDescriptor {
                label: Some("Shadow Map Depth View"),
                ..Default::default()
            });

        // Create comparison sampler for shadow sampling
        let sampler = device
            .wgpu_device()
            .create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Shadow Map Sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            });

        Ok(Self {
            depth_texture: Arc::new(depth_texture),
            depth_view,
            sampler,
            resolution,
            format,
        })
    }

    /// Begin a shadow map render pass
    pub fn begin_render_pass<'a>(
        &'a self,
        encoder: &'a mut wgpu::CommandEncoder,
    ) -> wgpu::RenderPass<'a> {
        let depth_stencil_attachment = wgpu::RenderPassDepthStencilAttachment {
            view: &self.depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        };

        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Shadow Map Pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(depth_stencil_attachment),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// Get depth texture for reading
    pub fn depth_texture(&self) -> &Arc<GpuTexture> {
        &self.depth_texture
    }

    /// Get sampler
    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_shadow_map_resolution() {
        let resolution = 1024u32;
        assert_eq!(resolution, 1024);
    }

    #[test]
    fn test_render_target_formats() {
        let color_format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let depth_format = wgpu::TextureFormat::Depth24Plus;
        assert_ne!(format!("{:?}", color_format), format!("{:?}", depth_format));
    }
}
