#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) enum SoundType {
    Select,
    Command,
    ConstructionComplete,
    UnitReady,
    UpgradeComplete,
    Hit,
    Explosion,
    Build,
}

pub(super) struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

/// C++ `GameEngine.h:13` `DEFAULT_MAX_FPS` — execute present cap, not logic Hz.
pub(super) const DEFAULT_MAX_FPS: u32 = 45;
/// Original execute-only interval before W3DDisplay applies its draw wait.
/// C++ `GameEngine::execute` (`GameEngine.cpp:856-857`) uses
/// `DWORD limit = (1000.0f/m_maxFPS)-1` after `m_maxFPS = DEFAULT_MAX_FPS`
/// (`GameEngine.cpp:271`). This is the windowed present/execute cap only;
/// logic stays 30 Hz (`HEADLESS_LOGIC_INTERVAL` / `LOGICFRAMES_PER_SECOND`).
pub(super) const FRAME_INTERVAL: Duration =
    Duration::from_micros(1_000_000 / DEFAULT_MAX_FPS as u64);
/// Headless logic residual: ~30 Hz fixed step without waiting on GPU present.
pub(super) const HEADLESS_LOGIC_INTERVAL: Duration = Duration::from_nanos(33_333_333);

// Only a published shell world can supply the two root poses for a blend.
// A menu over a suspended match or a loading screen has no moving backdrop.
fn shell_motion_period(state: GameState, published: Option<GameMode>) -> Option<Duration> {
    (state == GameState::Menu && published == Some(GameMode::Shell))
        .then_some(HEADLESS_LOGIC_INTERVAL)
}
/// C++ `TheW3DFrameLengthInMsec` / `W3D_FRAME_LENGTH_MS`.
pub(super) const W3D_FRAME_LENGTH_MS: u32 = 33;
/// C++ `W3DDisplay::draw` `minTime = 30` present cap (busy-wait `< minTime-1`).
pub(super) const W3D_DRAW_MIN_TIME_MS: u32 = 30;

pub(super) struct AverageFpsTracker {
    history: [f64; 30],
    offset: usize,
    samples: usize,
    average: f32,
    last: Option<Instant>,
}

impl AverageFpsTracker {
    pub(super) const fn new() -> Self {
        Self {
            history: [0.0; 30],
            offset: 0,
            samples: 0,
            average: 30.0,
            last: None,
        }
    }

    fn note_frame(&mut self) -> f32 {
        self.note_frame_at(Instant::now())
    }

    fn note_frame_at(&mut self, now: Instant) -> f32 {
        const MAX_FRAME_TIME_CUTOFF: f64 = 0.5;
        let elapsed = match self.last {
            Some(prev) => now.saturating_duration_since(prev).as_secs_f64(),
            None => 1.0 / 30.0,
        };
        self.last = Some(now);
        if elapsed > 0.0 && elapsed <= MAX_FRAME_TIME_CUTOFF {
            self.history[self.offset] = 1.0 / elapsed;
            self.offset = (self.offset + 1) % 30;
            self.samples = (self.samples + 1).min(30);
        }
        if self.samples > 0 {
            let sum: f64 = self.history.iter().take(self.samples).sum();
            self.average = (sum / self.samples as f64) as f32;
        }
        self.average
    }
}

/// WndProc records activation before CreateGameEngine applies it. Keep that
/// pre-engine state with the window's boot operation, rather than a global.
struct StartupWindowFocus {
    window_id: winit::window::WindowId,
    latest: Option<bool>,
}

impl StartupWindowFocus {
    fn new(window_id: winit::window::WindowId) -> Self {
        Self {
            window_id,
            latest: None,
        }
    }

    fn observe(&mut self, event: &Event<()>) {
        if let Event::WindowEvent {
            window_id,
            event: WindowEvent::Focused(focused),
        } = event
        {
            if *window_id == self.window_id {
                self.latest = Some(*focused);
            }
        }
    }

    fn take_event(&mut self) -> Option<Event<()>> {
        self.latest.take().map(|focused| Event::WindowEvent {
            window_id: self.window_id,
            event: WindowEvent::Focused(focused),
        })
    }
}

/// Run the actual C&C game
type ApplicationInitFuture = Pin<
    Box<
        dyn Future<Output = Result<(CnCGameEngine, crate::subsystem_manager::ApplicationServices)>>,
    >,
>;

/// The handler owns application compatibility services separately from the engine.
/// Explicit teardown also covers event-loop errors and cancelled startup futures.
#[derive(Default)]
struct ApplicationRunState {
    engine_init_future: Option<ApplicationInitFuture>,
    engine: Option<Box<CnCGameEngine>>,
    services: Option<crate::subsystem_manager::ApplicationServices>,
}

impl ApplicationRunState {
    fn shutdown(&mut self) {
        // Cancellation releases any partially constructed engine before its
        // future-owned application services. A completed engine follows next.
        drop(self.engine_init_future.take());
        drop(self.engine.take());
        if let Some(mut services) = self.services.take() {
            if let Err(error) = services.shutdown() {
                error!("Application services shutdown failed: {error}");
            }
        }
    }
}

impl Drop for ApplicationRunState {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub async fn run_cnc_game(
    event_loop: EventLoop<()>,
    window_attributes: WindowAttributes,
    cmd_args: Arc<CommandLineArgs>,
) -> Result<()> {
    run_cnc_game_with_archive_images(event_loop, window_attributes, cmd_args, Vec::new()).await
}

pub async fn run_cnc_game_with_archive_images(
    event_loop: EventLoop<()>,
    window_attributes: WindowAttributes,
    cmd_args: Arc<CommandLineArgs>,
    mut startup_archive_images: Vec<crate::assets::archive::ArchiveImage>,
) -> Result<()> {
    let _main_services_scope = crate::main_services::MainServicesScope::new();
    let run_loop_entered_at = Instant::now();
    info!("🎮 Starting Command & Conquer Generals Zero Hour - Real Game");

    register_real_game_client_bootstrap();

    let mut pending_window_attributes = Some(window_attributes);
    let mut window: Option<Arc<HostWindow>> = None;
    let mut pending_engine_window: Option<Arc<HostWindow>> = None;
    let mut startup_focus: Option<StartupWindowFocus> = None;
    let mut application = ApplicationRunState::default();
    let mut engine_init_started_at: Option<Instant> = None;
    let mut engine_init_last_log_at: Option<Instant> = None;
    let mut shutdown_logged = false;
    let mut next_redraw_at = Instant::now();
    let mut last_slow_frame_log = None::<Instant>;
    /// Frame-start Instant of the previous drive_frame that fed the logic dt
    /// chain (engine.ww3d.lock().update() + update_with_timing). Anchors the
    /// DT-CHAIN GUARD inside drive_frame: engine.update_with_timing must
    /// receive the true elapsed since the PREVIOUS frame start, never a span
    /// cut short by a mid-frame clock stamp. C++ anchor: GameEngine::execute
    /// (GameEngine.cpp:774-884) has ONE frame clock per iteration — update()
    /// then draw() with no second stamp — so logic dt covers the full
    /// previous frame (WW3D update + logic batch + render).
    let mut last_drive_frame_start: Option<Instant> = None;
    let mut slow_frame_count = 0u32;
    let mut slow_frame_peak = Duration::ZERO;
    let mut slow_ww3d_peak = Duration::ZERO;
    let mut slow_update_peak = Duration::ZERO;
    let mut slow_render_peak = Duration::ZERO;
    let mut last_render_health_log = Instant::now();
    /// Headless present residual: keep live_frame/screenshot alive, but far below logic rate.
    const HEADLESS_PRESENT_INTERVAL: Duration = Duration::from_millis(250);
    const STARTUP_POLL_INTERVAL: Duration = Duration::from_millis(5);
    const MINIMIZED_POLL_INTERVAL: Duration = Duration::from_millis(5);
    let runtime_headless_mode = RuntimeHostBridge::is_headless_mode(cmd_args.as_ref());
    let mut runtime_host_bridge = RuntimeHostBridge::from_command_line(cmd_args.as_ref());
    #[cfg(gpui_menu_native)]
    let poll_for_gpui_menu = cmd_args.get_option_value("menu_backend").map(String::as_str)
        == Some("gpui") && !runtime_headless_mode;
    #[cfg(not(gpui_menu_native))]
    let poll_for_gpui_menu = false;
    if let Some(bridge) = runtime_host_bridge.as_mut() {
        bridge.publish_booting();
    }
    let mut runtime_window_minimized = false;
    let mut next_headless_present_at = Instant::now();


    // Winit's callback cannot return the application's error. Keep only the
    // terminal outcome here, stop dispatch immediately on failure, then return
    // it to GameMain after native teardown. No frame can consume a pending error.
    let failure = std::rc::Rc::new(std::cell::OnceCell::<String>::new());
    let callback_failure = failure.clone();
    let handler = move |event, elwt: &winit::event_loop::ActiveEventLoop| {
        let exiting = matches!(&event, Event::LoopExiting);
        if callback_failure.get().is_some() && !exiting {
            return;
        }
        let callback_result = {
        let ApplicationRunState { engine_init_future, engine, services } = &mut application;
        let mut event_callback = || -> std::result::Result<(), String> {
        elwt.set_control_flow(control_flow_wait_until(next_redraw_at));
        let mut drive_frame = |
            engine: &mut CnCGameEngine,
            current_window: &Arc<HostWindow>,
            runtime_host_bridge: &mut Option<RuntimeHostBridge>,
            render_frame: bool,
        | -> std::result::Result<(), String> {
            if let Some(bridge) = runtime_host_bridge.as_mut() {
                let mut applied = 0u32;
                for command in bridge.drain_commands() {
                    let cmd_label = command.clone();
                    engine.apply_runtime_host_command(&command)?;
                    applied = applied.saturating_add(1);
                    log::info!("runtime_host command applied: {cmd_label}");
                    // Publish after *each* command so menu_click + match_started
                    // land in status.txt before a later SIGSEGV.
                    let snapshot = engine.runtime_host_status_snapshot();
                    bridge.publish_status(&snapshot);
                }
                if engine.take_runtime_host_pending_capture() {
                    bridge.force_capture_request(&engine.ww3d);
                }
                let _ = applied;
            }

            let mut before_logic = |_: &mut CnCGameEngine, _: &FrameTiming| -> std::result::Result<(), String> { Ok(()) };
            let started = Instant::now();
            let update = engine.begin_window_frame(started, render_frame);
            let HostFrameUpdate { frame_started, ww3d_elapsed, update_elapsed } = if update {
                engine.drive_frame_update(&mut last_drive_frame_start, &mut before_logic)?
            } else {
                HostFrameUpdate { frame_started: started, ww3d_elapsed: Duration::ZERO, update_elapsed: Duration::ZERO }
            };
            if update && matches!(engine.get_state(), GameState::InGame)
                && let Some(bridge) = runtime_host_bridge.as_mut()
            {
                bridge.note_update_cpu(update_elapsed);
            }
            let dfn = crate::main_services::main_services()
                .drive_frame_count
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if dfn < 15 || (dfn < 50 && matches!(engine.get_state(), GameState::Menu)) {
                info!("drive_frame #{} update_done {:?} state={:?} render_frame={}", dfn, update_elapsed, engine.get_state(), render_frame);
            }

            let render_started = Instant::now();
            let render_frame = render_frame
                && (runtime_headless_mode || engine.render_limit.due(started))
                && engine.should_present_w3d_frame();
            if render_frame {
                if dfn < 15 || (dfn < 50 && matches!(engine.get_state(), GameState::Menu)) {
                    info!("drive_frame #{} calling render()", dfn);
                }
                match engine.render() {
                    Ok(_) => {
                        engine.golden_after_present();
                        // Both window targets produce real GPU color. Headless
                        // still uses capture to publish a live frame.
                        if !runtime_headless_mode
                            && let Some(bridge) = runtime_host_bridge.as_mut()
                            && let Some(output) = engine.render_pipeline.last_window_frame_output()
                        {
                            bridge.note_windowed_gpu_frame(output);
                        }
                    }
                    Err(e) => {
                        error!("❌ RENDER ERROR: {:?}", e);
                        if let Some(source_err) = e.source() {
                            if let Some(surface_err) =
                                source_err.downcast_ref::<ww3d_gpu::GpuError>()
                            {
                                match surface_err {
                                    ww3d_gpu::GpuError::SurfaceLost => {
                                        error!("🔄 SURFACE LOST: Attempting resize");
                                        engine.resize(current_window.inner_size());
                                    }
                                    ww3d_gpu::GpuError::OutOfMemory => {
                                        error!("💥 OUT OF MEMORY: Exiting");
                                        elwt.exit();
                                    }
                                    _ => {
                                        error!("🚨 Other surface error: {:?}", surface_err);
                                    }
                                }
                            } else {
                                error!("🚨 Non-surface error: {:?}", source_err);
                            }
                        } else {
                            error!("🚨 No source error available");
                        }
                    }
                }
            }
            let render_elapsed = render_started.elapsed();

            let frame_elapsed = frame_started.elapsed();
            if frame_elapsed >= Duration::from_millis(120) {
                slow_frame_count = slow_frame_count.saturating_add(1);
                slow_frame_peak = slow_frame_peak.max(frame_elapsed);
                slow_ww3d_peak = slow_ww3d_peak.max(ww3d_elapsed);
                slow_update_peak = slow_update_peak.max(update_elapsed);
                slow_render_peak = slow_render_peak.max(render_elapsed);
            }
            if frame_elapsed >= Duration::from_millis(300) {
                let should_log = last_slow_frame_log
                    .map(|last| frame_started.duration_since(last) >= Duration::from_secs(1))
                    .unwrap_or(true);
                if should_log {
                    warn!(
                        "Severe slow frame {:?} in {:?} (ww3d={:?}, update={:?}, render={:?}, startup_progress={:.0}%)",
                        frame_elapsed,
                        engine.get_state(),
                        ww3d_elapsed,
                        update_elapsed,
                        render_elapsed,
                        engine.startup_last_reported_progress * 100.0
                    );
                    last_slow_frame_log = Some(frame_started);
                }
            }
            if frame_started.duration_since(last_render_health_log) >= Duration::from_secs(5) {
                if slow_frame_count == 0 {
                    info!(
                        "Render health: ok (state={:?}, render_items={}, no slow frames >120ms in last 5s, startup_progress={:.0}%)",
                        engine.get_state(),
                        engine.render_pipeline.debug_render_item_count(),
                        engine.startup_last_reported_progress * 100.0
                    );
                } else {
                    info!(
                        "Render health: slow_frames={} peak={:?} (ww3d_peak={:?}, update_peak={:?}, render_peak={:?}, state={:?}, render_items={}, startup_progress={:.0}%)",
                        slow_frame_count,
                        slow_frame_peak,
                        slow_ww3d_peak,
                        slow_update_peak,
                        slow_render_peak,
                        engine.get_state(),
                        engine.render_pipeline.debug_render_item_count(),
                        engine.startup_last_reported_progress * 100.0
                    );
                }
                slow_frame_count = 0;
                slow_frame_peak = Duration::ZERO;
                slow_ww3d_peak = Duration::ZERO;
                slow_update_peak = Duration::ZERO;
                slow_render_peak = Duration::ZERO;
                last_render_health_log = frame_started;
            }

            if should_exit_for_smoke_test(
                cmd_args.wants_smoke_test(),
                engine.get_state(),
                engine.startup_last_reported_progress,
                engine.is_state_change_pending(GameState::Exiting),
            ) {
                info!("Smoke test reached main menu; exiting successfully");
                engine.transition_to_state(GameState::Exiting)?;
                elwt.exit();
                return Ok(());
            }

            if let Some(bridge) = runtime_host_bridge.as_mut() {
                let status_started = Instant::now();
                let mut snapshot = engine.runtime_host_status_snapshot();
                snapshot.status_build_ms = status_started.elapsed().as_secs_f32() * 1000.0;
                snapshot.host_update_ms = update_elapsed.as_secs_f32() * 1000.0;
                snapshot.host_render_ms = render_elapsed.as_secs_f32() * 1000.0;
                if !runtime_headless_mode {
                    snapshot.present_period_ms = engine
                        .render_limit.period()
                        .map(|period| period.as_secs_f32() * 1000.0);
                }
                bridge.publish_runtime(&engine.ww3d, &snapshot);
            }
            Ok(())
        };

        if matches!(event, Event::Resumed) && engine.is_none() {
            info!(
                "⏱️ bootstage runloop.event_loop_resume reached in {:.2}ms",
                run_loop_entered_at.elapsed().as_secs_f64() * 1000.0
            );
            let Some(attributes) = pending_window_attributes.take() else {
                return Err("Missing window attributes during startup resume".to_owned());
            };
            #[cfg(not(target_arch = "wasm32"))]
            let mut attributes = attributes;
            #[cfg(not(target_arch = "wasm32"))]
            if !runtime_headless_mode && attributes.position.is_none() {
                if let Some(inner_size) = attributes.inner_size {
                    let monitor = elwt.primary_monitor();
                    let startup_position = match inner_size {
                        winit::dpi::Size::Logical(size) => {
                            crate::win_main::centered_startup_position(
                                monitor.as_ref(),
                                size.width.max(0.0).round() as u32,
                                size.height.max(0.0).round() as u32,
                            )
                        }
                        winit::dpi::Size::Physical(size) => monitor.as_ref().map(|monitor| {
                            crate::win_main::centered_startup_position_from_monitor(
                                monitor.position(),
                                monitor.size(),
                                1.0,
                                size.width,
                                size.height,
                            )
                        }),
                    };
                    if let Some(position) = startup_position {
                        attributes = attributes.with_position(position);
                    }
                }
            }

            let window_create_timer =
                super::boot::BootStageTimer::start("runloop.window_create");
            let created_window = match elwt.create_window(attributes) {
                Ok(window) => {
                    super::app_icon::apply(&window, window.theme());
                    HostWindow::from_winit(Arc::new(window))
                },
                Err(err) => {
                    return Err(format!("Failed to create window: {err}"));
                }
            };
            window_create_timer.finish();

            info!(
                "Window created: {}x{} ({})",
                created_window.inner_size().width,
                created_window.inner_size().height,
                if created_window.fullscreen().is_some() {
                    "Fullscreen"
                } else {
                    "Windowed"
                }
            );

            let window_visible =
                apply_runtime_host_window_visibility(&created_window, runtime_headless_mode);
            if !runtime_headless_mode && !window_visible {
                warn!(
                    "Windowed set_visible(true) but winit is_visible={:?}; window_visible stays false",
                    created_window.is_visible()
                );
            }
            if let Some(bridge) = runtime_host_bridge.as_mut() {
                bridge.publish_booting_from_winit_query(
                    runtime_headless_mode,
                    created_window.is_visible(),
                );
            }
            created_window.request_redraw();
            startup_focus = Some(StartupWindowFocus::new(created_window.id()));
            window = Some(created_window.clone());
            pending_engine_window = Some(created_window);
            return Ok(());
        }

        if engine.is_none() {
            if let Some(startup_focus) = startup_focus.as_mut() {
                startup_focus.observe(&event);
            }
            match event {
                Event::WindowEvent { ref event, window_id } => {
                    if let Some(current_window) = window.as_ref() {
                        if window_id == current_window.id()
                            && matches!(event, WindowEvent::CloseRequested)
                        {
                            info!("Close requested before engine startup completed");
                            elwt.exit();
                            return Ok(());
                        }
                    }
                }
                Event::AboutToWait => {
                    if let Some(bridge) = runtime_host_bridge.as_mut() {
                        let is_visible = match window.as_ref() {
                            Some(current) => current.is_visible(),
                            None => Some(false),
                        };
                        bridge.publish_booting_from_winit_query(
                            runtime_headless_mode,
                            is_visible,
                        );
                        for command in bridge.drain_commands() {
                            if command.trim().eq_ignore_ascii_case("exit") {
                                info!("Runtime host received exit command during startup");
                                elwt.exit();
                                return Ok(());
                            }
                        }
                    }

                    if engine_init_future.is_none() {
                        // The browser supplies its initial physical extent through
                        // ResizeObserver after the canvas is attached to the page.
                        #[cfg(target_arch = "wasm32")]
                        if let Some(pending) = pending_engine_window.as_ref() {
                            let size = pending.inner_size();
                            if size.width == 0 || size.height == 0 {
                                return Ok(());
                            }
                        }

                        if let Some(created_window) = pending_engine_window.take() {
                            #[cfg(target_os = "windows")]
                            {
                                use raw_window_handle::HasWindowHandle;
                                if let Ok(handle) = created_window.window_handle() {
                                    if let raw_window_handle::RawWindowHandle::Win32(win) =
                                        handle.as_raw()
                                    {
                                        crate::main_services::main_services()
                                            .application_window
                                            .store(
                                                win.hwnd.get() as *mut std::ffi::c_void,
                                                std::sync::atomic::Ordering::Relaxed,
                                            );
                                        debug!("Win32 window handle stored");
                                    }
                                }
                            }

                            // C++ BitBlts Install_Final.bmp inside initializeAppWindows,
                            // before GameMain. This host has no GDI DC. The first engine
                            // frame is after CnCGameEngine::new and is not that hold.
                            #[cfg(not(target_os = "windows"))]
                            info!(
                                "Install_Final splash omitted: no GDI surface before engine init"
                            );

                            engine_init_started_at = Some(Instant::now());
                            engine_init_last_log_at = None;
                            created_window
                                .set_title("Command & Conquer Generals Zero Hour - Initializing");
                            let startup_window = created_window.clone();
                            let startup_args = cmd_args.clone();
                            let archive_images = std::mem::take(&mut startup_archive_images);
                            let prewarmed_startup_workers =
                                CnCGameEngine::start_prewarmed_startup_workers(
                                    &startup_window,
                                    startup_args.as_ref(),
                                );
                            *engine_init_future = Some(Box::pin(async move {
                                let startup_total_timer =
                                    super::boot::BootStageTimer::start("runloop.startup_future_total");
                                let startup_game_data_timer =
                                    super::boot::BootStageTimer::start("runloop.startup_gamedata_load");
                                let startup_sources = CnCGameEngine::load_startup_game_data_with_images(None, &archive_images)
                                    .map_err(anyhow::Error::msg)?;
                                startup_game_data_timer.finish();

                                let startup_paths_timer =
                                    super::boot::BootStageTimer::start("runloop.startup_userdata_admit");
                                let paths = crate::config::startup_paths::StartupUserData::admit(
                                    &startup_sources.iter().map(|(_, text)| text.clone()).collect::<Vec<_>>(),
                                    &startup_args,
                                )?;
                                startup_paths_timer.finish();

                                let services_timer =
                                    super::boot::BootStageTimer::start("runloop.application_services_new");
                                let mut services = crate::subsystem_manager::ApplicationServices::new();
                                services_timer.finish();

                                let constructor_timer =
                                    super::boot::BootStageTimer::start("runloop.engine_constructor");
                                let engine = CnCGameEngine::new_for_application(
                                    startup_window,
                                    startup_args,
                                    startup_sources,
                                    paths,
                                    &mut services,
                                    &archive_images,
                                    Some(prewarmed_startup_workers),
                                ).await?;
                                constructor_timer.finish();
                                startup_total_timer.finish();
                                Ok((engine, services))
                            }));
                        }
                    }

                    if let Some(init_future) = engine_init_future.as_mut() {
                        let waker: Waker = Waker::from(Arc::new(NoopWake));
                        let mut cx = Context::from_waker(&waker);
                        match init_future.as_mut().poll(&mut cx) {
                            Poll::Ready(Ok((new_engine, application_services))) => {
                                if let Some(created_window) = window.as_ref() {
                                    info!("C&C Game engine initialized successfully!");
                                    if runtime_headless_mode {
                                        created_window.set_visible(false);
                                    } else {
                                        created_window.set_visible(true);
                                        created_window.focus_window();
                                        #[cfg(not(target_arch = "wasm32"))]
                                        apply_runtime_host_window_placement(created_window);
                                        if !apply_runtime_host_window_visibility(
                                            created_window,
                                            false,
                                        ) {
                                            warn!(
                                                "Windowed engine init complete but winit is_visible={:?}; window_visible stays false",
                                                created_window.is_visible()
                                            );
                                        }
                                    }
                                    created_window.request_redraw();
                                }
                                *engine_init_future = None;
                                engine_init_started_at = None;
                                engine_init_last_log_at = None;
                                let mut new_engine = Box::new(new_engine);
                                #[cfg(gpui_menu_native)]
                                if poll_for_gpui_menu {
                                    new_engine.gpui_menu = Some(super::gpui_menu_host::GpuiMenuHost::new(
                                        application_services.user_data_root(),
                                    ));
                                }
                                if let Some(event) = startup_focus
                                    .as_mut()
                                    .and_then(StartupWindowFocus::take_event)
                                {
                                    new_engine.process_platform_event(&event)
                                        .map_err(|err| format!("Failed to apply startup window focus: {err}"))?;
                                }
                                startup_focus = None;
                                if let Some(bridge) = runtime_host_bridge.as_mut() {
                                    let snapshot = new_engine.runtime_host_status_snapshot();
                                    bridge.publish_runtime(&new_engine.ww3d, &snapshot);
                                }
                                *services = Some(application_services);
                                *engine = Some(new_engine);
                                // Drain the startup worker on this thread. After
                                // WM_KILLFOCUS, macOS may stop waking AboutToWait,
                                // leaving ApplyFpsLimit / Prepared forever unread.
                                #[cfg(not(target_arch = "wasm32"))]
                                if let Some(eng) = engine.as_mut() {
                                    let drain_deadline =
                                        Instant::now() + Duration::from_secs(180);
                                    while matches!(
                                        eng.startup_load_state,
                                        super::StartupLoadState::InProgress { .. }
                                    ) && Instant::now() < drain_deadline
                                    {
                                        if let Err(err) = eng.update_startup_loading() {
                                            warn!(
                                                "startup load drain failed during engine install: {err}"
                                            );
                                            break;
                                        }
                                        std::thread::sleep(STARTUP_POLL_INTERVAL);
                                    }
                                }
                                // Drain may finish Loading→Menu on this thread.
                                // Keep Poll whenever gpui is live so unfocused
                                // macOS WaitUntil cannot freeze status.txt.
                                if matches!(
                                    engine
                                        .as_ref()
                                        .map(|e| &e.startup_load_state),
                                    Some(super::StartupLoadState::InProgress { .. })
                                ) || runtime_host_bridge.is_some()
                                    || poll_for_gpui_menu
                                {
                                    next_redraw_at = Instant::now();
                                    elwt.set_control_flow(ControlFlow::Poll);
                                }
                            }
                            Poll::Ready(Err(err)) => {
                                *engine_init_future = None;
                                return Err(format!("Failed to initialize C&C game engine: {err}"));
                            }
                            Poll::Pending => {
                                if let Some(started_at) = engine_init_started_at {
                                    let should_log = engine_init_last_log_at
                                        .map(|last| {
                                            last.elapsed() >= Duration::from_millis(500)
                                        })
                                        .unwrap_or_else(|| started_at.elapsed() >= Duration::from_millis(500));
                                    if should_log {
                                        info!(
                                            "Engine bootstrap still in progress ({:.2}s elapsed)",
                                            started_at.elapsed().as_secs_f32()
                                        );
                                        engine_init_last_log_at = Some(Instant::now());
                                    }
                                }
                            }
                        }
                    }

                    next_redraw_at = Instant::now() + STARTUP_POLL_INTERVAL;
                    if matches!(
                        engine.as_ref().map(|e| &e.startup_load_state),
                        Some(super::StartupLoadState::InProgress { .. })
                    ) || runtime_host_bridge.is_some()
                    {
                        elwt.set_control_flow(ControlFlow::Poll);
                    } else {
                        elwt.set_control_flow(control_flow_wait_until(next_redraw_at));
                    }
                }
                _ => {}
            }
            return Ok(());
        }

        let Some(current_window) = window.as_ref() else {
            return Ok(());
        };
        let Some(engine) = engine.as_mut() else {
            return Ok(());
        };

        if engine.is_quitting() {
            if !shutdown_logged {
                info!("Engine shutting down");
                shutdown_logged = true;
            }
            if let Some(bridge) = runtime_host_bridge.as_mut() {
                let snapshot = engine.runtime_host_status_snapshot();
                bridge.publish_runtime(&engine.ww3d, &snapshot);
            }
            elwt.exit();
            return Ok(());
        }

        match engine.process_platform_event(&event) {
            Ok(handled) => {
                if handled {
                    return Ok(());
                }
            }
            Err(error) => return Err(format!("Platform message handling failed: {error}")),
        }

        if engine.is_quit_requested() {
            if !engine.is_quitting() && !engine.is_state_change_pending(GameState::Exiting) {
                info!("Platform requested quit");
                engine.request_state_change(GameState::Exiting);
            }
            return Ok(());
        }

        match event {
            Event::WindowEvent {
                ref event,
                window_id,
            } if window_id == current_window.id() => {
                if let WindowEvent::ThemeChanged(theme) = event
                    && let Some(window) = current_window.as_winit()
                {
                    super::app_icon::apply(window, Some(*theme));
                }
                if !engine.input(event)? {
                    match event {
                        WindowEvent::CloseRequested => {
                            info!("Close requested by window");
                            engine.request_state_change(GameState::Exiting);
                        }
                        WindowEvent::Destroyed => {
                            info!("Window destroyed - forcing exit");
                            engine.request_state_change(GameState::Exiting);
                        }
                        WindowEvent::KeyboardInput {
                            event:
                                KeyEvent {
                                    state: ElementState::Pressed,
                                    logical_key: Key::Named(NamedKey::Escape),
                                    ..
                                },
                            ..
                        } => match engine.get_state() {
                            GameState::InGame => {
                                // C++ MSG_META_OPTIONS always ToggleQuitMenu.
                                info!("Escape pressed in InGame state - pausing");
                                engine.request_state_change(GameState::Paused);
                            }
                            GameState::Paused => {
                                info!("Escape pressed in Paused state - resuming");
                                engine.request_state_change(GameState::InGame);
                            }
                            GameState::Menu | GameState::Loading => {
                                // C++ shell Escape is WindowXlat / menu callbacks, never app-quit.
                            }
                            GameState::Victory | GameState::Defeat => {
                                info!("Escape pressed in endgame - returning to menu");
                                engine.request_state_change(GameState::Menu);
                            }
                            GameState::Exiting | GameState::Initializing => {}
                        },
                        WindowEvent::Resized(physical_size) => {
                            runtime_window_minimized |=
                                physical_size.width == 0 || physical_size.height == 0;
                            update_iconic_state_and_wake_audio(
                                current_window,
                                &mut runtime_window_minimized,
                                &mut engine.subsystem_manager,
                            );
                            if !runtime_window_minimized {
                                engine.resize(*physical_size);
                            }
                        }
                        WindowEvent::ScaleFactorChanged { .. } => {
                            // Keep UI/layout hit-testing in sync on HiDPI transitions (macOS).
                            update_iconic_state_and_wake_audio(
                                current_window,
                                &mut runtime_window_minimized,
                                &mut engine.subsystem_manager,
                            );
                            if !runtime_window_minimized {
                                engine.resize(current_window.inner_size());
                            }
                        }
                        WindowEvent::RedrawRequested => {
                            update_iconic_state_and_wake_audio(
                                current_window,
                                &mut runtime_window_minimized,
                                &mut engine.subsystem_manager,
                            );
                            let runtime_window_suspended = runtime_window_minimized;
                            if runtime_headless_mode {
                                // Keep the headless loop alive: hidden windows may stop
                                // delivering AboutToWait unless redraw is requested.
                                let now = Instant::now();
                                if now >= next_redraw_at {
                                    let present_due = now >= next_headless_present_at;
                                    drive_frame(
                                        engine,
                                        current_window,
                                        &mut runtime_host_bridge,
                                        present_due,
                                    )?;
                                    if present_due {
                                        next_headless_present_at =
                                            Instant::now() + HEADLESS_PRESENT_INTERVAL;
                                    }
                                    next_redraw_at = Instant::now() + HEADLESS_LOGIC_INTERVAL;
                                }
                                current_window.request_redraw();
                            } else if runtime_window_suspended {
                                if should_keep_logic_running_while_iconic(
                                    // Prefer presentation game_mode residual when installed.
                                    engine.presentation_or_live_game_mode(),
                                ) {
                                    drive_frame(
                                        engine,
                                        current_window,
                                        &mut runtime_host_bridge,
                                        false,
                                    )?;
                                }
                            } else {
                                let now = Instant::now();
                                if now >= next_redraw_at {
                                    let prev_time = Instant::now();
                                    drive_frame(
                                        engine,
                                        current_window,
                                        &mut runtime_host_bridge,
                                        true,
                                    )?;
                                    next_redraw_at = engine.window_deadline(prev_time);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            // Mouse buttons are delivered only by the matching WindowEvent above.
            // DeviceEvent is not window-targeted and can describe the same gesture;
            // dispatching both duplicates presses, releases, and gameplay orders.
            Event::AboutToWait => {
                let now = Instant::now();
                if now >= next_redraw_at {
                    #[cfg(gpui_menu_native)]
                    engine.tick_gpui_menu()?;
                    update_iconic_state_and_wake_audio(
                        current_window,
                        &mut runtime_window_minimized,
                        &mut engine.subsystem_manager,
                    );
                    let runtime_window_suspended = runtime_window_minimized;
                    if runtime_headless_mode {
                        // Split logic vs present: always advance sim at ~30 Hz; only pay for
                        // GPU/screenshot on HEADLESS_PRESENT_INTERVAL so construction/combat
                        // are not gated by mesh draw cost.
                        let present_due = now >= next_headless_present_at;
                        drive_frame(
                            engine,
                            current_window,
                            &mut runtime_host_bridge,
                            present_due,
                        )?;
                        if present_due {
                            next_headless_present_at = Instant::now() + HEADLESS_PRESENT_INTERVAL;
                        }
                        next_redraw_at = Instant::now() + HEADLESS_LOGIC_INTERVAL;
                        current_window.request_redraw();
                    } else if cmd_args.wants_smoke_test() {
                        drive_frame(engine, current_window, &mut runtime_host_bridge, false)?;
                        if engine.is_quitting() {
                            elwt.exit();
                            return Ok(());
                        }
                        next_redraw_at = now + STARTUP_POLL_INTERVAL;
                    } else if matches!(
                        engine.startup_load_state,
                        super::StartupLoadState::InProgress { .. }
                    ) {
                        // macOS often stops delivering AboutToWait after
                        // WM_KILLFOCUS; keep polling the startup worker so
                        // gpui/bench hosts leave Loading assets.
                        drive_frame(engine, current_window, &mut runtime_host_bridge, false)?;
                        next_redraw_at = now + STARTUP_POLL_INTERVAL;
                        current_window.request_redraw();
                    } else if runtime_window_suspended {
                        if should_keep_logic_running_while_iconic(
                            // Prefer presentation game_mode residual when installed.
                            engine.presentation_or_live_game_mode(),
                        ) {
                            drive_frame(engine, current_window, &mut runtime_host_bridge, false)?;
                        }
                        next_redraw_at = now + MINIMIZED_POLL_INTERVAL;
                    } else {
                        // C++ WinMain pumps GameEngine::update every wait, not
                        // only when macOS delivers RedrawRequested. Waiting on
                        // request_redraw alone froze status.txt after first Menu.
                        // C++ GameEngine::execute (GameEngine.cpp:856-866):
                        // (now - prevTime) includes the just-finished update()+draw.
                        let prev_time = Instant::now();
                        drive_frame(engine, current_window, &mut runtime_host_bridge, true)?;
                        current_window.request_redraw();
                        next_redraw_at = engine.window_deadline(prev_time);
                    }
                }
                // gpui/bench hosts must keep Poll after Menu: macOS WaitUntil
                // stops waking AboutToWait once the window loses focus, which
                // freezes status.txt at Loading and blocks open_skirmish_menu.
                #[cfg(gpui_menu_native)]
                let gpui_menu_open = engine.gpui_menu.as_ref().is_some_and(|menu| menu.is_open());
                #[cfg(not(gpui_menu_native))]
                let gpui_menu_open = false;
                if matches!(
                    engine.startup_load_state,
                    super::StartupLoadState::InProgress { .. }
                ) || runtime_host_bridge.is_some()
                    || gpui_menu_open
                    || (engine.live_present_interval().is_none()
                        && !runtime_headless_mode
                        && !cmd_args.wants_smoke_test()
                        && !runtime_window_minimized)
                {
                    elwt.set_control_flow(ControlFlow::Poll);
                } else {
                    elwt.set_control_flow(control_flow_wait_until(next_redraw_at));
                }
            }
            Event::LoopExiting => {}
            _ => {}
        }
        Ok(())
        };
        event_callback()
        };
        // Release all callback and native-window owner loans before teardown.
        if exiting {
            application.shutdown();
        }
        if let Err(error) = callback_result {
            if callback_failure.get().is_none() {
                error!("Event operation failed: {error}");
                let _ = callback_failure.set(error);
            }
            elwt.exit();
        }
    };
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        let services = _main_services_scope.services().clone();
        let mut handler = handler;
        #[allow(deprecated)]
        event_loop.spawn(move |event, target| {
            crate::main_services::with_main_services(&services, || handler(event, target));
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        #[allow(deprecated)]
        event_loop.run(handler)?;
        if let Some(error) = failure.get() {
            return Err(anyhow::Error::msg(error.clone()));
        }
        info!("C&C Game ended successfully");
    }
    Ok(())
}

/// Map HUD structure cameo labels to ThingTemplate residual names.
pub(super) fn resolve_ui_structure_template_name(name: &str) -> String {
    let n = name.trim();
    if n.is_empty() {
        return String::new();
    }
    // Already a template-style name.
    if n.contains("America") || n.contains("China") || n.contains("GLA") || n.contains('_') {
        return n.to_string();
    }
    let key = n.to_ascii_lowercase();
    match key.as_str() {
        "power plant" | "powerplant" => "AmericaPowerPlant".into(),
        "barracks" => "AmericaBarracks".into(),
        "supply center" | "supplycenter" => "AmericaSupplyCenter".into(),
        "war factory" | "warfactory" => "AmericaWarFactory".into(),
        "airfield" => "AmericaAirfield".into(),
        "command center" | "commandcenter" => "AmericaCommandCenter".into(),
        "patriot battery" | "patriot" => "AmericaPatriotBattery".into(),
        "strategy center" => "AmericaStrategyCenter".into(),
        "detention camp" => "AmericaDetentionCamp".into(),
        "particle cannon" => "AmericaParticleCannonUplink".into(),
        _ => {
            // Fallback: strip spaces residual.
            let compact: String = n.chars().filter(|c| !c.is_whitespace()).collect();
            format!("America{compact}")
        }
    }
}

/// C++ `GameEngine::execute` wait (`GameEngine.cpp:856-866`):
/// `(now - prevTime)` includes the just-finished `update()`+draw.
/// Phase timings of one host frame's update half.
pub(super) struct HostFrameUpdate {
    pub(super) frame_started: Instant,
    pub(super) ww3d_elapsed: Duration,
    pub(super) update_elapsed: Duration,
}

impl CnCGameEngine {
    /// The update half of one C++ `GameEngine::execute` iteration
    /// (GameEngine.cpp:732-752, 856-866): WW3D clock, radar, audio, then the
    /// client/logic update. Shared by the windowed run loop and every engine
    /// of a multi-instance host so both drive the same frame order.
    /// `before_logic` runs after the radar/audio update with the frame timing,
    /// before the logic update (integration telemetry hook).
    pub(super) fn async_full_tick_eligible(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            super::sim_worker::sim_thread_requested()
                && self.current_state == GameState::InGame
                && !self.game_paused
                && self
                    .last_tick_meta
                    .as_ref()
                    .is_some_and(|m| m.epoch == self.host_direct_visual_world_epoch && m.draw_view.is_some())
                && !self.last_presentation_frame.as_ref().is_none_or(|p| p.fow_shell_bypass)
                && self.replay_seek_target.is_none()
                && self.golden_capture.is_none()
                && self.live_multiplayer.is_none()
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }

    pub(super) fn drive_frame_update(
        &mut self,
        last_drive_frame_start: &mut Option<Instant>,
        before_logic: &mut dyn FnMut(
            &mut CnCGameEngine,
            &FrameTiming,
        ) -> std::result::Result<(), String>,
    ) -> std::result::Result<HostFrameUpdate, String> {
        let frame_started = Instant::now();
        // Full decoupled 30 Hz mode: poll `SimWorker` without blocking so Main
        // keeps rendering interpolated 60–120 Hz frames while the tick executes.
        #[cfg(feature = "game_client")]
        if self.sim_worker_owns_scene {
            let _ = self.poll_sim_worker_tick()?;
            if self.sim_worker_owns_scene {
                // Worker is still running the 30 Hz tick — do not touch placeholder
                // `self.game_logic`; let Main render the next interpolated frame immediately.
                return Ok(HostFrameUpdate {
                    frame_started,
                    ww3d_elapsed: Duration::ZERO,
                    update_elapsed: frame_started.elapsed(),
                });
            }
            // A full async tick just landed! Replay recorded effects, apply the
            // published snapshot + lossless audio FIFO, and tick client shell
            // residuals; Main will recollect `render_items` on this frame's render.
            let visual_dt = last_drive_frame_start
                .map(|prev| frame_started.duration_since(prev).as_secs_f32().clamp(0.0, 0.1))
                .unwrap_or(generals_sim::time::LOGIC_FRAME_TIMESTEP);
            *last_drive_frame_start = Some(frame_started);
            let update_started = Instant::now();
            self.host_update_the_radar();
            self.host_update_the_audio();
            if let Some(batch) = self.pending_recorded_effects.take() {
                self.replay_recorded_effects(batch);
            }
            let _ = self.apply_pending_sim_worker_tick()?;
            self.render_limit
                .begin_camera_tick(self.game_logic.session_view.camera.camera_position);
            self.host_tick_game_client_presentation_shell();
            if !matches!(
                self.current_state,
                GameState::Menu | GameState::Loading | GameState::Exiting
            ) {
                let dt = generals_sim::time::LOGIC_FRAME_TIMESTEP;
                self.host_apply_ingame_hud_from_presentation(dt);
                self.host_tick_post_presentation_client_residuals(visual_dt, dt);
                self.host_broadcast_match_outcome_residuals();
                self.tick_autosave();
            }
            self.complete_native_display_step()?;
            return Ok(HostFrameUpdate {
                frame_started,
                ww3d_elapsed: Duration::ZERO,
                update_elapsed: update_started.elapsed(),
            });
        }
        // Prevent fast `<33ms` ticks from falling back to a synchronous
        // `GameLogic` tick on Main while full decoupled mode is eligible.
        #[cfg(feature = "game_client")]
        if self.async_full_tick_eligible()
            && !self.sim_worker_owns_scene
            && !self.sim_worker.as_ref().is_some_and(|w| w.is_in_flight())
        {
            if self.needs_scene_recollect
                || (self.fixed_logic_step.is_none() && !self.sim_tick_due(frame_started))
            {
                return Ok(HostFrameUpdate {
                    frame_started,
                    ww3d_elapsed: Duration::ZERO,
                    update_elapsed: frame_started.elapsed(),
                });
            }
            let dt = self
                .fixed_logic_step
                .map_or(generals_sim::time::LOGIC_FRAME_TIMESTEP, |s| s.as_secs_f32());
            self.issue_ready_orders();
            self.issue_repeat_training();
            self.submit_sim_worker_tick_and_publish(dt, None, true)?;
            return Ok(HostFrameUpdate {
                frame_started,
                ww3d_elapsed: Duration::ZERO,
                update_elapsed: frame_started.elapsed(),
            });
        }
        // Recover `GameLogic` from `SimWorker` without fencing Metal submit,
        // so the upcoming `GameLogic` tick overlaps the in-flight submission.
        let _ = self.recover_sim_worker_logic()?;
        // Frame-start captured ONCE per drive_frame, before any work: the
        // logic dt must span the full previous frame, the way C++
        // GameEngine::execute measures one whole update()+draw iteration
        // per clock stamp (GameEngine.cpp:856-866).
        let mut ww3d_elapsed = Duration::ZERO;
        let frame_timing = if matches!(
            self.get_state(),
            GameState::Loading | GameState::Menu | GameState::InGame | GameState::Paused
        ) {
            let ww3d_started = Instant::now();
            if matches!(self.get_state(), GameState::Menu) {
                log::trace!("drive_frame: pre ww3d_engine::update Menu");
            }
            // One guard for update + timing: a `lock()` temporary in the
            // match scrutinee lives for the whole match, so locking again
            // inside an arm self-deadlocks the non-reentrant mutex.
            let timing = {
                let mut ww3d = self.ww3d.lock();
                ww3d.update().map(|()| ww3d.timing())
            };
            let timing = match timing {
                Ok(timing) => Some(timing),
                Err(err) => {
                    error!("WW3D engine update failed: {err:?}");
                    None
                }
            };
            ww3d_elapsed = ww3d_started.elapsed();
            timing
        } else {
            None
        };

        // DT-CHAIN GUARD: timing.delta_time must equal the elapsed since
        // the PREVIOUS drive_frame that fed the logic chain — the FULL
        // previous frame (WW3D update + logic batch + render), matching
        // the single C++ frame clock (GameEngine.cpp:774-884). Correct
        // rather than trust, so a re-introduced second clock stamp
        // (begin_render re-stamp) cannot re-halve sim speed to its
        // measured ~16-17 fps equilibrium (1.6-2 logic steps per
        // 98-190 ms frame). Post-fix this never fires; the ww3d clock
        // stamp and this anchor differ only by microseconds.
        let fixed_logic_step = self.fixed_logic_step;
        let frame_timing = frame_timing.map(|mut timing| {
            if let Some(step) = fixed_logic_step {
                timing.delta_time = step;
                return timing;
            }
            if let Some(prev_start) = *last_drive_frame_start {
                let true_elapsed = frame_started.duration_since(prev_start);
                if self.render_limit.paced() {
                    // WW3D may stamp multiple interpolated draws per tick.
                    // Client timing spans updates, never just the last draw.
                    timing.delta_time = true_elapsed;
                } else if timing.delta_time.abs_diff(true_elapsed) > Duration::from_millis(2) {
                    warn!(
                        "WW3D timing dt {:?} diverged from full-frame elapsed {:?}; using full-frame elapsed",
                        timing.delta_time, true_elapsed
                    );
                    timing.delta_time = true_elapsed;
                }
            }
            timing
        });
        // Only timed frames advance the anchor: logic-less states use
        // update_with_frame_clock()'s own internal clock, and timing
        // deltas keep spanning update-to-update across them.
        if frame_timing.is_some() {
            *last_drive_frame_start = Some(frame_started);
        }

        let update_started = Instant::now();
        // Admit the app's presentation control into this specific session.
        #[cfg(feature = "game_client")]
        let client_quiet = self
            .game_client
            .in_game_ui_subsystem()
            .expect("receiving InGameUI initialized")
            .is_client_quiet();
        #[cfg(not(feature = "game_client"))]
        let client_quiet = false;
        self.host_game_logic_mut()
            .set_radar_client_quiet(client_quiet);
        // C++ GameEngine::update (GameEngine.cpp:732-752):
        // VERIFY_CRC → TheRadar->UPDATE() → TheAudio->UPDATE() →
        // TheGameClient->UPDATE() → propagateMessages → … →
        // TheGameLogic->UPDATE().
        self.host_update_the_radar();
        self.host_update_the_audio();
        if let Some(timing) = frame_timing {
            before_logic(self, &timing)?;
            self.update_with_timing(&timing)?;
        } else {
            self.update_with_frame_clock()?;
        }

        // Launch asynchronous snapshot/audio/meta/material publication after
        // all synchronous post-presentation residuals have finished touching
        // `GameLogic`, so the entire publish overlaps `render()` on Main.
        if super::sim_worker::sim_thread_requested()
            && !self.async_full_tick_eligible()
            && self.current_state == GameState::InGame
            && self.last_presentation_frame.is_some()
            && self.replay_seek_target.is_none()
            && self.golden_capture.is_none()
            && !self.sim_worker.as_ref().is_some_and(|w| w.is_in_flight())
        {
            self.submit_sim_worker_publish(true)?;
        }

        let update_elapsed = update_started.elapsed();
        Ok(HostFrameUpdate {
            frame_started,
            ww3d_elapsed,
            update_elapsed,
        })
    }
}

fn control_flow_wait_until(deadline: Instant) -> ControlFlow {
    ControlFlow::WaitUntil(deadline)
}

/// Effective period is `max(work, limit)`, not `work+limit`.
fn execute_wait_deadline(prev_time: Instant, interval: Option<Duration>) -> Instant {
    match interval {
        Some(limit) => prev_time + limit,
        None => Instant::now(),
    }
}

/// The original execute and draw waits apply in the legacy rate range.
/// A higher requested rate controls submission only; logic has its own clock.
fn windowed_present_interval(max_fps: i32) -> Option<Duration> {
    if max_fps <= 0 {
        return None;
    }
    if max_fps as u32 > DEFAULT_MAX_FPS {
        return Some(Duration::from_secs_f64(1.0 / f64::from(max_fps)));
    }
    let exec_ms = (1000.0 / max_fps as f32 - 1.0).max(0.0);
    let draw_ms = (W3D_DRAW_MIN_TIME_MS as f32 - 1.0).max(0.0);
    Some(Duration::from_millis(exec_ms.max(draw_ms).round() as u64))
}

/// Map leftover/host `ObjectShroudStatus` onto Common radar discriminants.
fn host_object_shroud_to_radar(
    status: generals_sim::object::ObjectShroudStatus,
) -> game_engine::common::game_common::ObjectShroudStatus {
    use game_engine::common::game_common::ObjectShroudStatus as RadarShroud;
    use generals_sim::object::ObjectShroudStatus as HostShroud;
    match status {
        HostShroud::Invalid => RadarShroud::Invalid,
        HostShroud::Clear => RadarShroud::Clear,
        HostShroud::PartialClear => RadarShroud::PartialClear,
        HostShroud::Fogged => RadarShroud::Fogged,
        HostShroud::Shrouded => RadarShroud::Shrouded,
        HostShroud::InvalidButPreviousValid => RadarShroud::InvalidButPreviousValid,
    }
}

impl CnCGameEngine {
    /// C++ `GameEngine::update` (`GameEngine.cpp:732`) `TheRadar->UPDATE()`.
    pub(super) fn host_update_the_radar(&mut self) {
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            admit_radar_presentations(&mut self.game_logic, ui.take_radar_acknowledgments());
        }
        // C++ W3DRadar::refreshTerrain after WorldHeightMap tiles arrive.
        // Source tiles may hydrate after newMap's first black band admit.
        #[cfg(feature = "game_client")]
        {
            let colors_gen = self.render_pipeline.radar_terrain_colors_generation();
            if colors_gen != self.render_pipeline.radar_terrain_colors_admitted_generation {
                let colors = self
                    .render_pipeline
                    .frozen_radar_terrain_colors(self.game_logic.radar());
                if colors.iter().any(Option::is_some)
                    && self.game_logic.admit_radar_terrain_colors(
                        colors,
                        self.game_logic.radar_water_color(),
                    )
                {
                    self.render_pipeline.radar_terrain_colors_admitted_generation = colors_gen;
                }
            }
        }
        let frame = self.game_logic.frame;
        if self.game_logic.radar_mut().update_owned(frame) {
            self.game_logic.host_radar_refresh_terrain();
        }
        let local_id = self
            .presentation_or_boot_local_player_id()
            .unwrap_or(self.current_player_id);
        let player = self.game_logic.get_player(local_id);
        let local_player_active = player.map(|p| p.is_alive && !p.is_observer).unwrap_or(true);
        let local_has_radar = player.map(|p| p.has_radar()).unwrap_or(false);
        let radar_forced = self.game_logic.radar_forced();
        let shroud_handle = self.game_logic.world_services.shroud().clone();
        let radar = self.game_logic.radar_mut();
        radar.set_local_player_active(local_player_active);
        radar.set_local_has_radar(local_has_radar);
        radar.force_on(radar_forced);
        if let Ok(mut shroud) = shroud_handle.lock() {
            shroud.refresh_radar_shroud_for_player_into(local_id, frame, radar);
            radar.apply_object_shrouds(|object_id| {
                shroud
                    .get_host_object_shroud_status(local_id, object_id)
                    .map(host_object_shroud_to_radar)
            });
        }
        #[cfg(feature = "game_client")]
        {
            // C++ W3DRadar::drawEvents admits its once-only chirp on the first
            // visible radar draw. The GUI admits sound once and returns checked
            // event identities; it cannot mutate the session's event ring.
            if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
                ui.set_radar_presentation(std::sync::Arc::new(radar.presentation()));
            }
        }
    }

    /// C++ `TheScriptEngine->isTimeFast()` analog: visual speed at/above logic Hz.
    pub(super) fn script_time_fast(&self) -> bool {
        self.presentation_or_boot_visual_speed() >= 30.0
    }

    /// Consume the completed display decision; never advance a second clock
    /// or multiplier counter while scheduling the optional GPU attempt.
    /// Declare whether the next `drive_frame_update` result will be rendered.
    /// A runner that renders less often than it updates (headless grid) sets
    /// `true` for the frames it will not draw so their presentation build is
    /// skipped; see [`PresentationDefer`].
    pub(super) fn set_next_frame_unseen(&mut self, unseen: bool) {
        self.presentation_defer.next_frame_unseen = unseen;
    }

    pub(super) fn should_present_w3d_frame(&self) -> bool {
        self.native_display.should_present()
    }

    pub(super) fn begin_window_frame(&mut self, now: Instant, visible: bool) -> bool {
        let cadence = visible.then(|| self.window_tick_period()).flatten()
            .map(|period| (self.host_direct_visual_world_epoch, period));
        let tick = self.render_limit.begin(now, cadence);
        if tick && !self.sim_worker_owns_scene {
            self.render_limit.begin_camera_tick(self.game_logic.session_view.camera.camera_position);
        }
        tick
    }

    pub(super) fn window_deadline(&self, started: Instant) -> Instant {
        self.render_limit.wake().unwrap_or_else(|| {
            execute_wait_deadline(started, self.live_present_interval())
        })
    }

    // A render-only wake reuses the completed presentation. It never runs
    // the command phase, client update, audio, radar or script clock again.
    pub(super) fn window_tick_period(&self) -> Option<Duration> {
        #[cfg(gpui_menu_native)]
        if self.modern_camera_enabled() && !self.runtime_host_headless && self.fixed_logic_step.is_none()
            && self.golden_capture.is_none() && !self.game_paused && self.get_state()==GameState::InGame
            && self.live_multiplayer.is_none() && self.presentation_or_boot_visual_speed() <= 1.0
        {
            if self.presentation_or_boot_in_replay_game() {
                return if self.replay_seek_target.is_some() || self.replay_fast_forward {None} else {Some(HEADLESS_LOGIC_INTERVAL)};
            }
            let speed = self.modern_setting("ModernSpeed",100);
            if speed != 100 && matches!(self.presentation_or_live_game_mode(),GameMode::Skirmish|GameMode::SinglePlayer){
                return Some(HEADLESS_LOGIC_INTERVAL.mul_f64(100. / speed as f64));
            }
        }
        if self.runtime_host_headless || self.fixed_logic_step.is_some()
            || self.golden_capture.is_some() || self.game_paused
            || self.presentation_or_boot_in_replay_game()
            || self.presentation_or_boot_visual_speed() > 1.0
        {
            return None;
        }
        if self.get_state() != GameState::InGame {
            return shell_motion_period(
                self.get_state(),
                self.last_presentation_frame.as_ref().map(|frame| frame.game_mode),
            );
        }
        match self.presentation_or_live_game_mode() {
            GameMode::Skirmish => self.fps_limiter.skirmish_interval(),
            GameMode::SinglePlayer if !self.fps_limiter.enabled()
                || self.fps_limiter.rate() == self.fps_limiter.configured_rate()
                || self.fps_limiter.rate() == 30 => Some(HEADLESS_LOGIC_INTERVAL),
            _ => None,
        }
    }

    /// Windowed submission rate from the receiving engine's FPS policy.
    /// `None` = unlocked (m_useFpsLimit false) or time-fast / TiVO replay.
    pub(super) fn live_present_interval(&self) -> Option<Duration> {
        let visual_speed = self.presentation_or_boot_visual_speed();
        let max_fps = Self::effective_fps_limit_for_frame(
            self.fps_limiter.enabled(),
            self.fps_limiter.rate(),
            visual_speed,
            self.script_time_fast(),
            self.replay_fast_forward,
            self.presentation_or_boot_in_replay_game(),
        )?;
        windowed_present_interval(max_fps)
    }

    /// C++ `W3DDisplay::updateAverageFPS` + `findDynamicLODLevel` / force VERY_HIGH.
    pub(super) fn apply_live_draw_dynamic_lod(&mut self) {
        let average = self.average_fps_tracker.note_frame();
        self.game_logic.apply_draw_dynamic_lod(average);
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_MAX_FPS, FRAME_INTERVAL, HEADLESS_LOGIC_INTERVAL, execute_wait_deadline};
    use std::time::{Duration, Instant};

    #[test]
    fn shell_motion_blends_between_ticks_only_for_a_live_menu_world() {
        use super::{GameMode, GameState, shell_motion_period};
        use super::super::render_limit::RenderLimit;

        let period = shell_motion_period(GameState::Menu, Some(GameMode::Shell)).unwrap();
        assert_eq!(period, HEADLESS_LOGIC_INTERVAL);
        assert_eq!(shell_motion_period(GameState::Menu, None), None);
        assert_eq!(shell_motion_period(GameState::Menu, Some(GameMode::Skirmish)), None);
        assert_eq!(shell_motion_period(GameState::Loading, Some(GameMode::Shell)), None);

        let settings = tempfile::tempdir().unwrap();
        let mut limit = RenderLimit::load(settings.path());
        let start = Instant::now();
        let cadence = Some((5, period));
        assert!(limit.begin(start, cadence) && limit.due(start));
        let between = start + period / 2;
        assert!(!limit.begin(between, cadence));
        assert!(limit.due(between));
        assert!((limit.alpha().unwrap() - 0.5).abs() < 0.001);
        assert!(limit.begin(start + period, cadence));
    }

    #[test]
    fn owned_visual_clock_preserves_freeze_and_frame_cadence() {
        use super::super::display_clock::DisplayInputs;
        let mut owner = super::super::native_display::NativeDisplayState::new();
        let inputs = DisplayInputs {
            client_frame: 0,
            frozen: false,
            time_fast: false,
            multiplier: 1,
            device_ready: true,
            tivo_replay: false,
            replay_frame: 0,
        };
        assert_eq!(owner.admit(inputs).sync_time_ms, 33);
        assert_eq!(owner.admit(inputs).frame_time_ms, 0);
        owner.reset_world(2);
        assert_eq!(
            owner
                .admit(DisplayInputs {
                    client_frame: 1,
                    ..inputs
                })
                .sync_time_ms,
            66
        );
    }

    #[test]
    fn owned_visual_clock_preserves_multiplier_counter_and_isolation() {
        use super::super::display_clock::DisplayInputs;
        let mut first = super::super::native_display::NativeDisplayState::new();
        let mut peer = super::super::native_display::NativeDisplayState::new();
        let input = |client_frame| DisplayInputs {
            client_frame,
            frozen: false,
            time_fast: false,
            multiplier: 4,
            device_ready: true,
            tivo_replay: false,
            replay_frame: client_frame,
        };
        let draws: Vec<_> = (0..7)
            .map(|frame| first.admit(input(frame)).draw_gpu)
            .collect();
        assert_eq!(draws, [true, false, false, true, false, false, true]);
        assert!(peer.admit(input(0)).draw_gpu);
        let before = first.should_present();
        assert_eq!(first.should_present(), before, "GPU query is inert");
    }

    #[test]
    fn owned_fps_history_keeps_instances_independent_and_rejects_spikes() {
        let start = Instant::now();
        let mut first = super::AverageFpsTracker::new();
        let mut second = super::AverageFpsTracker::new();
        assert_eq!(first.note_frame_at(start), 30.0);
        assert_eq!(
            first.note_frame_at(start + Duration::from_millis(100)),
            20.0
        );
        assert_eq!(second.note_frame_at(start + Duration::from_secs(1)), 30.0);
        // The C++ cutoff discards a stalled frame but advances the timestamp.
        assert_eq!(first.note_frame_at(start + Duration::from_secs(1)), 20.0);
        let fps = first.note_frame_at(start + Duration::from_millis(1_100));
        assert!((fps - 50.0 / 3.0).abs() < 0.001);
        assert_eq!(second.samples, 1);
        assert_eq!(second.offset, 1);
    }

    #[test]
    fn owned_fps_history_wraps_at_thirty_samples() {
        let start = Instant::now();
        let mut tracker = super::AverageFpsTracker::new();
        tracker.note_frame_at(start);
        for frame in 1..=60 {
            tracker.note_frame_at(start + Duration::from_millis(frame * 100));
        }
        assert_eq!(tracker.samples, 30);
        assert_eq!(tracker.average, 10.0);
        assert_eq!(tracker.offset, 1);
    }

    #[test]
    fn startup_focus_retains_latest_owner_event_until_engine_install() {
        use super::StartupWindowFocus;
        use crate::platform::{WindowMessageProcessor, create_platform_message_handler};
        use winit::{
            event::{Event, WindowEvent},
            window::WindowId,
        };

        let owner = WindowId::from(11);
        let other = WindowId::from(22);
        for events in [
            vec![],
            vec![true],
            vec![false],
            vec![true, false],
            vec![false, true],
        ] {
            let mut pending = StartupWindowFocus::new(owner);
            let mut other_pending = StartupWindowFocus::new(other);
            let mut processor = WindowMessageProcessor::new(create_platform_message_handler());
            for &focused in &events {
                let event = Event::WindowEvent {
                    window_id: owner,
                    event: WindowEvent::Focused(focused),
                };
                pending.observe(&event);
                other_pending.observe(&event);
                assert!(
                    !processor.is_active(),
                    "engine has not received boot state yet"
                );
            }
            pending.observe(&Event::AboutToWait);
            pending.observe(&Event::WindowEvent {
                window_id: other,
                event: WindowEvent::Focused(true),
            });
            assert!(other_pending.take_event().is_none());
            if let Some(event) = pending.take_event() {
                processor.process_event(&event).unwrap();
            }
            assert_eq!(
                processor.is_active(),
                events.last().copied().unwrap_or(false)
            );
            assert!(
                pending.take_event().is_none(),
                "transfer once, before first frame"
            );
        }
    }

    #[test]
    fn windowed_present_cap_is_cpp_default_max_fps_45() {
        // C++ GameEngine.h:13 `#define DEFAULT_MAX_FPS 45`
        // C++ GameEngine.cpp:271 `m_maxFPS = DEFAULT_MAX_FPS`
        // C++ GameEngine.cpp:856-857 execute present cap:
        //   `DWORD limit = (1000.0f/m_maxFPS)-1`
        // Original execute interval alone is 1/45 s; logic stays 30 Hz.
        assert_eq!(DEFAULT_MAX_FPS, 45);
        assert_eq!(FRAME_INTERVAL, Duration::from_micros(1_000_000 / 45));
        assert_ne!(
            FRAME_INTERVAL,
            Duration::from_micros(1_000_000 / 60),
            "pre-fix 60 Hz windowed present cap must not remain"
        );
        assert_eq!(
            HEADLESS_LOGIC_INTERVAL,
            Duration::from_nanos(33_333_333),
            "headless 30 Hz logic interval must stay 30 logic frames/sec"
        );
    }

    #[test]
    fn higher_present_rates_fit_between_unchanged_logic_ticks() {
        use super::windowed_present_interval;

        assert_eq!(windowed_present_interval(0), None);
        assert_eq!(windowed_present_interval(30), Some(Duration::from_millis(32)));
        assert_eq!(windowed_present_interval(45), Some(Duration::from_millis(29)));
        for rate in [120, 240] {
            let interval = windowed_present_interval(rate).unwrap();
            assert_eq!(interval, Duration::from_secs_f64(1.0 / f64::from(rate)));
            assert!(interval < HEADLESS_LOGIC_INTERVAL);
        }
    }

    #[test]
    fn execute_wait_deadline_includes_work_like_cpp_prev_time() {
        // C++ GameEngine.cpp:856-866: deadline is prevTime+limit, not now+limit.
        let prev = Instant::now();
        let limit = Duration::from_millis(29);
        let deadline = execute_wait_deadline(prev, Some(limit));
        assert_eq!(deadline, prev + limit);
        let unlocked = execute_wait_deadline(prev, None);
        assert!(unlocked >= prev);
    }
}

/// Admit presentation receipts before advancing radar or taking a save.
/// Identity checks reject another session and overwritten event slots.
pub(super) fn admit_radar_presentations(
    logic: &mut GameLogic,
    receipts: impl IntoIterator<Item = (std::sync::Arc<()>, Vec<(usize, std::sync::Arc<()>)>)>,
) {
    for (identity, events) in receipts {
        logic
            .radar_mut()
            .acknowledge_presented_events(&identity, &events);
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "radar_presentation_save_tests.rs"]
mod radar_presentation_save_tests;
