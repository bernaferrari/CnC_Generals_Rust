//! Rendering surface wrappers and GPU adapter/device selection.

use super::*;

/// Internal representation of the active rendering surface.
#[derive(Debug)]
pub(super) enum SurfaceMode {
    Windowed(WindowSurfaceState),
    Headless(HeadlessTarget),
}

/// Swapchain-backed rendering surface.
#[derive(Debug)]
pub(super) struct WindowSurfaceState {
    // Keep the exact acquisition result, even on timeout. Retrying in
    // begin_render would block twice or bypass the occlusion fallback.
    pub(super) reserved: Option<EngineResult<Drawable<wgpu::SurfaceTexture>>>,
    surface: wgpu::Surface<'static>,
    source: Option<WindowSource>,
    pub(super) config: wgpu::SurfaceConfiguration,
    depth: Option<DepthTarget>,
    /// COPY_SRC target used when Metal returns Occluded/Timeout so present-frame
    /// gates can still read a real GPU backbuffer instead of the procedural PNG.
    pub(super) occlusion_fallback: HeadlessTarget,
    pub(super) fallback_submissions: VecDeque<wgpu::SubmissionIndex>,
    /// Present modes the surface supports (for swap-interval changes).
    present_modes: Vec<wgpu::PresentMode>,
}

/// The fallback texture has no swapchain to limit outstanding draws.
/// Retire only the oldest required submission. Keep it on a failed wait.
pub(super) fn reserve_fallback<T, E>(
    pending: &mut VecDeque<T>,
    latency: u32,
    mut wait: impl FnMut(&T) -> Result<(), E>,
) -> Result<(), E> {
    while pending.len() >= latency.max(1) as usize {
        wait(&pending[0])?;
        pending.pop_front();
    }
    Ok(())
}

/// Keep the safe handle provider alive so a lost surface can be recreated
/// on the same native view. Never cache the platform's raw pointers.
pub(super) enum WindowSource {
    DisplayAndWindow(Arc<dyn wgpu::DisplayAndWindowHandle>),
    Window(Arc<dyn wgpu::WindowHandle>),
}

impl std::fmt::Debug for WindowSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.target().fmt(f)
    }
}

impl WindowSource {
    pub(super) fn retain(
        target: wgpu::SurfaceTarget<'static>,
    ) -> (wgpu::SurfaceTarget<'static>, Option<Self>) {
        let source = match target {
            wgpu::SurfaceTarget::DisplayAndWindow(handle) => Self::DisplayAndWindow(handle.into()),
            wgpu::SurfaceTarget::Window(handle) => Self::Window(handle.into()),
            other => return (other, None),
        };
        (source.target(), Some(source))
    }

    fn target(&self) -> wgpu::SurfaceTarget<'static> {
        match self {
            Self::DisplayAndWindow(handle) => handle.clone().into(),
            Self::Window(handle) => {
                wgpu::SurfaceTarget::from_window_without_display(handle.clone())
            }
        }
    }
}

// Like DX8Wrapper::End_Scene, recover a stale swapchain even when the
// window size hasn't changed. A timeout or occlusion must never wait twice.
fn acquire_with_recovery<S, T>(
    surface: &mut S,
    mut acquire: impl FnMut(&S) -> Result<T, GpuError>,
    recreate: impl FnOnce() -> Result<S, GpuError>,
    configure: impl FnOnce(&S),
) -> Result<T, GpuError> {
    use ww3d_gpu::GpuError::{SurfaceLost, SurfaceOutdated};
    match acquire(surface) {
        Err(SurfaceLost) => *surface = recreate()?,
        Err(SurfaceOutdated) => {}
        result => return result,
    }
    configure(surface);
    acquire(surface)
}

#[derive(Debug, PartialEq)]
pub(super) enum Drawable<T> {
    Surface(T),
    Fallback,
    PendingFallback,
}

// A real drawable always sets the sampling deadline. Offscreen, overlap
// scene preparation with prior GPU work unless a newer pose can arrive.
fn reserve_drawable<T>(
    acquired: Result<T, GpuError>,
    sample_after_wait: bool,
    wait_for_fallback: impl FnOnce() -> EngineResult<()>,
) -> EngineResult<Drawable<T>> {
    match acquired {
        Ok(frame) => Ok(Drawable::Surface(frame)),
        Err(GpuError::SurfaceOccluded | GpuError::SurfaceTimeout) => {
            if sample_after_wait {
                wait_for_fallback()?;
                Ok(Drawable::Fallback)
            } else {
                Ok(Drawable::PendingFallback)
            }
        }
        Err(error) => Err(error.into()),
    }
}

impl WindowSurfaceState {
    pub(super) fn acquire(
        &mut self,
        instance: &wgpu::Instance,
        device: &wgpu::Device,
        sample_after_wait: bool,
    ) -> EngineResult<Drawable<wgpu::SurfaceTexture>> {
        let acquired = acquire_with_recovery(
            &mut self.surface,
            ww3d_gpu::acquire_surface_texture,
            || {
                let source = self.source.as_ref().ok_or(GpuError::SurfaceLost)?;
                instance.create_surface(source.target()).map_err(|err| {
                    GpuError::OperationFailed(format!("Could not recreate window surface: {err}"))
                })
            },
            |surface| surface.configure(device, &self.config),
        );
        reserve_drawable(acquired, sample_after_wait, || self.wait_for_fallback(device))
    }

    pub(super) fn wait_for_fallback(&mut self, device: &wgpu::Device) -> EngineResult<()> {
        reserve_fallback(
            &mut self.fallback_submissions,
            self.config.desired_maximum_frame_latency,
            |index| {
                device
                    .poll(wgpu::PollType::Wait {
                        submission_index: Some(index.clone()),
                        timeout: Some(Duration::from_secs(5)),
                    })
                    .map(|_| ())
                    .map_err(|err| EngineError::Rendering(format!(
                        "waiting for occluded frame: {err}"
                    )))
            },
        )
    }

    pub(super) fn new(
        surface: wgpu::Surface<'static>,
        source: Option<WindowSource>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        config: &EngineConfig,
    ) -> Self {
        let capabilities = surface.get_capabilities(adapter);

        let format = select_surface_format(&capabilities.formats, config.color_format);
        let present_mode = select_present_mode(&capabilities.present_modes, config.present_mode);
        let alpha_mode = select_alpha_mode(&capabilities.alpha_modes);

        let surface_config = wgpu::SurfaceConfiguration {
            usage: config.surface_usage,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: config.width.max(1),
            height: config.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };

        info!(
            "WW3D surface configured: size={}x{} format={:?} present_mode={:?} alpha_mode={:?}",
            surface_config.width,
            surface_config.height,
            surface_config.format,
            surface_config.present_mode,
            surface_config.alpha_mode
        );

        let depth = config.enable_depth.then(|| {
            DepthTarget::new(
                device,
                config.width,
                config.height,
                config.depth_format,
                config.sample_count,
            )
        });

        surface.configure(device, &surface_config);

        let occlusion_fallback = HeadlessTarget::new(
            device,
            surface_config.width,
            surface_config.height,
            surface_config.format,
            config.enable_depth.then_some(config.depth_format),
            config.sample_count,
        );

        Self {
            reserved: None,
            surface,
            source,
            config: surface_config,
            depth,
            occlusion_fallback,
            fallback_submissions: VecDeque::new(),
            present_modes: capabilities.present_modes,
        }
    }

    /// C++ DX8 presentation interval: ONE (vsync) when `interval > 0`, else
    /// IMMEDIATE. Reconfigures only when the chosen mode changes.
    pub(super) fn set_swap_interval(&mut self, device: &wgpu::Device, interval: i32) {
        let desired = if interval > 0 {
            wgpu::PresentMode::Fifo
        } else {
            wgpu::PresentMode::Immediate
        };
        let mode = select_present_mode(&self.present_modes, Some(desired));
        if mode != self.config.present_mode {
            self.reserved = None;
            self.config.present_mode = mode;
            self.surface.configure(device, &self.config);
            info!("WW3D swap interval {interval}: present_mode={mode:?}");
        }
    }

    pub(super) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);

        if self.config.width == width && self.config.height == height {
            return;
        }

        self.reserved = None;
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(device, &self.config);

        if let Some(depth) = &mut self.depth {
            depth.resize(device, width, height);
        }
        self.occlusion_fallback.resize(device, width, height);
    }

    pub(super) fn color_format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    pub(super) fn depth_view(&self) -> Option<Arc<wgpu::TextureView>> {
        self.depth.as_ref().map(|d| d.view())
    }
}

/// Off-screen render target used when no surface is supplied.
#[derive(Debug)]
pub(super) struct HeadlessTarget {
    pub(super) color: wgpu::Texture,
    color_view: Arc<wgpu::TextureView>,
    depth: Option<DepthTarget>,
    pub(super) format: wgpu::TextureFormat,
    pub(super) sample_count: u32,
}

impl HeadlessTarget {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        sample_count: u32,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WW3D Headless Color Target"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let color_view = Arc::new(texture.create_view(&wgpu::TextureViewDescriptor::default()));

        let depth =
            depth_format.map(|fmt| DepthTarget::new(device, width, height, fmt, sample_count));

        Self {
            color: texture,
            color_view,
            depth,
            format,
            sample_count,
        }
    }

    pub(super) fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);

        let new_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WW3D Headless Color Target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: self.sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        self.color = new_color;
        self.color_view = Arc::new(
            self.color
                .create_view(&wgpu::TextureViewDescriptor::default()),
        );

        if let Some(depth) = &mut self.depth {
            depth.resize(device, width, height);
        }
    }

    pub(super) fn color_view(&self) -> Arc<wgpu::TextureView> {
        Arc::clone(&self.color_view)
    }

    pub(super) fn depth_view(&self) -> Option<Arc<wgpu::TextureView>> {
        self.depth.as_ref().map(|d| d.view())
    }

    pub(super) fn texture(&self) -> &wgpu::Texture {
        &self.color
    }

    pub(super) fn size(&self) -> (u32, u32) {
        let extent = self.color.size();
        (extent.width, extent.height)
    }
}

/// Depth buffer wrapper.
#[derive(Debug)]
struct DepthTarget {
    _texture: wgpu::Texture,
    view: Arc<wgpu::TextureView>,
    format: wgpu::TextureFormat,
    sample_count: u32,
}

impl DepthTarget {
    fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("WW3D Depth Target"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let view = Arc::new(texture.create_view(&wgpu::TextureViewDescriptor::default()));

        Self {
            _texture: texture,
            view,
            format,
            sample_count,
        }
    }

    fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        *self = Self::new(device, width, height, self.format, self.sample_count);
    }

    fn view(&self) -> Arc<wgpu::TextureView> {
        Arc::clone(&self.view)
    }
}

/// Adopt a process-wide device if one already exists; otherwise first-wins via
/// [`GpuDevice::create_device`] (`ww3d_gpu::request_device`).
pub(super) async fn acquire_or_create_gpu_device(
    adapter: &wgpu::Adapter,
    features: wgpu::Features,
    limits: wgpu::Limits,
    authority: &DeviceAuthority,
) -> EngineResult<Arc<GpuDevice>> {
    if let Some(shared) = authority.shared_device() {
        return Ok(Arc::new(GpuDevice::from_shared(
            Arc::new(shared.device),
            Arc::new(shared.queue),
        )));
    }
    // WebGPU's default is 16 sampled textures. The shell-map terrain layout
    // binds 17 fragment textures (`WW3D Pipeline Layout`). Ask for what this
    // adapter actually supports instead of the web floor.
    let adapter_limits = adapter.limits();
    let mut limits = limits;
    limits.max_sampled_textures_per_shader_stage = adapter_limits
        .max_sampled_textures_per_shader_stage
        .max(limits.max_sampled_textures_per_shader_stage);
    limits.max_samplers_per_shader_stage = adapter_limits
        .max_samplers_per_shader_stage
        .max(limits.max_samplers_per_shader_stage);
    let limits = limits.using_resolution(adapter_limits);
    let features = features | (adapter.features() & wgpu::Features::TEXTURE_COMPRESSION_BC);
    Ok(Arc::new(
        GpuDevice::create_device(adapter, features, limits, authority)
            .await
            .map_err(EngineError::Gpu)?,
    ))
}

pub(super) async fn request_adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'static>>,
    preference: wgpu::PowerPreference,
) -> EngineResult<wgpu::Adapter> {
    instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: preference,
            compatible_surface: surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|_| EngineError::NoAdapter)
}

fn select_surface_format(
    supported: &[wgpu::TextureFormat],
    desired: Option<wgpu::TextureFormat>,
) -> wgpu::TextureFormat {
    if let Some(format) = desired {
        if supported.contains(&format) {
            return format;
        }
    }

    // Colour space (renderer plan R8): the back buffer stores gamma-space
    // values like the DX8 one, so prefer the formats every pipeline targets
    // (`Bgra8Unorm`, then any non-sRGB format).
    supported
        .iter()
        .copied()
        .find(|format| *format == wgpu::TextureFormat::Bgra8Unorm)
        .or_else(|| supported.iter().copied().find(|format| !format.is_srgb()))
        .unwrap_or_else(|| supported[0])
}

fn select_present_mode(
    supported: &[wgpu::PresentMode],
    desired: Option<wgpu::PresentMode>,
) -> wgpu::PresentMode {
    if let Some(mode) = desired {
        if supported.contains(&mode) {
            return mode;
        }
    }

    supported
        .iter()
        .copied()
        .find(|mode| *mode == wgpu::PresentMode::Mailbox)
        .or_else(|| {
            supported
                .iter()
                .copied()
                .find(|mode| *mode == wgpu::PresentMode::Fifo)
        })
        .unwrap_or(supported[0])
}

fn select_alpha_mode(supported: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    supported
        .iter()
        .copied()
        .find(|mode| *mode == wgpu::CompositeAlphaMode::Opaque)
        .unwrap_or(supported[0])
}

#[cfg(test)]
mod tests {
    use super::acquire_with_recovery;
    use ww3d_gpu::GpuError::*;

    #[test]
    fn acquisition_fences_only_fallback_draws_and_propagates_wait_failure() {
        use super::{reserve_drawable, Drawable, EngineError};

        let visible = reserve_drawable(Ok(7), true, || panic!("visible drawable already acquired"));
        assert_eq!(visible.unwrap(), Drawable::Surface(7));
        for reason in [SurfaceOccluded, SurfaceTimeout] {
            let mut waited = false;
            let fallback = reserve_drawable::<u32>(Err(reason), true, || {
                waited = true;
                Ok(())
            });
            assert!(waited);
            assert_eq!(fallback.unwrap(), Drawable::Fallback);
        }
        let pending = reserve_drawable::<u32>(Err(SurfaceTimeout), false, || panic!("too early"));
        assert_eq!(pending.unwrap(), Drawable::PendingFallback);
        let failed = reserve_drawable::<u32>(Err(SurfaceOccluded), true, || {
            Err(EngineError::Rendering("fence failed".into()))
        });
        assert!(matches!(failed, Err(EngineError::Rendering(message)) if message == "fence failed"));
        let lost = reserve_drawable::<u32>(Err(DeviceLost), true, || panic!("device lost"));
        assert!(lost.is_err());
    }

    #[test]
    fn fallback_limits_queued_frames_and_retries_failed_waits_in_order() {
        use super::reserve_fallback;
        use std::collections::VecDeque;

        let mut pending = VecDeque::new();
        let mut retired = Vec::new();
        for frame in 1..=180 {
            reserve_fallback(&mut pending, 2, |&id| {
                retired.push(id);
                Ok::<_, ()>(())
            })
            .unwrap();
            pending.push_back(frame);
            assert!(pending.len() <= 2);
        }
        assert_eq!(retired, (1..=178).collect::<Vec<_>>());
        assert_eq!(reserve_fallback(&mut pending, 2, |&id| Err(id)), Err(179));
        assert_eq!(pending, [179, 180]);
        reserve_fallback(&mut pending, 1, |&id| {
            retired.push(id);
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(retired, (1..=180).collect::<Vec<_>>());
        assert!(pending.is_empty());
    }

    #[test]
    fn stale_surface_reconfigures_before_one_retry() {
        for (error, expected) in [(SurfaceLost, 2), (SurfaceOutdated, 1)] {
            let configured = std::cell::Cell::new(0);
            let mut first = Some(error);
            let result = acquire_with_recovery(
                &mut 1,
                |surface| match first.take() {
                    Some(error) => Err(error),
                    None => {
                        assert_eq!(configured.get(), *surface);
                        Ok(*surface)
                    }
                },
                || Ok(2),
                |surface| configured.set(*surface),
            );
            assert_eq!(result.unwrap(), expected);
        }
        let mut attempts = [Err::<(), _>(SurfaceOutdated), Err(SurfaceLost)].into_iter();
        let result =
            acquire_with_recovery(&mut (), |_| attempts.next().unwrap(), || panic!(), |_| {});
        assert!(matches!(result, Err(SurfaceLost)));
    }

    #[test]
    fn failed_recreation_does_not_configure_the_lost_surface() {
        let mut surface = 1;
        let result = acquire_with_recovery(
            &mut surface,
            |_| Err::<(), _>(SurfaceLost),
            || Err(DeviceLost),
            |_| panic!("configured a lost surface"),
        );
        assert!(matches!(result, Err(DeviceLost)));
        assert_eq!(surface, 1);
    }

    #[test]
    fn blocked_or_invalid_drawables_skip_recovery() {
        for error in [
            SurfaceOccluded,
            SurfaceTimeout,
            SurfaceValidation,
            OutOfMemory,
            DeviceLost,
        ] {
            let mut first = Some(error);
            let result = acquire_with_recovery(
                &mut (),
                |_| Err::<(), _>(first.take().unwrap()),
                || panic!("unexpected surface recreation"),
                |_| panic!("unexpected surface reconfiguration"),
            );
            assert!(result.is_err());
        }
    }
}
