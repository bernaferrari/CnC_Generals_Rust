#![cfg_attr(not(test), deny(clippy::unwrap_used))]

//! WW3D GPU Abstraction Layer
//!
//! This crate provides a cross-platform graphics API abstraction layer,
//! matching the original C++ WW3D DirectX8 wrapper functionality while
//! supporting modern graphics APIs through WGPU.
//!
//! ## Features
//!
//! - Cross-platform GPU abstraction (DirectX, Vulkan, Metal)
//! - DirectX8 API compatibility layer (FVF, blend modes, shader constants)
//! - Modern shader pipeline support
//! - Resource management and caching
//! - Performance monitoring and profiling
//! - Multi-threading support
//! - Dynamic buffer ring system for streaming data
//! - Sorting renderer for transparent objects
//! - Render-to-texture with depth buffer support
//! - Shadow mapping
//! - Pipeline caching for optimal performance

/// Depth-stencil format of the scene target and of every pipeline that draws
/// into it: C++ renders on a D3DFMT_D24S8 back buffer and the stencil holds
/// the volumetric shadow counts (W3DVolumetricShadow / W3DShadowManager).
pub const SCENE_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

pub mod adapter;
pub mod mips;
pub mod blend_modes;
pub mod buffer;
pub mod command;
pub mod device;
pub mod device_authority;
pub mod fvf;
pub mod pipeline;
pub mod render_target;
pub mod scene_pass;
pub mod shader;
pub mod shader_constants;
pub mod sorting_renderer;
pub mod surface;
pub mod sync;
pub mod texture;

pub use adapter::*;
pub use blend_modes::*;
pub use buffer::{BufferManager, BufferStats, GpuBuffer};
pub use command::*;
pub use device::MemoryType;
pub use device::{DeviceBuffer, GpuDevice, MemoryStats};
pub use device_authority::{DeviceAuthority, SharedGpuDevice};
pub use fvf::*;
pub use pipeline::*;
pub use render_target::*;
// Note: shader::Shader and ww3d_core::Shader are different types
// (fixed-function state vs WGPU shader module)
#[allow(ambiguous_glob_reexports)]
pub use shader::*;
pub use shader_constants::*;
pub use sorting_renderer::*;
pub use surface::*;
pub use sync::*;
// Note: texture::TextureManager and ww3d_core::TextureManager are different types
pub use DeviceBuffer as Buffer;
#[allow(ambiguous_glob_reexports)]
pub use texture::*;

// Re-export wgpu types for convenience
pub use wgpu;

/// Present a surface texture to the active swapchain.
#[inline]
pub fn present_surface_texture(queue: &wgpu::Queue, frame: wgpu::SurfaceTexture) {
    queue.present(frame);
}

/// wgpu 30 returns [`wgpu::CurrentSurfaceTexture`] instead of `Result<_, SurfaceError>`.
pub fn acquire_surface_texture(surface: &wgpu::Surface<'_>) -> Result<wgpu::SurfaceTexture, GpuError> {
    match surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(texture)
        | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Ok(texture),
        wgpu::CurrentSurfaceTexture::Timeout => Err(GpuError::SurfaceTimeout),
        wgpu::CurrentSurfaceTexture::Occluded => Err(GpuError::SurfaceOccluded),
        wgpu::CurrentSurfaceTexture::Outdated => Err(GpuError::SurfaceOutdated),
        wgpu::CurrentSurfaceTexture::Lost => Err(GpuError::SurfaceLost),
        wgpu::CurrentSurfaceTexture::Validation => Err(GpuError::SurfaceValidation),
    }
}

// Re-export common types
#[allow(ambiguous_glob_reexports)]
pub use ww3d_core::*;
// DX8 compatibility modules removed; WGPU is the sole path

/// GPU feature flags
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuFeature {
    /// Instancing support
    Instancing,
    /// Geometry shaders
    GeometryShaders,
    /// Tessellation shaders
    TessellationShaders,
    /// Compute shaders
    ComputeShaders,
    /// Multi-sample anti-aliasing
    Msaa,
    /// Anisotropic filtering
    AnisotropicFiltering,
    /// Multi-threading
    MultiThreading,
    /// Texture operation: ADD (add texture RGB to diffuse RGB)
    /// C++ Reference: D3DTEXOPCAPS_ADD
    TexOpAdd,
    /// Texture operation: MODULATE2X (modulate and multiply by 2)
    /// C++ Reference: D3DTEXOPCAPS_MODULATE2X
    TexOpModulate2X,
    /// Texture operation: BUMPENVMAP (environment-mapped bump mapping)
    /// C++ Reference: D3DTEXOPCAPS_BUMPENVMAP
    TexOpBumpEnvMap,
    /// Texture operation: BUMPENVMAPLUMINANCE (bump mapping with luminance)
    /// C++ Reference: D3DTEXOPCAPS_BUMPENVMAPLUMINANCE
    TexOpBumpEnvMapLuminance,
}

/// GPU error types
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("GPU device lost")]
    DeviceLost,
    #[error("Out of GPU memory")]
    OutOfMemory,
    #[error("surface timeout")]
    SurfaceTimeout,
    #[error("surface occluded")]
    SurfaceOccluded,
    #[error("surface outdated")]
    SurfaceOutdated,
    #[error("surface lost")]
    SurfaceLost,
    #[error("surface validation error")]
    SurfaceValidation,
    #[error("GPU not initialized")]
    NotInitialized,
    #[error(
        "GPU device already initialised; a second request_device is forbidden — share Device/Queue via ww3d_gpu::acquire_device / shared_device"
    )]
    AlreadyInitialised,
    #[error("No compatible GPU adapter was found")]
    NoAdapter,
    #[error("Failed to request GPU device: {0}")]
    RequestDevice(String),
    #[error("Unsupported feature: {0}")]
    UnsupportedFeature(String),
    #[error("Invalid operation: {0}")]
    InvalidOperation(String),
    #[error("Operation failed: {0}")]
    OperationFailed(String),
}

