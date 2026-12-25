//! Cube Texture System
//!
//! This module provides cube texture functionality,
//! equivalent to the original CubeTextureClass.

use crate::core::error::{RendererResult, W3dError};
use crate::rendering::texture_system::texture_base::{
    MipCountType, PoolType, TexAssetType, TextureBaseClass, WW3DFormat,
};
use std::sync::Arc;
use wgpu::Texture as WgpuTexture;

/// Cube face enumeration
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CubeFace {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

