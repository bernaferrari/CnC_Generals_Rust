//! Volume Texture System
//!
//! This module provides volume texture functionality,
//! equivalent to the original VolumeTextureClass.

use crate::core::error::{RendererResult, W3dError};
use crate::rendering::texture_system::texture_base::{
    MipCountType, PoolType, TexAssetType, TextureBaseClass, WW3DFormat,
};
use std::sync::Arc;
use wgpu::Texture as WgpuTexture;

