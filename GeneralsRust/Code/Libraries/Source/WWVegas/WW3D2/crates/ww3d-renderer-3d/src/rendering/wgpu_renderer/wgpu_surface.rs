//! WGPU Surface Management
//!
//! This module handles surface creation and management for WGPU,
//! equivalent to the DirectX8 surface functionality.

use crate::core::error::{Error, Result};
use std::sync::Arc;
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use wgpu::{Surface, SurfaceConfiguration, SurfaceTexture, TextureView};
use ww3d_gpu::present_surface_texture;

