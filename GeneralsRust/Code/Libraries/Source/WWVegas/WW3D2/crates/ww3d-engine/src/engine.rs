//! Engine lifecycle, frame loop, timing, settings, and host initialization helpers.

use super::*;

impl Engine {
    /// Create a windowed engine instance using the supplied surface target.
    /// Reference: ww3d.cpp:185-234 (WW3D::Init)
    ///
    /// This initializes the WW3D engine with a window surface for rendering.
    ///
    /// The C++ Init() function performs:
    /// - DirectX 8 wrapper initialization
    /// - Debug resource allocation
    /// - High-resolution timer setup (timeBeginPeriod)
    /// - Dazzle system initialization from INI file
    /// - Default static sort lists creation
    /// - Animation-triggered sound system initialization
    ///
    /// The Rust version modernizes this by:
    /// - Using wgpu instead of DirectX 8
    /// - Async device initialization
    /// - Thread-safe resource management
    /// - Cross-platform compatibility
    pub fn new_windowed_blocking<W>(window: W, config: EngineConfig) -> EngineResult<Self>
    where
        W: Into<wgpu::SurfaceTarget<'static>> + Send + Sync + 'static,
    {
        pollster::block_on(Self::new_windowed(window, config))
    }

    pub fn new_headless_blocking(config: EngineConfig) -> EngineResult<Self> {
        pollster::block_on(Self::new_headless(config))
    }

    pub fn into_shared(self) -> SharedEngine {
        SharedEngine::new(Mutex::new(self))
    }

    pub async fn new_windowed<W>(window: W, config: EngineConfig) -> EngineResult<Self>
    where
        W: Into<wgpu::SurfaceTarget<'static>> + Send + Sync + 'static,
    {
        ensure_class_registry_initialized();
        let instance = Arc::new(wgpu::Instance::new(config.instance_descriptor()));
        let surface_target = window.into();
        let surface = instance
            .create_surface(surface_target)
            .map_err(|err| EngineError::SurfaceCreation(format!("{err:?}")))?;

        let adapter = request_adapter(&instance, Some(&surface), config.power_preference).await?;
        let adapter_info = adapter.get_info();

        let (gpu_device, device_authority) = {
            let authority = DeviceAuthority::new();
            let gpu = acquire_or_create_gpu_device(
                &adapter,
                config.features,
                config.limits.clone(),
                &authority,
            )
            .await?;
            (gpu, authority)
        };

        let device = gpu_device.device_arc();
        let queue = gpu_device.queue_arc();

        let surface_state = WindowSurfaceState::new(surface, &adapter, &device, &config);
        let color_format = surface_state.color_format();
        let depth_format = config.enable_depth.then_some(config.depth_format);

        let now = Instant::now();

        Ok(Self {
            #[cfg(target_arch = "wasm32")]
            _thread_local: std::marker::PhantomData,
            _instance: instance,
            _adapter: adapter,
            adapter_info,
            device,
            queue,
            gpu_device,
            _device_authority: device_authority,
            surface: SurfaceMode::Windowed(surface_state),
            settings: EngineSettings::default(),
            #[cfg(target_os = "macos")]
            window_submit: None,
            #[cfg(target_os = "macos")]
            overlap_next: false,
            frame_submit: Arc::new(Mutex::new(frame_submit::FrameSubmitState::new())),
            frame_active: false,
            frame_index: 0,
            last_frame_start: None,
            last_emitted_timing: None,
            frame_clock_open: false,
            color_format,
            _depth_format: depth_format,
            subsystems: EngineSubsystems::new(),
            start_time: now,
            fps_counter: FpsCounter::new(),
            // Initialize sync time to 0 (matches C++ ww3d.cpp:87-88)
            sync_time: 0,
            previous_sync_time: 0,
            pending_screenshot_readbacks: Vec::new(),
            last_frame_stats: RenderFrameStats::default(),
            fixed_clock: None,
        })
    }

    /// Create a headless engine instance that renders into an off-screen texture.
    ///
    /// This creates an engine without a window surface, useful for:
    /// - Server-side rendering
    /// - Automated testing
    /// - Screenshot/video generation
    /// - Thumbnail generation
    ///
    /// Note: The C++ version does not support headless mode. This is a Rust
    /// enhancement that provides additional flexibility.
    pub async fn new_headless(config: EngineConfig) -> EngineResult<Self> {
        ensure_class_registry_initialized();
        let instance = Arc::new(wgpu::Instance::new(config.instance_descriptor()));
        let adapter = request_adapter(&instance, None, config.power_preference).await?;
        let authority = DeviceAuthority::new();
        let gpu_device = acquire_or_create_gpu_device(
            &adapter,
            config.features,
            config.limits.clone(),
            &authority,
        )
        .await?;
        Ok(Self::assemble_headless(
            config, instance, adapter, gpu_device, authority,
        ))
    }

    /// Create a headless engine that renders on a host-owned device.
    ///
    /// Several engines (one per game instance) can share one [`HostGpu`]: each
    /// keeps its own off-screen target, frame bookkeeping and device authority,
    /// so a host can composite their targets without a CPU read-back.
    pub fn new_headless_on(config: EngineConfig, host: &HostGpu) -> EngineResult<Self> {
        ensure_class_registry_initialized();
        let authority = DeviceAuthority::new();
        authority
            .adopt_device((*host.device).clone(), (*host.queue).clone())
            .map_err(EngineError::Gpu)?;
        let gpu_device = Arc::new(GpuDevice::from_shared(
            Arc::clone(&host.device),
            Arc::clone(&host.queue),
        ));
        Ok(Self::assemble_headless(
            config,
            Arc::clone(&host.instance),
            host.adapter.clone(),
            gpu_device,
            authority,
        ))
    }

    fn assemble_headless(
        config: EngineConfig,
        instance: Arc<wgpu::Instance>,
        adapter: wgpu::Adapter,
        gpu_device: Arc<GpuDevice>,
        device_authority: DeviceAuthority,
    ) -> Self {
        let adapter_info = adapter.get_info();
        let device = gpu_device.device_arc();
        let queue = gpu_device.queue_arc();

        let format = config
            .color_format
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        let depth_format = config.enable_depth.then_some(config.depth_format);

        let target = HeadlessTarget::new(
            &device,
            config.width,
            config.height,
            format,
            depth_format,
            config.sample_count,
        );

        let now = Instant::now();

        Self {
            #[cfg(target_arch = "wasm32")]
            _thread_local: std::marker::PhantomData,
            _instance: instance,
            _adapter: adapter,
            adapter_info,
            device,
            queue,
            gpu_device,
            _device_authority: device_authority,
            surface: SurfaceMode::Headless(target),
            settings: EngineSettings::default(),
            #[cfg(target_os = "macos")]
            window_submit: None,
            #[cfg(target_os = "macos")]
            overlap_next: false,
            frame_submit: Arc::new(Mutex::new(frame_submit::FrameSubmitState::new())),
            frame_active: false,
            frame_index: 0,
            last_frame_start: None,
            last_emitted_timing: None,
            frame_clock_open: false,
            color_format: format,
            _depth_format: depth_format,
            subsystems: EngineSubsystems::new(),
            start_time: now,
            fps_counter: FpsCounter::new(),
            // Initialize sync time to 0 (matches C++ ww3d.cpp:87-88)
            sync_time: 0,
            previous_sync_time: 0,
            pending_screenshot_readbacks: Vec::new(),
            last_frame_stats: RenderFrameStats::default(),
            fixed_clock: None,
        }
    }

    /// Single-sample color target of a headless engine (`None` when windowed
    /// or multisampled). A host copies it out after a completed frame.
    pub fn headless_color_texture(&self) -> Option<&wgpu::Texture> {
        match &self.surface {
            SurfaceMode::Headless(target) if target.sample_count == 1 => Some(&target.color),
            _ => None,
        }
    }

    /// Update all subsystems (should be called before begin_render each frame)
    pub fn update(&mut self) -> EngineResult<()> {
        let now = Instant::now();
        let delta_time = self
            .last_frame_start
            .map(|last| now.duration_since(last))
            .unwrap_or(Duration::from_secs_f32(1.0 / 60.0));

        let mut total_time = now.duration_since(self.start_time);
        let mut delta_time = delta_time;
        if let Some(fixed) = self.fixed_clock {
            total_time = fixed.total_time;
            delta_time = fixed.delta_time;
        }

        self.fps_counter.record_frame(now);

        let timing = FrameTiming {
            frame_number: self.frame_index,
            delta_time,
            total_time,
            fps: self.fps_counter.fps(),
            frame_start: now,
            sync_time: self.sync_time,
            previous_sync_time: self.previous_sync_time,
        };

        // Update all subsystems
        self.subsystems.update(&timing);

        // SINGLE FRAME CLOCK OWNER: update() opens the frame and is the ONLY
        // last_frame_start writer. C++ anchor: GameEngine::execute
        // (GameEngine.cpp:774-884) runs one update() + one draw per iteration
        // with no second clock stamp between them, so the dt feeding
        // TheGameLogic spans the FULL previous frame (WW3D update + logic
        // batch + render; logic cadence 30 Hz — W3DView.cpp:84
        // TheW3DFrameLengthInMsec = 1000/LOGICFRAMES_PER_SECOND).
        // Measured failure this fixes: when begin_render() also stamped the
        // clock, frame N's WW3D-update + logic-batch duration was excluded
        // from frame N+1's dt, the logic accumulator under-filled every
        // frame, and the sim settled at 1.6-2 logic steps per 98-190 ms
        // frame (~16-17 fps) instead of 30.
        // Main drive_frame uses update()+timing() without WW3D begin_render.
        // Advance last_frame_start here so delta_seconds reflects wall time between
        // logic frames (otherwise timing always falls back to 1/60 and construction
        // / production stall under slow headless renders).
        self.last_frame_start = Some(now);
        self.frame_clock_open = true;
        self.last_emitted_timing = Some(timing);

        Ok(())
    }

    /// Opt in for this render only. Exclusive window hosts can run the next
    /// CPU-only logic step before waiting for submission and reusing resources.
    #[cfg(target_os = "macos")]
    pub fn overlap_window_submit(&mut self, enabled: bool) {
        self.overlap_next = enabled;
        if enabled && self.window_submit.is_none() {
            self.window_submit = frame_submit::WindowSubmit::start(self.queue.clone(), self.frame_submit.clone());
        }
    }

    pub fn wait_for_window_submit(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(worker) = &mut self.window_submit {
            worker.wait();
        }
    }

    /// Wait for the window before sampling a retained scene. No render
    /// clock, encoder or frame is opened until the normal begin_render call.
    #[cfg(target_os = "macos")]
    pub fn reserve_window_drawable(&mut self) {
        self.wait_for_window_submit();
        if !self.frame_active && let SurfaceMode::Windowed(window) = &mut self.surface {
            window.reserved.get_or_insert_with(|| ww3d_gpu::acquire_surface_texture(&window.surface));
        }
    }

    /// Abandon an unused reservation if frame preparation exited early.
    #[cfg(target_os = "macos")]
    pub fn release_window_drawable(&mut self) {
        if let SurfaceMode::Windowed(window) = &mut self.surface {
            window.reserved = None;
        }
    }

    /// Shared frame-submit bookkeeping (explicit ownership; no process bridge).
    pub fn frame_submit_state(&self) -> FrameSubmitHandle {
        Arc::clone(&self.frame_submit)
    }

    /// Start a new frame (matches WW3D::Begin_Render())
    /// Reference: ww3d.cpp:708-779, ww3d.h:115
    ///
    /// This function marks the start of rendering for a new frame. It must be paired
    /// with a call to end_render(). Between these two calls, you can render scenes
    /// and objects.
    ///
    /// The C++ version performs:
    /// - Device cooperative level testing (D3D specific)
    /// - Memory allocation statistics tracking
    /// - Texture loader updates
    /// - Dynamic buffer resets
    /// - Movie capture frame grabbing
    /// - Viewport setup for clearing
    /// - Scene begin
    pub fn begin_render(&mut self) -> EngineResult<RenderFrame> {
        self.wait_for_window_submit();
        if self.frame_active {
            return Err(EngineError::FrameInProgress);
        }

        self.frame_index = self.frame_index.wrapping_add(1);
        let start_time = Instant::now();

        // FPS: exactly one sample per frame cycle. update() already recorded
        // it when it opened the clock (game loop); begin_render-only cycles
        // (examples, tests, demo loops that never call update()) take the
        // once-per-frame sample here instead.
        if !self.frame_clock_open {
            self.fps_counter.record_frame(start_time);
        }

        // Calculate timing information
        let delta_time = self
            .last_frame_start
            .map(|last| start_time.duration_since(last))
            .unwrap_or(Duration::from_secs_f32(1.0 / 60.0));

        let mut total_time = start_time.duration_since(self.start_time);
        let mut delta_time = delta_time;
        if let Some(fixed) = self.fixed_clock {
            total_time = fixed.total_time;
            delta_time = fixed.delta_time;
        }

        let timing = FrameTiming {
            frame_number: self.frame_index,
            delta_time,
            total_time,
            fps: self.fps_counter.fps(),
            frame_start: start_time,
            sync_time: self.sync_time,
            previous_sync_time: self.previous_sync_time,
        };

        // READ, NEVER STAMP the frame clock when update() opened it: stamping
        // here used to exclude frame N's WW3D-update + logic-batch from frame
        // N+1's dt (1.6-2 steps per 98-190 ms frame ~ 16-17 fps equilibrium
        // instead of 30; see update()). begin_render-only cycles must still
        // advance the clock, or their dt would grow without bound.
        if !self.frame_clock_open {
            self.last_frame_start = Some(start_time);
        }
        self.frame_clock_open = false;
        self.last_emitted_timing = Some(timing);

        // Counters are sampled before any frame object (encoder included) exists.
        let stats_probe = frame_stats::FrameStatsProbe::begin(&self.device);
        let depth_has_stencil = self
            ._depth_format
            .is_some_and(|format| format.has_stencil_aspect());

        match &mut self.surface {
            SurfaceMode::Windowed(surface_state) => {
                let drawable = surface_state.reserved.take()
                    .unwrap_or_else(|| ww3d_gpu::acquire_surface_texture(&surface_state.surface));
                match drawable {
                    Ok(frame) => {
                        let view = Arc::new(
                            frame
                                .texture
                                .create_view(&wgpu::TextureViewDescriptor::default()),
                        );
                        let depth_view = surface_state.depth_view();
                        self.frame_active = true;
                        self.frame_submit.lock().on_begin_frame();
                        Ok(RenderFrame {
                            device: Arc::clone(&self.device),
                            queue: Arc::clone(&self.queue),
                            encoder: self
                                .gpu_device
                                .create_command_encoder(Some("WW3D Frame Encoder")),
                            color_view: view,
                            depth_view,
                            color_texture: frame.texture.clone(),
                            surface_texture: Some(frame),
                            rendered_offscreen: false,
                            start_time,
                            stats_probe,
                            frame_index: self.frame_index,
                            color_format: self.color_format,
                            scene_pass: ww3d_gpu::scene_pass::ScenePass::for_frame(
                                &self.device,
                                self.frame_index,
                            ),
                            depth_has_stencil,
                            timing,
                        })
                    }
                    Err(err)
                        if matches!(
                            err,
                            ww3d_gpu::GpuError::SurfaceOccluded
                                | ww3d_gpu::GpuError::SurfaceTimeout
                        ) =>
                    {
                        // Metal returns Occluded when the Aqua window is not
                        // composited (common for non-interactive smoke). Keep
                        // drawing into a COPY_SRC fallback so screenshots and
                        // live_frame residuals still observe real GPU content.
                        let view = surface_state.occlusion_fallback.color_view();
                        let depth_view = surface_state
                            .occlusion_fallback
                            .depth_view()
                            .or_else(|| surface_state.depth_view());
                        let color_texture = surface_state.occlusion_fallback.texture().clone();
                        self.frame_active = true;
                        self.frame_submit.lock().on_begin_frame();
                        Ok(RenderFrame {
                            device: Arc::clone(&self.device),
                            queue: Arc::clone(&self.queue),
                            encoder: self
                                .gpu_device
                                .create_command_encoder(Some("WW3D Frame Encoder")),
                            color_view: view,
                            depth_view,
                            color_texture,
                            surface_texture: None,
                            rendered_offscreen: true,
                            start_time,
                            stats_probe,
                            frame_index: self.frame_index,
                            color_format: self.color_format,
                            scene_pass: ww3d_gpu::scene_pass::ScenePass::for_frame(
                                &self.device,
                                self.frame_index,
                            ),
                            depth_has_stencil,
                            timing,
                        })
                    }
                    Err(err) => Err(err.into()),
                }
            }
            SurfaceMode::Headless(target) => {
                let color_view = target.color_view();
                let depth_view = target.depth_view();

                self.frame_active = true;
                self.frame_submit.lock().on_begin_frame();
                Ok(RenderFrame {
                    device: Arc::clone(&self.device),
                    queue: Arc::clone(&self.queue),
                    encoder: self
                        .gpu_device
                        .create_command_encoder(Some("WW3D Frame Encoder")),
                    color_view,
                    depth_view,
                    color_texture: target.color.clone(),
                    surface_texture: None,
                    rendered_offscreen: false,
                    start_time,
                    stats_probe,
                    frame_index: self.frame_index,
                    color_format: self.color_format,
                    scene_pass: ww3d_gpu::scene_pass::ScenePass::for_frame(
                        &self.device,
                        self.frame_index,
                    ),
                    depth_has_stencil,
                    timing,
                })
            }
        }
    }

    /// Complete the current frame and present/capture it (matches WW3D::End_Render())
    /// Reference: ww3d.cpp:999-1041, ww3d.h:122
    ///
    /// This function marks the completion of a frame. It submits all rendering commands,
    /// processes screenshots, and presents the frame to the screen (if windowed).
    ///
    /// The C++ version performs:
    /// - Sorting renderer flush
    /// - D3D End_Scene
    /// - Frame count increment
    /// - Debug statistics end
    /// - Render state cache invalidation
    pub fn end_render(&mut self, frame: RenderFrame) -> EngineResult<()> {
        if !self.frame_active {
            return Err(EngineError::NoFrameInProgress);
        }
        // The frame token is consumed by this call. Always drop active-frame state even if
        // submission/present/capture paths error, otherwise one failed frame poisons all future
        // begin_render calls with FrameInProgress.
        self.frame_active = false;

        let RenderFrame {
            device: _,
            queue: _,
            mut encoder,
            color_view: _,
            depth_view: _,
            color_texture: _,
            mut surface_texture,
            rendered_offscreen: frame_rendered_offscreen,
            start_time,
            mut stats_probe,
            frame_index: _,
            color_format: _,
            timing: _,
            scene_pass,
            depth_has_stencil: _,
        } = frame;

        // The open scene pass must end before the encoder finishes.
        stats_probe.render_passes = stats_probe.render_passes.saturating_add(scene_pass.opened());
        scene_pass.finish(&mut encoder, &self.device, &self.queue);
        #[cfg(target_os = "macos")]
        if std::mem::take(&mut self.overlap_next)
            && self.settings.pending_screenshots.is_empty()
            && self.pending_screenshot_readbacks.is_empty()
            && !self.settings.movie_capture.enabled
            && !self.settings.movie_capture.single_frame_pending
            && surface_texture.is_some()
            && let Some(worker) = &mut self.window_submit
        {
            self.last_frame_stats = stats_probe.finish(&self.device, self.frame_index, start_time.elapsed());
            worker.dispatch(encoder, surface_texture.take().unwrap(), self.frame_index);
            return Ok(());
        }
        let command_buffer = encoder.finish();
        self.last_frame_stats =
            stats_probe.finish(&self.device, self.frame_index, start_time.elapsed());
        // Frame-owned submit: uploads + this encoder + overlays in one queue.submit.
        self.frame_submit
            .lock()
            .submit_owned_frame(&self.queue, command_buffer, self.frame_index);

        let rendered_offscreen = frame_rendered_offscreen;
        self.process_pending_screenshots(surface_texture.as_ref())?;
        if surface_texture.is_none() && rendered_offscreen {
            // Capture from the occlusion fallback color target.
            let occlusion = if let SurfaceMode::Windowed(surface_state) = &self.surface {
                let (width, height) = surface_state.occlusion_fallback.size();
                Some((
                    surface_state.occlusion_fallback.texture().clone(),
                    width,
                    height,
                    surface_state.occlusion_fallback.format,
                ))
            } else {
                None
            };
            if let Some((texture, width, height, format)) = occlusion {
                let requests: Vec<_> = self.settings.pending_screenshots.drain(..).collect();
                for request in requests {
                    if let Err(err) = self.queue_texture_capture_readback(
                        &texture,
                        width,
                        height,
                        format,
                        &request.path,
                    ) {
                        eprintln!(
                            "WW3D occlusion-fallback screenshot queue failed for {}: {}",
                            request.path.display(),
                            err
                        );
                    }
                }
            }
        }

        if let Some(texture) = surface_texture.take() {
            self.gpu_device.present_surface_texture(texture);
        } else if self.surface_requires_capture() {
            self.capture_headless_frame()?;
        }

        Ok(())
    }

    /// Replace wall time with a fixed clock (`None` restores wall time).
    pub fn set_fixed_clock(&mut self, clock: Option<FixedClock>) {
        self.fixed_clock = clock;
    }

    /// Counters of the most recently submitted frame.
    pub fn last_frame_stats(&self) -> RenderFrameStats {
        self.last_frame_stats
    }

    /// Get current frame timing information
    pub fn timing(&self) -> FrameTiming {
        // Prefer the snapshot produced by update()/begin_render so callers that
        // sequence update() then timing() observe the real frame delta rather than
        // a near-zero duration since last_frame_start was just stamped.
        if let Some(timing) = self.last_emitted_timing {
            return timing;
        }
        let now = Instant::now();
        let delta_time = self
            .last_frame_start
            .map(|last| now.duration_since(last))
            .unwrap_or(Duration::from_secs_f32(1.0 / 60.0));
        let total_time = now.duration_since(self.start_time);

        FrameTiming {
            frame_number: self.frame_index,
            delta_time,
            total_time,
            fps: self.fps_counter.fps(),
            frame_start: now,
            sync_time: self.sync_time,
            previous_sync_time: self.previous_sync_time,
        }
    }

    /// Set the sync time for this frame (matches WW3D::Sync())
    /// Reference: ww3d.cpp:1097-1101, ww3d.h:134
    ///
    /// This function is used to synchronize the engine's internal time with the game's
    /// logical time. The application should call this at the start of every frame with
    /// the current game time in milliseconds.
    ///
    /// # Arguments
    /// * `sync_time` - Current game time in milliseconds
    pub fn sync(&mut self, sync_time: u32) {
        // Matches C++ ww3d.cpp:1097-1101:
        // void WW3D::Sync(unsigned int sync_time)
        // {
        //     PreviousSyncTime = SyncTime;
        //     SyncTime = sync_time;
        // }
        self.previous_sync_time = self.sync_time;
        self.sync_time = sync_time;
    }

    /// Get the current sync time in milliseconds (matches WW3D::Get_Sync_Time())
    /// Reference: ww3d.h:135
    pub fn get_sync_time(&self) -> u32 {
        self.sync_time
    }

    /// Get the frame time (delta) in milliseconds (matches WW3D::Get_Frame_Time())
    /// Reference: ww3d.h:136
    pub fn get_frame_time(&self) -> u32 {
        self.sync_time.wrapping_sub(self.previous_sync_time)
    }

    /// Get the current frame count (matches WW3D::Get_Frame_Count())
    /// Reference: ww3d.h:137
    pub fn get_frame_count(&self) -> u64 {
        self.frame_index
    }

    /// Get current FPS
    pub fn fps(&self) -> f32 {
        self.fps_counter.fps()
    }

    /// Get total elapsed time since engine start
    pub fn elapsed_time(&self) -> Duration {
        Instant::now().duration_since(self.start_time)
    }

    /// Queue an input event for processing
    pub fn queue_input(&mut self, event: InputEvent) {
        self.subsystems.queue_input(event);
    }

    /// Set an input handler
    pub fn set_input_handler(&mut self, handler: Box<dyn InputHandler>) {
        self.subsystems.set_input_handler(handler);
    }

    /// Register a subsystem
    pub fn register_subsystem(&mut self, subsystem: Box<dyn Subsystem>) {
        self.subsystems.register_subsystem(subsystem);
    }

    /// Get a reference to the subsystems container
    pub fn subsystems(&self) -> &EngineSubsystems {
        &self.subsystems
    }

    /// Get a mutable reference to the subsystems container
    pub fn subsystems_mut(&mut self) -> &mut EngineSubsystems {
        &mut self.subsystems
    }

    /// Resize the active surface.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.wait_for_window_submit();
        match &mut self.surface {
            SurfaceMode::Windowed(surface) => {
                surface.resize(&self.device, width, height);
                self.color_format = surface.color_format();
            }
            SurfaceMode::Headless(target) => {
                target.resize(&self.device, width, height);
            }
        }
    }

    /// Configure the swap interval (VSync) equivalent.
    pub fn set_swap_interval(&mut self, interval: i32) {
        self.wait_for_window_submit();
        self.settings.swap_interval = interval.max(0);
        if let SurfaceMode::Windowed(surface_state) = &mut self.surface {
            surface_state.set_swap_interval(&self.device, self.settings.swap_interval);
        }
    }

    /// Retrieve the swap interval.
    pub fn swap_interval(&self) -> i32 {
        self.settings.swap_interval
    }

    /// Apply a texture reduction factor (mip bias) as the DX8 renderer exposed.
    pub fn set_texture_reduction(&mut self, reduction: u32) {
        self.settings.texture_reduction = reduction;
    }

    /// Current texture reduction factor.
    pub fn texture_reduction(&self) -> u32 {
        self.settings.texture_reduction
    }

    /// Enable or disable movie capture.
    pub fn set_movie_capture_enabled(&mut self, enabled: bool) {
        if enabled && !self.settings.movie_capture.enabled {
            self.settings.movie_capture.frame_counter = 0;
        }
        self.settings.movie_capture.enabled = enabled;
    }

    /// Queue a single-frame movie capture (matches `Start_Single_Frame_Movie_Capture`).
    pub fn request_single_frame_capture(&mut self) {
        self.settings.movie_capture.single_frame_pending = true;
    }

    /// Configure movie capture output directory and base filename.
    pub fn set_movie_capture_output(&mut self, directory: PathBuf, base_name: String) {
        self.settings
            .movie_capture
            .configure_output(directory, base_name);
    }

    fn surface_requires_capture(&self) -> bool {
        matches!(self.surface, SurfaceMode::Headless(_))
            && (self.settings.movie_capture.enabled
                || self.settings.movie_capture.single_frame_pending)
    }

    fn capture_headless_frame(&mut self) -> EngineResult<()> {
        // Headless capture will blit the colour target into a CPU-visible buffer.
        // The actual read-back pipeline will be implemented when the movie/screenshot
        // infrastructure is ready. For now we just clear the single-frame flag so
        // successive frames are not queued endlessly.
        self.settings.movie_capture.single_frame_pending = false;
        Ok(())
    }

    /// Query adapter properties for feature parity reporting.
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.adapter_info
    }

    /// Expose the underlying device for systems that still expect direct access.
    pub fn device(&self) -> Arc<wgpu::Device> {
        Arc::clone(&self.device)
    }

    /// Expose the underlying queue.
    pub fn queue(&self) -> Arc<wgpu::Queue> {
        Arc::clone(&self.queue)
    }

    /// Expose the higher-level GPU device wrapper used by renderer modules.
    pub fn gpu_device(&self) -> Arc<GpuDevice> {
        Arc::clone(&self.gpu_device)
    }

    /// Back buffer color format advertised to renderers.
    pub fn color_format(&self) -> wgpu::TextureFormat {
        self.color_format
    }

    /// Depth-stencil format currently configured, if any.
    pub fn depth_format(&self) -> Option<wgpu::TextureFormat> {
        self._depth_format
    }

    /// Current logical surface size in pixels.
    pub fn surface_size(&self) -> (u32, u32) {
        match &self.surface {
            SurfaceMode::Windowed(surface) => (surface.config.width, surface.config.height),
            SurfaceMode::Headless(target) => target.size(),
        }
    }
}

/// Initialise a windowed engine (blocking). Caller owns the returned handle.
pub fn init_with_window_blocking<W>(window: W, config: EngineConfig) -> EngineResult<SharedEngine>
where
    W: Into<wgpu::SurfaceTarget<'static>> + Send + Sync + 'static,
{
    Ok(Engine::new_windowed_blocking(window, config)?.into_shared())
}

/// Initialise a windowed engine. Caller owns the returned handle.
pub async fn init_with_window<W>(window: W, config: EngineConfig) -> EngineResult<SharedEngine>
where
    W: Into<wgpu::SurfaceTarget<'static>> + Send + Sync + 'static,
{
    Ok(Engine::new_windowed(window, config).await?.into_shared())
}

/// Initialise a headless engine (blocking). Caller owns the returned handle.
pub fn init_headless_blocking(config: EngineConfig) -> EngineResult<SharedEngine> {
    Ok(Engine::new_headless_blocking(config)?.into_shared())
}

/// Initialise a headless engine. Caller owns the returned handle.
pub async fn init_headless(config: EngineConfig) -> EngineResult<SharedEngine> {
    Ok(Engine::new_headless(config).await?.into_shared())
}

/// Initialise a headless engine on a host-owned device. Caller owns the handle.
pub fn init_headless_on(config: EngineConfig, host: &HostGpu) -> EngineResult<SharedEngine> {
    Ok(Engine::new_headless_on(config, host)?.into_shared())
}

/// One wgpu device owned by a host that runs several engines (for example a
/// multi-instance viewer). Each engine adopts it through its own
/// [`DeviceAuthority`]; there is no process-wide device slot.
#[derive(Debug, Clone)]
pub struct HostGpu {
    pub instance: Arc<wgpu::Instance>,
    pub adapter: wgpu::Adapter,
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
}

impl HostGpu {
    /// Request a device with the same features and limits a headless engine
    /// built from `config` would request for itself.
    pub async fn request(config: &EngineConfig) -> EngineResult<Self> {
        ensure_class_registry_initialized();
        let instance = Arc::new(wgpu::Instance::new(config.instance_descriptor()));
        let adapter = request_adapter(&instance, None, config.power_preference).await?;
        let authority = DeviceAuthority::new();
        let gpu = acquire_or_create_gpu_device(
            &adapter,
            config.features,
            config.limits.clone(),
            &authority,
        )
        .await?;
        Ok(Self {
            instance,
            adapter,
            device: gpu.device_arc(),
            queue: gpu.queue_arc(),
        })
    }
}

/// Enumerate GPU adapters without a live engine instance.
pub fn enumerate_adapters(backends: wgpu::Backends) -> Vec<wgpu::AdapterInfo> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        flags: wgpu::InstanceFlags::default(),
        memory_budget_thresholds: Default::default(),
        backend_options: Default::default(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });

    pollster::block_on(instance.enumerate_adapters(backends))
        .into_iter()
        .map(|adapter| adapter.get_info())
        .collect()
}
