//! Engine configuration, error types, and runtime settings.

use super::*;

/// Shared result type for engine operations.
pub type EngineResult<T> = Result<T, EngineError>;

/// High-level configuration used when initialising the renderer.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Desired render width in pixels.
    pub width: u32,
    /// Desired render height in pixels.
    pub height: u32,
    /// Preferred backend selection (Vulkan/Metal/DirectX/WebGPU).
    pub backends: wgpu::Backends,
    /// GPU power preference (discrete vs integrated).
    pub power_preference: wgpu::PowerPreference,
    /// Requested presentation mode. If `None`, the best available mode is chosen.
    pub present_mode: Option<wgpu::PresentMode>,
    /// Desired surface format. If `None`, a SRGB format is selected when possible.
    pub color_format: Option<wgpu::TextureFormat>,
    /// External texture usage flags for the swapchain.
    pub surface_usage: wgpu::TextureUsages,
    /// Requested depth buffer support.
    pub enable_depth: bool,
    /// Depth-stencil format when depth is enabled.
    pub depth_format: wgpu::TextureFormat,
    /// Multisample count for the back buffer.
    pub sample_count: u32,
    /// Features required when requesting the device.
    pub features: wgpu::Features,
    /// Explicit limits to request from the device.
    pub limits: wgpu::Limits,
    /// Shader compiler to use when running on DirectX 12.
    pub dx12_shader_compiler: wgpu::Dx12Compiler,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            backends: wgpu::Backends::all(),
            power_preference: wgpu::PowerPreference::HighPerformance,
            present_mode: Some(wgpu::PresentMode::Fifo),
            color_format: None,
            surface_usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            enable_depth: true,
            depth_format: ww3d_gpu::SCENE_DEPTH_FORMAT,
            sample_count: 1,
            features: wgpu::Features::empty(),
            limits: wgpu::Limits {
                // Native legacy pipelines may still use the original eight slots.
                max_bind_groups: if cfg!(target_arch = "wasm32") { 4 } else { 8 },
                ..wgpu::Limits::default()
            },
            dx12_shader_compiler: wgpu::Dx12Compiler::Fxc,
        }
    }
}

impl EngineConfig {
    pub(super) fn instance_descriptor(&self) -> wgpu::InstanceDescriptor {
        let mut backend_options = wgpu::BackendOptions::default();
        backend_options.dx12.shader_compiler = self.dx12_shader_compiler.clone();

        wgpu::InstanceDescriptor {
            backends: self.backends,
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: Default::default(),
            backend_options,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        }
    }
}

/// Errors raised by engine lifecycle operations.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("WW3D engine is already initialised")]
    AlreadyInitialised,
    #[error("WW3D engine has not been initialised")]
    NotInitialised,
    #[error("No compatible GPU adapter was found")]
    NoAdapter,
    #[error("Failed to create WGPU surface: {0}")]
    SurfaceCreation(String),
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error("Screenshot failed: {0}")]
    Screenshot(String),
    #[error("A frame is already in progress")]
    FrameInProgress,
    #[error("No frame is currently in progress")]
    NoFrameInProgress,
    #[error("Asset loading failed: {0}")]
    AssetLoad(String),
    #[error("Rendering failed: {0}")]
    Rendering(String),
    #[error("Animation failed: {0}")]
    Animation(String),
    #[error("Collision failed: {0}")]
    Collision(String),
}

/// Runtime settings that mirror toggles in the legacy C++ path.
#[derive(Debug, Clone)]
pub(super) struct EngineSettings {
    pub(super) swap_interval: i32,
    pub(super) texture_reduction: u32,
    pub(super) movie_capture: MovieCaptureState,
    pub(super) pending_screenshots: VecDeque<ScreenshotRequest>,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            swap_interval: 1,
            texture_reduction: 0,
            movie_capture: MovieCaptureState::default(),
            pending_screenshots: VecDeque::new(),
        }
    }
}
