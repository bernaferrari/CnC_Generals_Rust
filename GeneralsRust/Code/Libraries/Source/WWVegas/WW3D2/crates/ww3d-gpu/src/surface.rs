//! GPU Surface and Swapchain Management
//!
//! This module provides surface creation, configuration, and swapchain management
//! for rendering to windows and other display targets.

use crate::*;

/// GPU surface abstraction
#[derive(Debug)]
pub struct GpuSurface {
    /// WGPU surface handle
    pub surface: wgpu::Surface<'static>,
    /// Surface configuration
    pub config: wgpu::SurfaceConfiguration,
    /// Surface capabilities
    capabilities: wgpu::SurfaceCapabilities,
    /// Current surface format
    format: wgpu::TextureFormat,
    /// Surface size
    size: SurfaceSize,
    /// Present mode
    present_mode: wgpu::PresentMode,
}

impl GpuSurface {
    /// Create a new surface from a window
    pub async fn from_window<W>(
        window: W,
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError>
    where
        W: Into<wgpu::SurfaceTarget<'static>> + Send + Sync + 'static,
    {
        let surface = instance
            .create_surface(window)
            .map_err(|_| GpuError::SurfaceLost)?;

        let capabilities = surface.get_capabilities(adapter);

        // Choose the best available format
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(capabilities.formats[0]);

        // Choose the best available present mode
        let present_mode = capabilities
            .present_modes
            .iter()
            .copied()
            .find(|&mode| mode == wgpu::PresentMode::Mailbox)
            .unwrap_or(capabilities.present_modes[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode,
            alpha_mode: capabilities.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };

        let size = SurfaceSize { width, height };

        Ok(Self {
            surface,
            config,
            capabilities,
            format,
            size,
            present_mode,
        })
    }

    /// Resize the surface
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.size = SurfaceSize { width, height };
            self.surface.configure(device, &self.config);
        }
    }

    /// Get the current frame texture
    pub fn get_current_texture(&self) -> Result<wgpu::SurfaceTexture, GpuError> {
        crate::acquire_surface_texture(&self.surface)
    }

    /// Get surface format
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Get surface size
    pub fn size(&self) -> SurfaceSize {
        self.size
    }

    /// Get surface width
    pub fn width(&self) -> u32 {
        self.size.width
    }

    /// Get surface height
    pub fn height(&self) -> u32 {
        self.size.height
    }

    /// Get present mode
    pub fn present_mode(&self) -> wgpu::PresentMode {
        self.present_mode
    }

    /// Get surface capabilities
    pub fn capabilities(&self) -> &wgpu::SurfaceCapabilities {
        &self.capabilities
    }
}

/// Surface size
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceSize {
    pub width: u32,
    pub height: u32,
}

impl SurfaceSize {
    /// Create a new surface size
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Calculate aspect ratio
    pub fn aspect_ratio(&self) -> f32 {
        if self.height == 0 {
            0.0
        } else {
            self.width as f32 / self.height as f32
        }
    }

    /// Check if size is valid
    pub fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

impl Default for SurfaceSize {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
        }
    }
}

/// Swapchain management
#[derive(Debug)]
pub struct Swapchain {
    /// Surface textures
    frames: Vec<wgpu::SurfaceTexture>,
    /// Current frame index
    current_frame: usize,
    /// Frame count
    frame_count: usize,
}

impl Swapchain {
    /// Create a new swapchain
    pub fn new(frame_count: usize) -> Self {
        Self {
            frames: Vec::with_capacity(frame_count),
            current_frame: 0,
            frame_count,
        }
    }

    /// Get the next frame
    pub fn next_frame(&mut self, surface: &GpuSurface) -> Result<&wgpu::SurfaceTexture, GpuError> {
        let frame = surface.get_current_texture()?;

        // Keep track of frames for synchronization
        if self.frames.len() < self.frame_count {
            self.frames.push(frame);
        } else {
            // Replace the oldest frame
            self.frames[self.current_frame] = frame;
        }

        self.current_frame = (self.current_frame + 1) % self.frame_count;

        Ok(&self.frames[self.current_frame])
    }

    /// Present the current frame
    pub fn present(&mut self, queue: &wgpu::Queue) {
        if !self.frames.is_empty() && self.current_frame < self.frames.len() {
            let frame = self.frames.swap_remove(self.current_frame);
            crate::present_surface_texture(queue, frame);
            // Reset current frame to 0 after presenting
            self.current_frame = 0;
        }
    }

    /// Get current frame index
    pub fn current_frame_index(&self) -> usize {
        self.current_frame
    }

    /// Get frame count
    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

}

/// Surface error handling
#[derive(Debug, thiserror::Error)]
pub enum SurfaceError {
    #[error("Surface is lost")]
    SurfaceLost,
    #[error("Surface is outdated")]
    SurfaceOutdated,
    #[error("Surface timeout")]
    SurfaceTimeout,
    #[error("Surface is out of memory")]
    SurfaceOutOfMemory,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_surface_size() {
        let size = SurfaceSize::new(1920, 1080);
        assert_eq!(size.width, 1920);
        assert_eq!(size.height, 1080);
        assert_eq!(size.aspect_ratio(), 1920.0 / 1080.0);
        assert!(size.is_valid());
    }

    #[test]
    fn test_surface_size_default() {
        let size = SurfaceSize::default();
        assert_eq!(size.width, 800);
        assert_eq!(size.height, 600);
    }

    #[test]
    fn test_surface_size_invalid() {
        let size = SurfaceSize::new(0, 0);
        assert!(!size.is_valid());

        let size = SurfaceSize::new(1920, 0);
        assert!(!size.is_valid());
    }

}
