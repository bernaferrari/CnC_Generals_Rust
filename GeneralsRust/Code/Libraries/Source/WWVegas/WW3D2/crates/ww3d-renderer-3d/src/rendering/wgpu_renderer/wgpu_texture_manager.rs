//! WGPU Texture Manager
//!
//! This module provides comprehensive texture management for WGPU,
//! equivalent to the DirectX8 texture manager functionality.

use crate::Instant;

use std::collections::HashMap;
use std::sync::Arc;
use wgpu::TextureDescriptor;

use super::wgpu_texture::WgpuTexture;
use crate::core::error::{Error, Result};
use crate::rendering::texture_system::texture_base::TextureClass;
// Note: WW3DFormat enum maps texture formats (DXT1, DXT3, RGBA8, etc.) to WGPU formats.
// Currently using wgpu::TextureFormat directly. C++ equivalent: WW3DFormat enum (d3dtypes.h)

