//! DirectX 8 Capabilities and Feature Detection
//!
//! This module provides capabilities detection and feature querying
//! equivalent to the original DX8Caps functionality.

use wgpu::Adapter;

/// Texture format enumeration
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextureFormat {
    DXT1,
    DXT3,
    DXT5,
    RGBA8,
    RGB8,
}

