//! Render Target System
//!
//! Implements render-to-texture for various effects including:
//! - Minimap rendering
//! - Portal rendering
//! - Picture-in-picture
//! - Post-processing buffers
//!
//! Matches C++ WW3D render target functionality.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::{CommandEncoder, Device, RenderPass, Texture, TextureView};

/// Render target formats matching C++ capabilities
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderTargetFormat {
    /// RGBA8 (most common, 32-bit color)
    Rgba8Unorm,
    /// RGBA16F (HDR, 64-bit color)
    Rgba16Float,
    /// RGBA32F (High precision HDR)
    Rgba32Float,
    /// R32F (Single channel float, for special effects)
    R32Float,
    /// Depth24Stencil8 (depth + stencil)
    Depth24PlusStencil8,
    /// Depth32F (high precision depth)
    Depth32Float,
}

impl RenderTargetFormat {
    /// Convert to WGPU texture format
    pub fn to_wgpu_format(&self) -> wgpu::TextureFormat {
        match self {
            RenderTargetFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
            RenderTargetFormat::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
            RenderTargetFormat::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
            RenderTargetFormat::R32Float => wgpu::TextureFormat::R32Float,
            RenderTargetFormat::Depth24PlusStencil8 => wgpu::TextureFormat::Depth24PlusStencil8,
            RenderTargetFormat::Depth32Float => wgpu::TextureFormat::Depth32Float,
        }
    }

    /// Check if this is a depth format
    pub fn is_depth_format(&self) -> bool {
        matches!(
            self,
            RenderTargetFormat::Depth24PlusStencil8 | RenderTargetFormat::Depth32Float
        )
    }

    /// Get bytes per pixel
    pub fn bytes_per_pixel(&self) -> u32 {
        match self {
            RenderTargetFormat::Rgba8Unorm => 4,
            RenderTargetFormat::Rgba16Float => 8,
            RenderTargetFormat::Rgba32Float => 16,
            RenderTargetFormat::R32Float => 4,
            RenderTargetFormat::Depth24PlusStencil8 => 4,
            RenderTargetFormat::Depth32Float => 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_target_format() {
        assert_eq!(RenderTargetFormat::Rgba8Unorm.bytes_per_pixel(), 4);
        assert_eq!(RenderTargetFormat::Rgba16Float.bytes_per_pixel(), 8);
        assert_eq!(RenderTargetFormat::Rgba32Float.bytes_per_pixel(), 16);
        assert!(RenderTargetFormat::Depth32Float.is_depth_format());
        assert!(!RenderTargetFormat::Rgba8Unorm.is_depth_format());
    }

    #[test]
    fn test_memory_calculation() {
        // 1024x1024 RGBA8 = 1024 * 1024 * 4 = 4MB
        let size = (1024, 1024);
        let format = RenderTargetFormat::Rgba8Unorm;
        let expected = 1024 * 1024 * 4;
        assert_eq!(size.0 * size.1 * format.bytes_per_pixel(), expected);
    }
}
