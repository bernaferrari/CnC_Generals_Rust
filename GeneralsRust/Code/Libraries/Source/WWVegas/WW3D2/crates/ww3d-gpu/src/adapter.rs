//! GPU Adapter Management
//!
//! This module provides GPU adapter enumeration, selection, and management.
//! It handles different GPU backends and provides a unified interface for
//! adapter discovery and capability querying.

use crate::*;
use std::fmt;

/// Adapter information
#[derive(Debug, Clone)]
pub struct AdapterInfo {
    pub name: String,
    pub vendor: Vendor,
    pub device: u32,
    pub device_type: DeviceType,
    pub driver: String,
    pub driver_info: String,
    pub backend: Backend,
}

/// GPU device types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceType {
    /// Other or unknown
    Other,
    /// Integrated GPU
    IntegratedGpu,
    /// Discrete GPU
    DiscreteGpu,
    /// Virtual GPU
    VirtualGpu,
    /// CPU device
    Cpu,
}

impl fmt::Display for DeviceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Other => write!(f, "Other"),
            Self::IntegratedGpu => write!(f, "Integrated GPU"),
            Self::DiscreteGpu => write!(f, "Discrete GPU"),
            Self::VirtualGpu => write!(f, "Virtual GPU"),
            Self::Cpu => write!(f, "CPU"),
        }
    }
}

/// GPU vendors
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    /// Unknown vendor
    Unknown,
    /// Google (SwiftShader)
    Google,
    /// AMD
    Amd,
    /// Apple
    Apple,
    /// ARM
    Arm,
    /// Broadcom
    Broadcom,
    /// Imagination Technologies
    Imagination,
    /// Intel
    Intel,
    /// Microsoft
    Microsoft,
    /// NVIDIA
    Nvidia,
    /// Qualcomm
    Qualcomm,
}

impl Vendor {
    /// Create vendor from vendor ID
    pub fn from_id(vendor_id: u32) -> Self {
        match vendor_id {
            0x1002 => Self::Amd,
            0x1010 => Self::Imagination,
            0x106B => Self::Apple,
            0x10DE => Self::Nvidia,
            0x1414 => Self::Microsoft,
            0x1AE0 => Self::Google,
            0x8086 => Self::Intel,
            0x5143 => Self::Qualcomm,
            _ => Self::Unknown,
        }
    }

    /// Get vendor name
    pub fn name(&self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Google => "Google",
            Self::Amd => "AMD",
            Self::Apple => "Apple",
            Self::Arm => "ARM",
            Self::Broadcom => "Broadcom",
            Self::Imagination => "Imagination",
            Self::Intel => "Intel",
            Self::Microsoft => "Microsoft",
            Self::Nvidia => "NVIDIA",
            Self::Qualcomm => "Qualcomm",
        }
    }
}

/// GPU backends
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// No-op backend
    Noop,
    /// Vulkan
    Vulkan,
    /// DirectX 12
    Dx12,
    /// DirectX 11
    Dx11,
    /// Metal
    Metal,
    /// OpenGL
    Gl,
    /// WebGPU
    WebGpu,
    /// Browser WebGPU
    BrowserWebGpu,
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Noop => write!(f, "Noop"),
            Self::Vulkan => write!(f, "Vulkan"),
            Self::Dx12 => write!(f, "DirectX 12"),
            Self::Dx11 => write!(f, "DirectX 11"),
            Self::Metal => write!(f, "Metal"),
            Self::Gl => write!(f, "OpenGL"),
            Self::WebGpu => write!(f, "WebGPU"),
            Self::BrowserWebGpu => write!(f, "Browser WebGPU"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vendor_from_id() {
        assert_eq!(Vendor::from_id(0x10DE), Vendor::Nvidia);
        assert_eq!(Vendor::from_id(0x1002), Vendor::Amd);
        assert_eq!(Vendor::from_id(0x8086), Vendor::Intel);
        assert_eq!(Vendor::from_id(0x106B), Vendor::Apple);
        assert_eq!(Vendor::from_id(0x1234), Vendor::Unknown);
    }

    #[test]
    fn test_vendor_name() {
        assert_eq!(Vendor::Nvidia.name(), "NVIDIA");
        assert_eq!(Vendor::Amd.name(), "AMD");
        assert_eq!(Vendor::Intel.name(), "Intel");
        assert_eq!(Vendor::Unknown.name(), "Unknown");
    }

    #[test]
    fn test_device_type_display() {
        assert_eq!(format!("{}", DeviceType::DiscreteGpu), "Discrete GPU");
        assert_eq!(format!("{}", DeviceType::IntegratedGpu), "Integrated GPU");
        assert_eq!(format!("{}", DeviceType::Cpu), "CPU");
    }

    #[test]
    fn test_backend_display() {
        assert_eq!(format!("{}", Backend::Vulkan), "Vulkan");
        assert_eq!(format!("{}", Backend::Dx12), "DirectX 12");
        assert_eq!(format!("{}", Backend::Metal), "Metal");
    }

}
