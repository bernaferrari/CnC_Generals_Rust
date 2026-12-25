//! WGPU Shader Management
//!
//! This module handles shader creation, compilation, and management for WGPU,
//! equivalent to the DirectX8 shader functionality.

use crate::core::error::{Error, Result};
use bytemuck::cast_slice;
use naga::back::wgsl::WriterFlags;
use naga::{
    front::spv,
    valid::{Capabilities, ValidationFlags, Validator},
};
use std::sync::Arc;
use wgpu::{Device, ShaderModule, ShaderModuleDescriptor};

/// Shader constants and bindings
#[derive(Debug, Clone)]
pub struct ShaderConstants {
    /// Vertex shader constants
    pub vertex_constants: Vec<f32>,
    /// Pixel shader constants
    pub pixel_constants: Vec<f32>,
}

impl ShaderConstants {
    /// Create new shader constants
    pub fn new(vertex_count: usize, pixel_count: usize) -> Self {
        Self {
            vertex_constants: vec![0.0; vertex_count * 4], // 4 floats per constant
            pixel_constants: vec![0.0; pixel_count * 4],
        }
    }

}

impl Default for ShaderConstants {
    fn default() -> Self {
        Self::new(96, 8) // Default sizes matching original
    }
}
