//! GPUI owns the desktop window and event loop. The Mac compositor mounts
//! a dedicated Metal subview behind the UI. The portable compositor uses
//! the engine's offscreen target and GPUI's own native swapchain.

mod alert_history;
mod battlefield_input;
pub(super) mod build_plans;
mod crowd_probe;
mod factory_tools;
mod frame_loop;
mod host_input;
mod host_view;
#[cfg(not(target_arch = "wasm32"))]
mod last_moments;
mod layout_scale;
mod native_bar;
mod native_briefing;
mod native_commands;
mod native_dock;
mod native_economy;
mod native_notices;
mod native_pointer;
mod native_promotions;
mod native_radar;
mod native_side;
mod plights;
mod portable;
#[cfg(feature = "virtual-host")]
mod virtual_host;
pub(super) mod transport;
use battlefield_input::{BattlefieldInput, Input};
use super::gpui_menu_host::{GpuiMenuHost, MenuProjection};
use super::host_window::{GpuiNativeHostWindow, HostWindow};
use super::input::MouseInputOrigin;
use super::{CnCGameEngine, StartupLoadState};
use crate::command_line::CommandLineArgs;
use crate::gpui_menu::{MenuAction, MenuEvent, MenuEventDispatcher, MenuView};
use crate::presentation_frame::{BudgetReport, FrameBudgetMonitor, FramePassTimings};
use gpui_kit::base::actions::Cancel;
use gpui_kit::prelude::*;
use gpui_kit::{
    self as gpui, App, Bounds, Context, Entity, FocusHandle, MouseButton, ScrollDelta,
    SharedString, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, px, rgba,
    size,
};
use log::{error, info, warn};
#[cfg(target_os = "macos")]
use raw_window_handle::HasWindowHandle;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use crate::platform::MonotonicInstant as Instant;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{MouseButton as NativeButton, MouseScrollDelta};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

fn window_metrics(window: &Window) -> super::host_window::WindowMetrics {
    let scale = f64::from(window.scale_factor()).max(0.5);
    let viewport = window.viewport_size();
    let pixels = |points: gpui::Pixels| (f64::from(f32::from(points)) * scale).round() as u32;
    super::host_window::WindowMetrics::new(
        pixels(viewport.width),
        pixels(viewport.height),
        scale,
        window.is_fullscreen(),
    )
}

fn activation_event(window_id: winit::window::WindowId, active: bool) -> winit::event::Event<()> {
    winit::event::Event::WindowEvent {
        window_id,
        event: winit::event::WindowEvent::Focused(active),
    }
}

fn forward_activation(engine: &mut CnCGameEngine, active: bool) {
    // Use the same input, audio and movie focus path as the winit host.
    if let Err(error) = engine.process_platform_event(&activation_event(engine.application.window.id(), active)) {
        warn!("GPUI activation failed: {error}");
    }
}

struct GeneralsGpuiHostView {
    portable: Option<portable::Frames>,
    #[cfg(target_os = "macos")]
    icon_dark: Option<bool>,
    layout_scale: layout_scale::WindowLayoutScale,
    gpui_host: Option<Arc<GpuiNativeHostWindow>>,
    engine: Option<Box<CnCGameEngine>>,
    services: Option<crate::subsystem_manager::ApplicationServices>,
    /// The engine start still in progress, with the arguments it needs at the end.
    boot: Option<(EngineStart, Arc<CommandLineArgs>)>,
    #[cfg(target_arch = "wasm32")]
    sound_ready: bool,
    menu_view: Option<Entity<MenuView>>,
    menu_visible: bool,
    startup_art: Option<Arc<gpui::RenderImage>>,
    awaiting_main_menu: bool,
    deployment_paint: Option<Instant>,
    menu_events: Receiver<MenuEvent>,
    game_focus: FocusHandle,
    crowd_probe_4k: bool,
    crowd_probe: Option<crowd_probe::CrowdProbeState>,
    inspector: host_view::Inspector,
    budget_monitor: FrameBudgetMonitor,
    last_surface_size: (u32, u32),
    runtime_bridge: Option<super::RuntimeHostBridge>,
    last_frame_start: Option<Instant>,
    pending_quickload: Option<frame_loop::QuickloadPresentation>,
    last_modifiers: gpui::Modifiers,
    held_buttons: Vec<winit::event::MouseButton>,
    /// Last place the test channel put the pointer.
    scripted: Option<(Instant, gpui::Point<gpui::Pixels>)>,
    input: BattlefieldInput,
    radar: super::gpui_menu_host::radar::Radar,
    housing: native_side::Housing,
    dock: native_dock::DockHousing,
    hovered_order: Option<usize>,
    factory_tools: factory_tools::FactoryTools,
    economy: native_economy::Economy,
    cancelled_site: Option<native_bar::CancelledSite>,
    hand: host_input::HandTool,
    // Hold the translated identity until key-up, including across modifier changes.
    translated: std::collections::HashMap<String, Option<(PhysicalKey, Key)>>,
    last_cursor: gpui::CursorStyle,
    /// The pointer is over the battlefield, not over a panel.
    pointer_on_field: bool,
    /// What the pointer rests on, as last seen between two steps of the match.
    pointer_target: std::cell::Cell<Option<crate::game_logic::ObjectId>>,
    init_error: Option<String>,
    _activation_sub: Option<gpui::Subscription>,
    /// The engine resolves application services through this binding, so it is
    /// released last. A page returns from `run` long before the match ends.
    _main_services: Option<crate::main_services::MainServicesScope>,
}

type EngineSession = (CnCGameEngine, crate::subsystem_manager::ApplicationServices);
type EngineStart = std::pin::Pin<Box<dyn Future<Output = anyhow::Result<EngineSession>>>>;

impl GeneralsGpuiHostView {
    fn new(
        window: &mut Window,
        portable: bool,
        cx: &mut Context<Self>,
        cmd_args: Arc<CommandLineArgs>,
        archive_images: Vec<crate::assets::archive::ArchiveImage>,
        menu_events: Receiver<MenuEvent>,
        main_services: crate::main_services::MainServicesScope,
    ) -> Result<Self, String> {
        let metrics = window_metrics(window);
        let (phys_w, phys_h) = (metrics.size.width, metrics.size.height);
        let scale = metrics.scale;

        let gpui_host = if portable {
            info!("GPUI portable compositor active");
            GpuiNativeHostWindow::portable(phys_w, phys_h, scale)
        } else {
            #[cfg(target_os = "macos")]
            {
                let handle = window
                    .window_handle()
                    .map_err(|err| format!("GPUI window handle unavailable: {err}"))?;
                GpuiNativeHostWindow::attach_below_gpui_view(handle, phys_w, phys_h, scale)?
            }
            #[cfg(not(target_os = "macos"))]
            return Err("Metal compositor unavailable on this platform".into());
        };
        let host_window = Arc::new(HostWindow::Gpui(Arc::clone(&gpui_host)));

        super::register_real_game_client_bootstrap();
        let boot = super::boot::EngineBoot::application(
            host_window,
            Arc::clone(&cmd_args),
            archive_images,
        );
        let mut boot: EngineStart = Box::pin(boot.start());
        // A page cannot wait for its GPU device. It polls from the frame loop.
        #[cfg(not(target_arch = "wasm32"))]
        let ready = Some(pollster::block_on(&mut boot));
        #[cfg(target_arch = "wasm32")]
        let ready: Option<anyhow::Result<EngineSession>> = None;
        let game_focus = cx.focus_handle();
        game_focus.focus(window, cx);

        // GPUI owns the native window, so no winit focus event will arrive.
        let activation_sub = cx.observe_window_activation(window, |view, window, _cx| {
            let active = window.is_window_active();
            // Focus loss resets the native keyboard and pointer latches. No
            // queued press may re-establish them after that reset.
            if !view.acquire_command_world() {
                return;
            }
            view.last_modifiers = gpui::Modifiers::default();
            if let Some(engine) = view.engine.as_mut() {
                forward_activation(engine, active);
            }
            if !active {
                view.translated.clear();
                view.cancel_mouse_capture();
            } else if !view.menu_visible {
                view.forward_modifiers(window.modifiers());
            }
        });

        let mut view = Self {
            gpui_host: Some(gpui_host),
            engine: None,
            services: None,
            boot: None,
            #[cfg(target_arch = "wasm32")]
            sound_ready: false,
            menu_view: None,
            menu_visible: false,
            startup_art: None,
            awaiting_main_menu: true,
            deployment_paint: None,
            menu_events,
            game_focus,
            portable: (portable && !cmd_args.virtual_host()).then(portable::Frames::default),
            #[cfg(target_os = "macos")]
            icon_dark: None,
            layout_scale: layout_scale::WindowLayoutScale::default(),
            crowd_probe_4k: false,
            crowd_probe: cmd_args
                .get_option_value("gpui_status")
                .filter(|_| {
                    super::RuntimeHostBridge::is_runtime_host_requested(&cmd_args)
                        && std::env::var_os("GENERALS_CROWD_PROBE").is_some()
                })
                .map(|status_path| crowd_probe::CrowdProbeState::new(std::path::PathBuf::from(status_path))),
            inspector: Default::default(),
            budget_monitor: FrameBudgetMonitor::new(),
            last_surface_size: (phys_w, phys_h),
            runtime_bridge: super::RuntimeHostBridge::from_command_line(&cmd_args),
            last_frame_start: None,
            pending_quickload: None,
            last_modifiers: gpui::Modifiers::default(),
            held_buttons: Vec::new(),
            scripted: None,
            input: BattlefieldInput::default(),
            radar: Default::default(),
            housing: Default::default(),
            dock: Default::default(),
            hovered_order: None,
            factory_tools: Default::default(),
            economy: Default::default(),
            cancelled_site: None,
            hand: host_input::HandTool::default(),
            translated: Default::default(),
            last_cursor: gpui::CursorStyle::Arrow, pointer_on_field: false, pointer_target: Default::default(),
            init_error: None,
            _activation_sub: Some(activation_sub),
            _main_services: Some(main_services),
        };
        match ready {
            Some(session) => view.install(session.map_err(|err| format!("{err:?}"))?, &cmd_args, window),
            None => view.boot = Some((boot, cmd_args)),
        }
        Ok(view)
    }

    /// Connect a booted engine to this window.
    fn install(
        &mut self,
        (engine, services): EngineSession,
        cmd_args: &CommandLineArgs,
        window: &Window,
    ) {
        let mut engine = Box::new(engine);
        self.startup_art = engine.startup_art();
        engine.application.gpui_menu = Some(GpuiMenuHost::new(
            services.user_data_root(),
            cmd_args.get_option_value("hud_backend").map(String::as_str),
        ));

        if let Some(host) = engine.application.gpui_menu.as_mut() {
            host.modern_camera = engine.control.ui_manager.options_preferences_mut()
                .get_bool_or("ModernCamera", true);
            host.pending_modern_camera = host.modern_camera;
            host.read_play_options(engine.control.ui_manager.options_preferences_mut());
            engine.pointer.use_alternate_mouse = game_client::gui::callbacks::menu_callbacks::right_click_orders(
                engine.control.ui_manager.options_preferences_mut(), host.modern_camera,
            );
        }
        if cmd_args.width.is_none() && cmd_args.height.is_none()
            && let Some(host) = engine.application.gpui_menu.as_mut()
        {
            host.requested_window_size = game_client::gui::callbacks::ProjectedWindowSize::saved(
                engine.control.ui_manager.options_preferences_mut(),
            );
        }
        // Seed activation, since the window may already be key at boot.
        forward_activation(&mut engine, cmd_args.virtual_host() || window.is_window_active());
        self.engine = Some(engine);
        self.services = Some(services);
    }

    /// Advance a boot that could not finish while the window was opening.
    /// Returns false until the engine can take a frame.
    fn poll_boot(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some((boot, _)) = self.boot.as_mut() else { return true };
        let mut waker = std::task::Context::from_waker(std::task::Waker::noop());
        let std::task::Poll::Ready(session) = boot.as_mut().poll(&mut waker) else {
            return false;
        };
        let args = self.boot.take().map(|(_, args)| args);
        match (session, args) {
            (Ok(session), Some(args)) => self.install(session, &args, window),
            (Err(err), _) => {
                error!("GPUI engine boot failed: {err:?}");
                self.init_error = Some(format!("{err:?}"));
            }
            (Ok(_), None) => unreachable!("the boot owns its arguments"),
        }
        cx.notify();
        true
    }

    fn boot_error(cx: &mut Context<Self>, width: u32, height: u32, err: String) -> Self {
        GeneralsGpuiHostView {
            gpui_host: None,
            engine: None,
            services: None,
            boot: None,
            #[cfg(target_arch = "wasm32")]
            sound_ready: false,
            menu_view: None,
            menu_visible: false,
            startup_art: None,
            awaiting_main_menu: true,
            deployment_paint: None,
            menu_events: std::sync::mpsc::sync_channel(1).1,
            game_focus: cx.focus_handle(),
            portable: None,
            #[cfg(target_os = "macos")]
            icon_dark: None,
            layout_scale: layout_scale::WindowLayoutScale::default(),
            crowd_probe_4k: false,
            crowd_probe: None,
            inspector: Default::default(),
            budget_monitor: FrameBudgetMonitor::new(),
            last_surface_size: (width, height),
            runtime_bridge: None,
            last_frame_start: None,
            pending_quickload: None,
            last_modifiers: gpui::Modifiers::default(),
            held_buttons: Vec::new(),
            scripted: None,
            input: BattlefieldInput::default(),
            radar: Default::default(),
            housing: Default::default(),
            dock: Default::default(),
            hovered_order: None,
            factory_tools: Default::default(),
            economy: Default::default(),
            cancelled_site: None,
            hand: host_input::HandTool::default(),
            translated: Default::default(),
            last_cursor: gpui::CursorStyle::Arrow, pointer_on_field: false, pointer_target: Default::default(),
            init_error: Some(err),
            _activation_sub: None,
            _main_services: None,
        }
    }

    fn tick_host(
        &mut self,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Duration> {
        if !self.poll_boot(window, cx) {
            return Some(Duration::from_millis(16));
        }
        #[cfg(target_arch = "wasm32")]
        if !self.sound_ready && let Some(engine) = self.engine.as_mut() {
            self.sound_ready = engine.open_browser_audio();
        }
        if !self.step_frame(window, cx) {
            return None;
        }
        let engine = self.engine.as_ref()?;
        let deadline = if matches!(
            engine.startup.load_state,
            StartupLoadState::InProgress { .. }
        ) {
            started + Duration::from_millis(16)
        } else {
            engine.window_deadline(started)
        };
        // Yield to the host even if GPU work ran late.
        Some(deadline.saturating_duration_since(Instant::now())
            .max(Duration::from_micros(100)))
    }

    fn shutdown(&mut self) {
        self.menu_view = None;
        self.boot = None;
        self.engine = None;
        self.services = None;
    }
}

fn configure_app(app: &mut App) -> Receiver<MenuEvent> {
    gpui::init(app);
    crate::gpui_menu::configure_menu_theme(app);
    app.bind_keys([
        gpui::KeyBinding::new("escape", Cancel, Some("GeneralsMenu")),
        // Suppress the toolkit root's Tab action only on the battlefield.
        gpui::KeyBinding::new("tab", gpui::NoAction {}, Some("GeneralsBattlefield")),
    ]);
    let (tx, rx) = std::sync::mpsc::sync_channel::<MenuEvent>(64);
    app.set_global(MenuEventDispatcher { tx });
    rx
}

#[cfg(not(target_arch = "wasm32"))]
fn ui_assets() -> impl gpui::AssetSource {
    gpui_kit::assets::AllAssets
}

/// The page serves the icon files next to the game module.
#[cfg(target_arch = "wasm32")]
fn ui_assets() -> impl gpui::AssetSource {
    let page = web_sys::window()
        .and_then(|window| window.document()?.base_uri().ok()?)
        .unwrap_or_default();
    let directory = page.rsplit_once('/').map_or("", |(directory, _)| directory);
    gpui_kit::assets::Assets::new(directory.to_owned())
}

/// Runs GPUI as the sole window and event loop, with the live 3D view inside.
/// In a browser this returns once the page owns the running game.
pub fn run_cnc_game_in_gpui(
    width: u32,
    height: u32,
    cmd_args: Arc<CommandLineArgs>,
    archive_images: Vec<crate::assets::archive::ArchiveImage>,
) -> anyhow::Result<()> {
    let main_services = crate::main_services::MainServicesScope::new();
    #[cfg(feature = "virtual-host")]
    if cmd_args.virtual_host() {
        return virtual_host::run(width, height, cmd_args, archive_images, main_services);
    }
    info!(
        "🎮 Starting Command & Conquer Generals Zero Hour (single-process GPUI + live 3D WGPU, {}x{})",
        width, height
    );

    let startup_error: Arc<std::sync::Mutex<Option<String>>> =
        Arc::new(std::sync::Mutex::new(None));
    let startup_error_out = Arc::clone(&startup_error);

    gpui::application()
        .with_assets(ui_assets())
        .run(move |app: &mut App| {
            let rx = configure_app(app);
            let bounds = Bounds::centered(None, size(px(width as f32), px(height as f32)), app);
            let err_slot = Arc::clone(&startup_error);
            let mut built_root: Option<Entity<GeneralsGpuiHostView>> = None;
            let portable = !cfg!(target_os = "macos")
                || std::env::var("GENERALS_GPUI_COMPOSITOR").as_deref() == Ok("portable");
            let opened = app.open_window(
                WindowOptions {
                    window_bounds: Some(if cmd_args.last_window_mode_override() == Some(false) {
                        WindowBounds::Fullscreen(bounds)
                    } else {
                        WindowBounds::Windowed(bounds)
                    }),
                    window_min_size: Some(size(px(860.), px(600.))),
                    window_background: if portable {
                        WindowBackgroundAppearance::Opaque
                    } else {
                        WindowBackgroundAppearance::Transparent
                    },
                    app_id: Some("generals".into()),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some(SharedString::from(
                            "Command & Conquer: Generals — Zero Hour",
                        )),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let host_view = cx.new(|cx| {
                        match GeneralsGpuiHostView::new(window, portable, cx, cmd_args, archive_images, rx, main_services) {
                            Ok(view) => {
                                let entity = cx.entity().downgrade();
                                window.on_window_should_close(cx, move |_window, cx| {
                                    if let Some(entity) = entity.upgrade() {
                                        entity.update(cx, |v, _| v.shutdown());
                                    }
                                    cx.quit();
                                    true
                                });
                                view
                            }
                            Err(err) => {
                                if let Ok(mut slot) = err_slot.lock() {
                                    *slot = Some(err.clone());
                                }
                                error!("Single-process GPUI boot failed: {err}");
                                GeneralsGpuiHostView::boot_error(cx, width, height, err)
                            }
                        }
                    });
                    built_root = Some(host_view.clone());
                    // Override gpui-component Root's opaque theme.background so
                    // GPUI's transparent CAMetalLayer composites cleanly over
                    // our live 3D wgpu subview inside this single NSWindow.
                    cx.new(|cx| {
                        gpui_kit::base::Root::new(host_view, window, cx)
                            .bg(gpui::transparent_black())
                    })
                },
            );

            let (handle, root_view) = match (opened, built_root) {
                (Ok(handle), Some(root_view)) => (handle, root_view),
                (Err(err), _) => {
                    if let Ok(mut slot) = startup_error.lock() {
                        *slot = Some(format!("Failed to open GPUI game window: {err}"));
                    }
                    app.quit();
                    return;
                }
                (Ok(_), None) => {
                    app.quit();
                    return;
                }
            };

            app.activate(true);
            let timer = app.background_executor().clone();
            app.spawn(async move |app| {
                loop {
                    let started = Instant::now();
                    let delay = app
                        .update_window(handle.into(), |_, window, app| {
                            root_view.update(app, |view, cx| {
                                view.tick_host(started, window, cx)
                            })
                        })
                        .ok()
                        .flatten();
                    let Some(delay) = delay else { break };
                    timer.timer(delay).await;
                }
            })
            .detach();
        });

    if let Ok(mut slot) = startup_error_out.lock()
        && let Some(err) = slot.take()
    {
        anyhow::bail!("{err}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpui_activation_controls_movie_focus_from_startup_through_reactivation() {
        use crate::platform::{WindowMessageProcessor, create_platform_message_handler};
        let mut processor = WindowMessageProcessor::new(create_platform_message_handler());
        let id = winit::window::WindowId::dummy();
        for active in [true, true, false, true] {
            processor.process_event(&activation_event(id, active)).unwrap();
            assert_eq!(processor.is_active(), active);
        }
    }
}
