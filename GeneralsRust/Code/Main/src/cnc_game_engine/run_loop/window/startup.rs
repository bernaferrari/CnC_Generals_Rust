//! Create the native window on resume and boot the engine on the first usable extent.
use super::*;
use crate::assets::archive::ArchiveImage;
use crate::cnc_game_engine::boot::{BootStageTimer, EngineBoot};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

pub(super) struct Launch {
    pub(super) attributes: WindowAttributes,
    pub(super) args: Arc<CommandLineArgs>,
    pub(super) images: Vec<ArchiveImage>,
    pub(super) entered_at: Instant,
}
type InitFuture = Pin<Box<dyn Future<Output = Result<(CnCGameEngine, ApplicationServices)>>>>;

pub(super) struct Startup {
    init: InitFuture,
    pub(super) window: Arc<HostWindow>,
    focus: StartupWindowFocus,
    started: Option<Instant>,
    last_log: Option<Instant>,
    #[cfg(gpui_menu_native)]
    gpui_menu: bool,
}

impl Launch {
    pub(super) fn resume(
        &mut self,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<Startup, String> {
        let attributes = std::mem::take(&mut self.attributes);
        info!(
            "bootstage runloop.event_loop_resume reached in {:.2}ms",
            self.entered_at.elapsed().as_secs_f64() * 1000.0
        );
        #[cfg(not(target_arch = "wasm32"))]
        let attributes = centered(target, attributes, host.headless);
        let timer = BootStageTimer::start("runloop.window_create");
        let window = target
            .create_window(attributes)
            .map_err(|err| format!("Failed to create window: {err}"))?;
        app_icon::apply(&window, window.theme());
        let window = HostWindow::from_winit(Arc::new(window));
        timer.finish();
        let size = window.inner_size();
        info!(
            "Window created: {}x{} ({})",
            size.width,
            size.height,
            if window.fullscreen().is_some() {
                "Fullscreen"
            } else {
                "Windowed"
            }
        );
        let visible = apply_runtime_host_window_visibility(&window, host.headless);
        if !host.headless && !visible {
            warn!(
                "Windowed set_visible(true) but winit is_visible={:?}",
                window.is_visible()
            );
        }
        if let Some(bridge) = &mut host.bridge {
            bridge.publish_booting_from_winit_query(host.headless, window.is_visible());
        }
        window.request_redraw();
        Ok(Startup {
            #[cfg(gpui_menu_native)]
            gpui_menu: !host.headless
                && self
                    .args
                    .get_option_value("menu_backend")
                    .is_some_and(|s| s == "gpui"),
            focus: StartupWindowFocus::new(window.id()),
            init: Box::pin(initialize(
                window.clone(),
                self.args.clone(),
                std::mem::take(&mut self.images),
            )),
            window,
            started: None,
            last_log: None,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn centered(
    target: &ActiveEventLoop,
    mut attributes: WindowAttributes,
    headless: bool,
) -> WindowAttributes {
    if !headless
        && attributes.position.is_none()
        && let Some(inner_size) = attributes.inner_size
    {
        let monitor = target.primary_monitor();
        let startup_position = match inner_size {
            winit::dpi::Size::Logical(size) => crate::win_main::centered_startup_position(
                monitor.as_ref(),
                size.width.max(0.0).round() as u32,
                size.height.max(0.0).round() as u32,
            ),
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
    attributes
}

async fn initialize(
    window: Arc<HostWindow>,
    args: Arc<CommandLineArgs>,
    images: Vec<ArchiveImage>,
) -> Result<(CnCGameEngine, ApplicationServices)> {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::HasWindowHandle;
        if let Ok(handle) = window.window_handle() {
            if let raw_window_handle::RawWindowHandle::Win32(win) = handle.as_raw() {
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
    info!("Install_Final splash omitted: no GDI surface before engine init");

    window.set_title("Command & Conquer Generals Zero Hour - Initializing");
    let boot = EngineBoot::application(window, args, images);
    let timer = BootStageTimer::start("runloop.startup_future_total");
    let session = boot.start().await?;
    timer.finish();
    Ok(session)
}

impl Startup {
    pub(super) fn observe(&mut self, event: &Event<()>, target: &ActiveEventLoop) {
        self.focus.observe(event);
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            window_id,
        } = event
            && *window_id == self.window.id()
        {
            info!("Close requested before engine startup completed");
            target.exit();
        }
    }

    pub(super) fn poll(&mut self, host: &mut WindowHost) -> Result<Option<LiveWindow>, String> {
        // ResizeObserver supplies the first usable browser canvas extent.
        #[cfg(target_arch = "wasm32")]
        if self.started.is_none() {
            let size = self.window.inner_size();
            if size.width == 0 || size.height == 0 {
                return Ok(None);
            }
        }
        let started = *self.started.get_or_insert_with(Instant::now);
        // AboutToWait polls on the host clock. No allocation or wake registration is needed.
        let mut cx = Context::from_waker(Waker::noop());
        let Poll::Ready(result) = self.init.as_mut().poll(&mut cx) else {
            if self.last_log.unwrap_or(started).elapsed() >= Duration::from_millis(500) {
                info!(
                    "Engine bootstrap still in progress ({:.2}s elapsed)",
                    started.elapsed().as_secs_f32()
                );
                self.last_log = Some(Instant::now());
            }
            return Ok(None);
        };
        let (engine, services) =
            result.map_err(|err| format!("Failed to initialize C&C game engine: {err}"))?;
        let mut live = LiveWindow {
            engine: Box::new(engine),
            _services: services,
            window: self.window.clone(),
            frames: WindowFrames::new(),
            minimized: false,
        };
        live.show(host.headless);
        #[cfg(gpui_menu_native)]
        if self.gpui_menu {
            live.engine.application.gpui_menu =
                Some(crate::cnc_game_engine::gpui_menu_host::GpuiMenuHost::new(
                    live._services.user_data_root(),
                ));
        }
        if let Some(event) = self.focus.take_event() {
            live.engine
                .process_platform_event(&event)
                .map_err(|err| format!("Failed to apply startup window focus: {err}"))?;
        }
        host.publish(&mut live.engine);
        #[cfg(not(target_arch = "wasm32"))]
        live.drain_startup();
        Ok(Some(live))
    }
}

impl LiveWindow {
    fn show(&self, headless: bool) {
        info!("C&C Game engine initialized successfully!");
        self.window.set_visible(!headless);
        if !headless {
            self.window.focus_window();
            #[cfg(not(target_arch = "wasm32"))]
            apply_runtime_host_window_placement(&self.window);
            if !apply_runtime_host_window_visibility(&self.window, false) {
                warn!(
                    "Windowed engine init complete but winit is_visible={:?}",
                    self.window.is_visible()
                );
            }
        }
        self.window.request_redraw();
    }

    // After focus loss macOS may stop waking AboutToWait, leaving startup
    // messages unread. Drain the worker here while the host is still awake.
    #[cfg(not(target_arch = "wasm32"))]
    fn drain_startup(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(180);
        while self.loading() && Instant::now() < deadline {
            if let Err(err) = self.engine.update_startup_loading() {
                warn!("startup load drain failed during engine install: {err}");
                break;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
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
            && *window_id == self.window_id
        {
            self.latest = Some(*focused);
        }
    }

    fn take_event(&mut self) -> Option<Event<()>> {
        self.latest.take().map(|focused| Event::WindowEvent {
            window_id: self.window_id,
            event: WindowEvent::Focused(focused),
        })
    }
}

#[cfg(test)]
mod tests {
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
}
