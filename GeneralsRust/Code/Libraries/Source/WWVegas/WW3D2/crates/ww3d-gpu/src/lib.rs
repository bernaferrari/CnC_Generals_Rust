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
pub mod caps;
pub mod command;
pub mod device;
pub mod device_authority;
pub mod dynamic_buffer;
pub mod fvf;
pub mod pipeline;
pub mod pipeline_cache;
pub mod render_target;
pub mod scene_pass;
pub mod shader;
pub mod shader_constants;
pub mod shader_presets;
pub mod sorting_renderer;
pub mod surface;
pub mod sync;
pub mod tessellation;
pub mod texture;

pub use adapter::*;
pub use blend_modes::*;
pub use buffer::{BufferManager, BufferStats, GpuBuffer};
pub use caps::*;
pub use command::*;
pub use device::MemoryType;
pub use device::{DeviceBuffer, GpuDevice, MemoryStats};
pub use device_authority::{DeviceAuthority, SharedGpuDevice};
pub use dynamic_buffer::*;
pub use fvf::*;
pub use pipeline::*;
pub use pipeline_cache::*;
pub use render_target::*;
// Note: shader::Shader and ww3d_core::Shader are different types
// (fixed-function state vs WGPU shader module)
#[allow(ambiguous_glob_reexports)]
pub use shader::*;
pub use shader_constants::*;
pub use shader_presets::ShaderPresets;
pub use sorting_renderer::*;
pub use surface::*;
pub use sync::*;
pub use tessellation::*;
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

/// GPU limits and capabilities
#[derive(Debug, Clone)]
pub struct GpuLimits {
    pub max_texture_size: u32,
    pub max_texture_array_layers: u32,
    pub max_bind_groups: u32,
    pub max_bindings_per_bind_group: u32,
    pub max_dynamic_uniform_buffers_per_pipeline_layout: u32,
    pub max_dynamic_storage_buffers_per_pipeline_layout: u32,
    pub max_sampled_textures_per_shader_stage: u32,
    pub max_samplers_per_shader_stage: u32,
    pub max_storage_buffers_per_shader_stage: u32,
    pub max_storage_textures_per_shader_stage: u32,
    pub max_uniform_buffers_per_shader_stage: u32,
    pub max_uniform_buffer_binding_size: u64,
    pub max_storage_buffer_binding_size: u64,
    pub max_vertex_buffers: u32,
    pub max_buffer_size: u64,
    pub max_vertex_attributes: u32,
    pub max_vertex_buffer_array_stride: u32,
    pub max_immediate_size: u32,
    pub max_inter_stage_shader_variables: u32,
    pub max_compute_workgroup_storage_size: u32,
    pub max_compute_invocations_per_workgroup: u32,
    pub max_compute_workgroup_size_x: u32,
    pub max_compute_workgroup_size_y: u32,
    pub max_compute_workgroup_size_z: u32,
    pub max_compute_workgroups_per_dimension: u32,
}

impl From<wgpu::Limits> for GpuLimits {
    fn from(limits: wgpu::Limits) -> Self {
        Self {
            max_texture_size: limits.max_texture_dimension_2d,
            max_texture_array_layers: limits.max_texture_array_layers,
            max_bind_groups: limits.max_bind_groups,
            max_bindings_per_bind_group: limits.max_bindings_per_bind_group,
            max_dynamic_uniform_buffers_per_pipeline_layout: limits
                .max_dynamic_uniform_buffers_per_pipeline_layout,
            max_dynamic_storage_buffers_per_pipeline_layout: limits
                .max_dynamic_storage_buffers_per_pipeline_layout,
            max_sampled_textures_per_shader_stage: limits.max_sampled_textures_per_shader_stage,
            max_samplers_per_shader_stage: limits.max_samplers_per_shader_stage,
            max_storage_buffers_per_shader_stage: limits.max_storage_buffers_per_shader_stage,
            max_storage_textures_per_shader_stage: limits.max_storage_textures_per_shader_stage,
            max_uniform_buffers_per_shader_stage: limits.max_uniform_buffers_per_shader_stage,
            max_uniform_buffer_binding_size: limits.max_uniform_buffer_binding_size as u64,
            max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size as u64,
            max_vertex_buffers: limits.max_vertex_buffers,
            max_buffer_size: limits.max_buffer_size,
            max_vertex_attributes: limits.max_vertex_attributes,
            max_vertex_buffer_array_stride: limits.max_vertex_buffer_array_stride,
            max_immediate_size: limits.max_immediate_size,
            max_inter_stage_shader_variables: limits.max_inter_stage_shader_variables,
            max_compute_workgroup_storage_size: limits.max_compute_workgroup_storage_size,
            max_compute_invocations_per_workgroup: limits.max_compute_invocations_per_workgroup,
            max_compute_workgroup_size_x: limits.max_compute_workgroup_size_x,
            max_compute_workgroup_size_y: limits.max_compute_workgroup_size_y,
            max_compute_workgroup_size_z: limits.max_compute_workgroup_size_z,
            max_compute_workgroups_per_dimension: limits.max_compute_workgroups_per_dimension,
        }
    }
}

/// GPU memory statistics
#[derive(Debug, Clone, Default)]
pub struct GpuMemoryStats {
    pub total_memory: u64,
    pub used_memory: u64,
    pub buffer_count: usize,
    pub texture_count: usize,
    pub shader_count: usize,
    pub pipeline_count: usize,
}

/// GPU performance statistics
#[derive(Debug, Clone, Default)]
pub struct GpuPerformanceStats {
    pub frame_time_ms: f32,
    pub fps: f32,
    pub draw_calls: u32,
    pub triangles_rendered: u32,
    pub texture_switches: u32,
    pub shader_switches: u32,
    pub buffer_uploads: u32,
}

/// Frame timing utilities
pub struct FrameTimer {
    start_time: std::time::Instant,
    frame_count: u64,
    total_time: std::time::Duration,
}

impl Default for FrameTimer {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameTimer {
    pub fn new() -> Self {
        Self {
            start_time: std::time::Instant::now(),
            frame_count: 0,
            total_time: std::time::Duration::ZERO,
        }
    }

    pub fn start_frame(&mut self) {
        self.start_time = std::time::Instant::now();
    }

    pub fn end_frame(&mut self) -> f32 {
        let frame_time = self.start_time.elapsed();
        self.total_time += frame_time;
        self.frame_count += 1;

        frame_time.as_secs_f32() * 1000.0 // Convert to milliseconds
    }

    pub fn average_frame_time(&self) -> f32 {
        if self.frame_count > 0 {
            (self.total_time.as_secs_f32() * 1000.0) / self.frame_count as f32
        } else {
            0.0
        }
    }

    pub fn fps(&self) -> f32 {
        let avg_frame_time = self.average_frame_time();
        if avg_frame_time > 0.0 {
            1000.0 / avg_frame_time
        } else {
            0.0
        }
    }

    pub fn reset(&mut self) {
        self.frame_count = 0;
        self.total_time = std::time::Duration::ZERO;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpu_limits_conversion() {
        let wgpu_limits = wgpu::Limits::default();
        let gpu_limits = GpuLimits::from(wgpu_limits.clone());

        assert_eq!(
            gpu_limits.max_texture_size,
            wgpu_limits.max_texture_dimension_2d
        );
        assert_eq!(gpu_limits.max_bind_groups, wgpu_limits.max_bind_groups);
    }

    #[test]
    fn test_frame_timer() {
        let mut timer = FrameTimer::new();

        timer.start_frame();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let frame_time = timer.end_frame();

        assert!(frame_time >= 10.0);
        assert!(timer.frame_count == 1);
    }

    #[test]
    fn test_gpu_memory_stats() {
        let stats = GpuMemoryStats::default();
        assert_eq!(stats.total_memory, 0);
        assert_eq!(stats.used_memory, 0);
        assert_eq!(stats.buffer_count, 0);
    }

    #[test]
    fn test_gpu_performance_stats() {
        let stats = GpuPerformanceStats::default();
        assert_eq!(stats.frame_time_ms, 0.0);
        assert_eq!(stats.fps, 0.0);
        assert_eq!(stats.draw_calls, 0);
    }
}
