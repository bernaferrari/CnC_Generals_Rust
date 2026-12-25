//! WGPU Texture Management
//!
//! This module handles texture creation, management, and operations for WGPU,
//! equivalent to the DirectX8 texture functionality.

use crate::core::WW3DFormat;
use crate::core::error::{Error, Result};
use image::{ImageBuffer, Rgba};
use std::sync::Arc;
use wgpu::{
    Device, Queue, Sampler, Texture, TextureDescriptor, TextureView, TextureViewDescriptor,
};
/// WGPU Texture wrapper
#[derive(Debug)]
pub struct WgpuTexture {
    /// WGPU texture handle
    texture: Arc<Texture>,
    /// Texture view
    view: Arc<TextureView>,
    /// Texture sampler
    sampler: Arc<Sampler>,
    /// Texture format
    format: wgpu::TextureFormat,
    /// Texture dimensions
    size: wgpu::Extent3d,
    /// Mip level count
    mip_levels: u32,
    /// Reference count
    ref_count: std::sync::atomic::AtomicU32,
}

impl WgpuTexture {
    /// Create a new texture
    pub fn new(device: &Device, descriptor: &TextureDescriptor) -> Result<Self> {
        let texture = device.create_texture(descriptor);
        let view = texture.create_view(&TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        Ok(Self {
            texture: Arc::new(texture),
            view: Arc::new(view),
            sampler: Arc::new(sampler),
            format: descriptor.format,
            size: descriptor.size,
            mip_levels: descriptor.mip_level_count,
            ref_count: std::sync::atomic::AtomicU32::new(1),
        })
    }

    /// Create depth texture
    pub fn depth_texture(
        device: &Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        label: Option<&str>,
    ) -> Result<Self> {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let descriptor = TextureDescriptor {
            label,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };

        Self::new(device, &descriptor)
    }

    /// Get the WGPU texture handle
    pub fn texture(&self) -> &Arc<Texture> {
        &self.texture
    }

    /// Get the texture view
    pub fn view(&self) -> &Arc<TextureView> {
        &self.view
    }

    /// Get the texture sampler
    pub fn sampler(&self) -> &Arc<Sampler> {
        &self.sampler
    }

    /// Get texture format
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Get texture size
    pub fn size(&self) -> wgpu::Extent3d {
        self.size
    }

    /// Get width
    pub fn width(&self) -> u32 {
        self.size.width
    }

    /// Get height
    pub fn height(&self) -> u32 {
        self.size.height
    }

    /// Get mip levels
    pub fn mip_levels(&self) -> u32 {
        self.mip_levels
    }

    /// Update texture data
    pub fn update_data(
        &self,
        queue: &Queue,
        data: &[u8],
        mip_level: u32,
        origin: wgpu::Origin3d,
        size: wgpu::Extent3d,
    ) -> Result<()> {
        if mip_level >= self.mip_levels {
            return Err(Error::InvalidMipLevel(format!(
                "Mip level {} >= max levels {}",
                mip_level, self.mip_levels
            )));
        }

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level,
                origin,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.bytes_per_row_for_mip_level(mip_level)),
                rows_per_image: Some(size.height),
            },
            size,
        );

        Ok(())
    }

    /// Generate mipmaps
    pub fn generate_mipmaps(&self, device: &Device, queue: &Queue) -> Result<()> {
        if self.mip_levels <= 1 {
            return Ok(());
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Mipmap Generation Encoder"),
        });

        for mip_level in 1..self.mip_levels {
            let previous_mip_size = self.mip_size(mip_level - 1);

            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: mip_level - 1,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                previous_mip_size,
            );
        }

        {
            let local = ww3d_engine::FrameSubmitState::new();
            ww3d_engine::submit_recorded(
                &local,
            queue,
            ww3d_engine::FrameCommandPhase::Upload,
            encoder.finish(),
            ww3d_engine::OutOfFrameReason::StandaloneW3dRenderer,
        );        }
        Ok(())
    }

    /// Get size for specific mip level
    fn mip_size(&self, mip_level: u32) -> wgpu::Extent3d {
        wgpu::Extent3d {
            width: (self.size.width >> mip_level).max(1),
            height: (self.size.height >> mip_level).max(1),
            depth_or_array_layers: self.size.depth_or_array_layers,
        }
    }

    /// Get bytes per row for specific mip level
    fn bytes_per_row_for_mip_level(&self, mip_level: u32) -> u32 {
        let mip_width = (self.size.width >> mip_level).max(1);
        let bytes_per_pixel = Self::get_bytes_per_pixel(self.format);
        mip_width * bytes_per_pixel
    }

    /// Get bytes per pixel for a texture format
    fn get_bytes_per_pixel(format: wgpu::TextureFormat) -> u32 {
        match format {
            wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8Unorm
            | wgpu::TextureFormat::Bgra8UnormSrgb => 4,
            wgpu::TextureFormat::R8Unorm => 1,
            wgpu::TextureFormat::Rg8Unorm => 2,
            // Add more formats as needed
            _ => 4, // Default to 4 bytes per pixel
        }
    }

    /// Add engine reference
    pub fn add_engine_ref(&self) {
        self.ref_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Release engine reference
    pub fn release_engine_ref(&self) {
        let old_count = self
            .ref_count
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        if old_count == 1 {
            // Texture will be dropped when this Arc goes out of scope
        }
    }

    /// Get reference count
    pub fn engine_ref_count(&self) -> u32 {
        self.ref_count.load(std::sync::atomic::Ordering::Relaxed)
    }
}

