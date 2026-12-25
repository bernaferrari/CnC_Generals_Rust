//! Advanced Shader System
//!
//! This module provides a comprehensive shader system with:
//! - Physically-based rendering (PBR)
//! - Advanced lighting models
//! - Normal mapping and parallax mapping
//! - Environment mapping and reflections
//! - Screen space ambient occlusion (SSAO)
//! - Shadow mapping with PCF filtering

use wgpu::util::DeviceExt;
use std::collections::HashMap;

// Uniform buffer structures
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub position: [f32; 3],
    pub _padding: f32,
}

