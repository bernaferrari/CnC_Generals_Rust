//! WGPU Adapter Management
//!
//! This module handles WGPU adapter selection and management,
//! equivalent to the DirectX8 device enumeration functionality.

use crate::core::error::{Error, Result};
use pollster::block_on;
use std::sync::Arc;
use wgpu::{Adapter, Instance, PowerPreference, RequestAdapterOptions};

/// Extended adapter information
#[derive(Debug, Clone)]
pub struct AdapterInfo {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub device_type: wgpu::DeviceType,
    pub backend: wgpu::Backend,
    pub features: wgpu::Features,
    pub limits: wgpu::Limits,
}

impl AdapterInfo {
    /// Get vendor name
    pub fn vendor_name(&self) -> &'static str {
        match self.vendor {
            0x1002 => "AMD",
            0x10DE => "NVIDIA",
            0x8086 => "Intel",
            0x13B5 => "ARM",
            _ => "Unknown",
        }
    }

    /// Get maximum texture size
    pub fn max_texture_size(&self) -> u32 {
        self.limits.max_texture_dimension_2d
    }

    /// Get maximum buffer size
    pub fn max_buffer_size(&self) -> u64 {
        self.limits.max_buffer_size
    }

    /// Get maximum bind groups
    pub fn max_bind_groups(&self) -> u32 {
        self.limits.max_bind_groups
    }
}

