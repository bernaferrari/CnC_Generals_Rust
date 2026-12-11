//! Single-process, single-window macOS GPUI host for Command & Conquer: Generals.
//!
//! GPUI owns the sole OS `NSApplication` event loop, Dock icon, and `NSWindow`.
//! A dedicated layer-backed `NSView` (`GpuiNativeHostWindow`) is mounted inside
//! that same window's `contentView` directly beneath GPUI's transparent
//! `CAMetalLayer`, giving `wgpu` a native zero-copy Metal surface for the live
//! 3D shell and battlefield while GPUI composites crisp menus directly on top.

use super::gpui_menu_host::{GpuiMenuHost, MenuProjection};
use super::host_window::{GpuiNativeHostWindow, HostWindow};
use super::input::MouseInputOrigin;
use super::{CnCGameEngine, StartupLoadState};
use crate::command_line::CommandLineArgs;
use crate::gpui_menu::{MenuAction, MenuEvent, MenuEventDispatcher, MenuView};
use gpui_kit::base::actions::Cancel;
use gpui_kit::prelude::*;
use gpui_kit::{
    self as gpui, App, Bounds, Context, Entity, FocusHandle, MouseButton, ScrollDelta,
    SharedString, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, px, rgba,
    size,
};
use log::{error, info, warn};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::MouseScrollDelta;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

struct GeneralsGpuiHostView {
    gpui_host: Option<Arc<GpuiNativeHostWindow>>,
    engine: Option<Box<CnCGameEngine>>,
    services: Option<crate::subsystem_manager::ApplicationServices>,
    menu_view: Option<Entity<MenuView>>,
    menu_visible: bool,
    menu_events: Receiver<MenuEvent>,
    game_focus: FocusHandle,
    last_physical_size: (u32, u32),
    last_frame_start: Option<Instant>,
    last_modifiers: gpui::Modifiers,
    init_error: Option<String>,
    _activation_sub: Option<gpui::Subscription>,
}

impl GeneralsGpuiHostView {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        cmd_args: Arc<CommandLineArgs>,
        archive_images: Vec<crate::assets::archive::ArchiveImage>,
        menu_events: Receiver<MenuEvent>,
    ) -> Result<Self, String> {
        let handle = window
            .window_handle()
            .map_err(|err| format!("GPUI window handle unavailable: {err}"))?;
        let ns_view = match handle.as_raw() {
            RawWindowHandle::AppKit(appkit) => appkit.ns_view.as_ptr(),
            other => {
                return Err(format!(
                    "Single-process GPUI host requires AppKit window handle, got {other:?}"
                ));
            }
        };

        let scale = f64::from(window.scale_factor()).max(0.5);
        let viewport = window.viewport_size();
        let phys_w = (f64::from(f32::from(viewport.width)) * scale)
            .round()
            .max(1.0) as u32;
        let phys_h = (f64::from(f32::from(viewport.height)) * scale)
            .round()
            .max(1.0) as u32;

        let gpui_host =
            GpuiNativeHostWindow::attach_below_gpui_view(ns_view, phys_w, phys_h, scale)?;
        let host_window = Arc::new(HostWindow::Gpui(Arc::clone(&gpui_host)));

        super::register_real_game_client_bootstrap();
        let prewarmed =
            CnCGameEngine::start_prewarmed_startup_workers(&host_window, cmd_args.as_ref());
        let startup_sources =
            CnCGameEngine::load_startup_game_data_with_images(None, &archive_images)?;
        let paths = crate::config::startup_paths::StartupUserData::admit(
            &startup_sources
                .iter()
                .map(|(_, text)| text.clone())
                .collect::<Vec<_>>(),
            &cmd_args,
        )
        .map_err(|err| format!("{err:?}"))?;
        let mut services = crate::subsystem_manager::ApplicationServices::new();

        let mut engine = Box::new(
            pollster::block_on(CnCGameEngine::new_for_application(
                host_window,
                cmd_args,
                startup_sources,
                paths,
                &mut services,
                &archive_images,
                Some(prewarmed),
            ))
            .map_err(|err| format!("{err:?}"))?,
        );
        engine.gpui_menu = Some(GpuiMenuHost::new_in_process(services.user_data_root()));

        let game_focus = cx.focus_handle();
        game_focus.focus(window, cx);

        let activation_sub = cx.observe_window_activation(window, |view, window, _cx| {
            if let Some(engine) = view.engine.as_mut() {
                engine.notify_window_focus(window.is_window_active());
            }
        });

        Ok(Self {
            gpui_host: Some(gpui_host),
            engine: Some(engine),
            services: Some(services),
            menu_view: None,
            menu_visible: false,
            menu_events,
            game_focus,
            last_physical_size: (phys_w, phys_h),
            last_frame_start: None,
            last_modifiers: gpui::Modifiers::default(),
            init_error: None,
            _activation_sub: Some(activation_sub),
        })
    }

    fn shutdown(&mut self) {
        self.menu_view = None;
        self.engine = None;
        self.services = None;
    }

    fn drain_and_apply_menu_events(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let mut pending_actions: Vec<(MenuAction, Vec<crate::gpui_menu::MenuTextEdit>)> =
            Vec::new();
        let escape_action = self
            .menu_view
            .as_ref()
            .and_then(|v| v.read(cx).escape_action());
        let current_layout = self
            .menu_view
            .as_ref()
            .map(|v| v.read(cx).current_layout().to_owned())
            .unwrap_or_default();

        while let Ok(event) = self.menu_events.try_recv() {
            match event {
                MenuEvent::Presented(_) => {}
                MenuEvent::Escape(_) => {
                    if let Some(action) = escape_action.clone() {
                        pending_actions.push((action, Vec::new()));
                    }
                }
                MenuEvent::Activate { action, edits, .. } => {
                    // Coalesce consecutive SetSlider drags on the same slider.
                    if let MenuAction::SetSlider { ref name, .. } = action
                        && let Some((MenuAction::SetSlider { name: prev, .. }, _)) =
                            pending_actions.last()
                        && prev == name
                    {
                        pending_actions.pop();
                    }
                    pending_actions.push((action, edits));
                }
            }
        }

        if let Some(engine) = self.engine.as_mut() {
            for (action, edits) in pending_actions {
                engine.apply_gpui_menu_action(&current_layout, action, edits)?;
            }
        }
        Ok(())
    }

    fn step_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.init_error.is_some() {
            return false;
        }
        let scale = f64::from(window.scale_factor()).max(0.5);
        let viewport = window.viewport_size();
        let phys_w = (f64::from(f32::from(viewport.width)) * scale)
            .round()
            .max(1.0) as u32;
        let phys_h = (f64::from(f32::from(viewport.height)) * scale)
            .round()
            .max(1.0) as u32;
        let Some(gpui_host) = self.gpui_host.as_ref() else {
            return false;
        };
        gpui_host.update_metrics(phys_w, phys_h, scale, window.is_fullscreen());

        if let Some(title) = gpui_host.take_pending_title() {
            window.set_window_title(&title);
        }
        if gpui_host.take_pending_fullscreen_toggle() {
            window.toggle_fullscreen();
        }

        if (phys_w, phys_h) != self.last_physical_size {
            self.last_physical_size = (phys_w, phys_h);
            if let Some(engine) = self.engine.as_mut() {
                engine.resize(PhysicalSize::new(phys_w, phys_h));
            }
        }

        // Advance background startup loading while keeping the window responsive.
        if let Some(engine) = self.engine.as_mut()
            && matches!(engine.startup_load_state, StartupLoadState::InProgress { .. })
        {
            if let Err(err) = engine.update_startup_loading() {
                warn!("GPUI single-host startup loading error: {err}");
            }
            cx.notify();
            return true;
        }

        if let Err(err) = self.drain_and_apply_menu_events(cx) {
            error!("GPUI menu action failed: {err}");
        }

        let projection = if let Some(engine) = self.engine.as_mut() {
            let mut before_logic =
                |_: &mut CnCGameEngine, _: &super::FrameTiming| -> Result<(), String> { Ok(()) };
            if let Err(err) =
                engine.drive_frame_update(&mut self.last_frame_start, &mut before_logic)
            {
                error!("Engine update failed: {err}");
                self.init_error = Some(err);
                return false;
            }
            Some(engine.project_in_process_gpui_menu())
        } else {
            return false;
        };

        if let Some(projection) = projection {
            let was_visible = self.menu_visible;
            match projection {
                MenuProjection::Active(screen) => {
                    if let Some(menu) = &self.menu_view {
                        menu.update(cx, |view, cx| view.update_screen(screen, cx));
                    } else {
                        let menu = cx.new(|cx| MenuView::new_in_process(screen, true, window, cx));
                        self.menu_view = Some(menu);
                    }
                    self.menu_visible = true;
                    if !was_visible {
                        if let Some(menu) = &self.menu_view {
                            menu.update(cx, |view, cx| view.focus_menu(window, cx));
                        }
                        cx.notify();
                    }
                }
                MenuProjection::Transitioning => {}
                MenuProjection::Close => {
                    if was_visible {
                        self.menu_visible = false;
                        self.game_focus.focus(window, cx);
                        cx.notify();
                    }
                }
            }
        }

        if let Some(engine) = self.engine.as_mut() {
            if let Err(err) = engine.render() {
                warn!("Engine render failed: {err}");
            }
            if engine.is_quit_requested() {
                self.shutdown();
                cx.quit();
                return false;
            }
        }
        true
    }

    fn forward_cursor(&mut self, position: gpui::Point<gpui::Pixels>) {
        if self.menu_visible {
            return;
        }
        let scale = self
            .gpui_host
            .as_ref()
            .map_or(1.0, |h| h.scale_factor().max(0.5) as f32);
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.apply_cursor_position(
                f32::from(position.x) * scale,
                f32::from(position.y) * scale,
            );
        }
    }

    fn forward_mouse_button(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        button: winit::event::MouseButton,
        pressed: bool,
    ) {
        if self.menu_visible {
            return;
        }
        self.forward_cursor(position);
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.handle_mouse_button_input(button, pressed, MouseInputOrigin::Physical);
        }
    }

    fn forward_scroll(&mut self, event: &gpui::ScrollEvent) {
        if self.menu_visible {
            return;
        }
        self.forward_cursor(event.position);
        let delta = match event.delta {
            ScrollDelta::Lines(pt) => MouseScrollDelta::LineDelta(pt.x, pt.y),
            ScrollDelta::Pixels(pt) => MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                f64::from(f32::from(pt.x)),
                f64::from(f32::from(pt.y)),
            )),
        };
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.handle_mouse_wheel_input(&delta);
        }
    }

    fn forward_key(&mut self, keystroke: &gpui::Keystroke, pressed: bool, repeat: bool) {
        if self.menu_visible {
            return;
        }
        if let Some((physical, logical)) = map_gpui_keystroke(keystroke)
            && let Some(engine) = self.engine.as_mut()
        {
            let _ = engine.handle_keyboard_input(&logical, &physical, pressed, repeat);
        }
    }

    fn forward_modifiers(&mut self, next: gpui::Modifiers) {
        let prev = self.last_modifiers;
        self.last_modifiers = next;
        if self.menu_visible {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if prev.control != next.control {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Control),
                &PhysicalKey::Code(KeyCode::ControlLeft),
                next.control,
                false,
            );
        }
        if prev.shift != next.shift {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Shift),
                &PhysicalKey::Code(KeyCode::ShiftLeft),
                next.shift,
                false,
            );
        }
        if prev.alt != next.alt {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Alt),
                &PhysicalKey::Code(KeyCode::AltLeft),
                next.alt,
                false,
            );
        }
    }
}

impl Render for GeneralsGpuiHostView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(err) = &self.init_error {
            return div()
                .size_full()
                .bg(rgba(0x09111dff))
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .text_color(rgba(0xff8888ff))
                .child(SharedString::from(format!("Engine error: {err}")))
                .into_any_element();
        }

        let loading = self.engine.as_ref().is_some_and(|engine| {
            matches!(engine.startup_load_state, StartupLoadState::InProgress { .. })
        });
        if loading {
            return div()
                .size_full()
                .bg(rgba(0x070f1cff))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgba(0xe0b86cff))
                        .child("COMMAND & CONQUER"),
                )
                .child(
                    div()
                        .text_2xl()
                        .text_color(rgba(0xedf2faff))
                        .child("GENERALS: ZERO HOUR"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgba(0x94a6bdff))
                        .child("Loading game assets..."),
                )
                .into_any_element();
        }

        if self.menu_visible
            && let Some(menu) = &self.menu_view
        {
            return div()
                .size_full()
                .child(menu.clone())
                .into_any_element();
        }

        // Active 3D gameplay: transparent overlay forwarding all mouse/key
        // input straight to the live WGPU game view right beneath GPUI.
        let cursor_style = match self.gpui_host.as_ref() {
            Some(host) => map_winit_cursor(host.current_cursor()),
            None => gpui::CursorStyle::Arrow,
        };

        div()
            .id("generals-live-3d-viewport")
            .size_full()
            .cursor(cursor_style)
            .track_focus(&self.game_focus)
            .on_mouse_move(cx.listener(|view, ev: &gpui::MouseMoveEvent, _, _| {
                view.forward_cursor(ev.position);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, ev: &gpui::MouseDownEvent, window, cx| {
                    view.game_focus.focus(window, cx);
                    view.forward_mouse_button(ev.position, winit::event::MouseButton::Left, true);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, ev: &gpui::MouseUpEvent, _, _| {
                    view.forward_mouse_button(ev.position, winit::event::MouseButton::Left, false);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, ev: &gpui::MouseDownEvent, window, cx| {
                    view.game_focus.focus(window, cx);
                    view.forward_mouse_button(ev.position, winit::event::MouseButton::Right, true);
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|view, ev: &gpui::MouseUpEvent, _, _| {
                    view.forward_mouse_button(ev.position, winit::event::MouseButton::Right, false);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|view, ev: &gpui::MouseDownEvent, window, cx| {
                    view.game_focus.focus(window, cx);
                    view.forward_mouse_button(ev.position, winit::event::MouseButton::Middle, true);
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|view, ev: &gpui::MouseUpEvent, _, _| {
                    view.forward_mouse_button(
                        ev.position,
                        winit::event::MouseButton::Middle,
                        false,
                    );
                }),
            )
            .on_scroll_wheel(cx.listener(|view, ev: &gpui::ScrollEvent, _, _| {
                view.forward_scroll(ev);
            }))
            .on_key_down(cx.listener(|view, ev: &gpui::KeyDownEvent, _, _| {
                view.forward_key(&ev.keystroke, true, ev.is_held);
            }))
            .on_key_up(cx.listener(|view, ev: &gpui::KeyUpEvent, _, _| {
                view.forward_key(&ev.keystroke, false, false);
            }))
            .on_modifiers_changed(cx.listener(|view, ev: &gpui::ModifiersChangedEvent, _, _| {
                view.forward_modifiers(ev.modifiers);
            }))
            .into_any_element()
    }
}

fn map_winit_cursor(icon: Option<winit::window::CursorIcon>) -> gpui::CursorStyle {
    use winit::window::CursorIcon;
    match icon {
        Some(CursorIcon::Crosshair) => gpui::CursorStyle::Crosshair,
        Some(CursorIcon::Pointer) => gpui::CursorStyle::PointingHand,
        Some(CursorIcon::NotAllowed | CursorIcon::NoDrop) => gpui::CursorStyle::OperationNotAllowed,
        Some(CursorIcon::AllScroll | CursorIcon::Move) => gpui::CursorStyle::OpenHand,
        Some(CursorIcon::Grabbing) => gpui::CursorStyle::ClosedHand,
        Some(CursorIcon::Text) => gpui::CursorStyle::IBeam,
        _ => gpui::CursorStyle::Arrow,
    }
}

fn map_gpui_keystroke(keystroke: &gpui::Keystroke) -> Option<(PhysicalKey, Key)> {
    let k = keystroke.key.as_str();
    let mapped = match k {
        "escape" => (KeyCode::Escape, Key::Named(NamedKey::Escape)),
        "enter" => (KeyCode::Enter, Key::Named(NamedKey::Enter)),
        "space" => (KeyCode::Space, Key::Named(NamedKey::Space)),
        "backspace" => (KeyCode::Backspace, Key::Named(NamedKey::Backspace)),
        "tab" => (KeyCode::Tab, Key::Named(NamedKey::Tab)),
        "delete" => (KeyCode::Delete, Key::Named(NamedKey::Delete)),
        "up" => (KeyCode::ArrowUp, Key::Named(NamedKey::ArrowUp)),
        "down" => (KeyCode::ArrowDown, Key::Named(NamedKey::ArrowDown)),
        "left" => (KeyCode::ArrowLeft, Key::Named(NamedKey::ArrowLeft)),
        "right" => (KeyCode::ArrowRight, Key::Named(NamedKey::ArrowRight)),
        "home" => (KeyCode::Home, Key::Named(NamedKey::Home)),
        "end" => (KeyCode::End, Key::Named(NamedKey::End)),
        "pageup" => (KeyCode::PageUp, Key::Named(NamedKey::PageUp)),
        "pagedown" => (KeyCode::PageDown, Key::Named(NamedKey::PageDown)),
        "f1" => (KeyCode::F1, Key::Named(NamedKey::F1)),
        "f2" => (KeyCode::F2, Key::Named(NamedKey::F2)),
        "f3" => (KeyCode::F3, Key::Named(NamedKey::F3)),
        "f4" => (KeyCode::F4, Key::Named(NamedKey::F4)),
        "f5" => (KeyCode::F5, Key::Named(NamedKey::F5)),
        "f6" => (KeyCode::F6, Key::Named(NamedKey::F6)),
        "f7" => (KeyCode::F7, Key::Named(NamedKey::F7)),
        "f8" => (KeyCode::F8, Key::Named(NamedKey::F8)),
        "f9" => (KeyCode::F9, Key::Named(NamedKey::F9)),
        "f10" => (KeyCode::F10, Key::Named(NamedKey::F10)),
        "f11" => (KeyCode::F11, Key::Named(NamedKey::F11)),
        "f12" => (KeyCode::F12, Key::Named(NamedKey::F12)),
        "a" => (KeyCode::KeyA, Key::Character("a".into())),
        "b" => (KeyCode::KeyB, Key::Character("b".into())),
        "c" => (KeyCode::KeyC, Key::Character("c".into())),
        "d" => (KeyCode::KeyD, Key::Character("d".into())),
        "e" => (KeyCode::KeyE, Key::Character("e".into())),
        "f" => (KeyCode::KeyF, Key::Character("f".into())),
        "g" => (KeyCode::KeyG, Key::Character("g".into())),
        "h" => (KeyCode::KeyH, Key::Character("h".into())),
        "i" => (KeyCode::KeyI, Key::Character("i".into())),
        "j" => (KeyCode::KeyJ, Key::Character("j".into())),
        "k" => (KeyCode::KeyK, Key::Character("k".into())),
        "l" => (KeyCode::KeyL, Key::Character("l".into())),
        "m" => (KeyCode::KeyM, Key::Character("m".into())),
        "n" => (KeyCode::KeyN, Key::Character("n".into())),
        "o" => (KeyCode::KeyO, Key::Character("o".into())),
        "p" => (KeyCode::KeyP, Key::Character("p".into())),
        "q" => (KeyCode::KeyQ, Key::Character("q".into())),
        "r" => (KeyCode::KeyR, Key::Character("r".into())),
        "s" => (KeyCode::KeyS, Key::Character("s".into())),
        "t" => (KeyCode::KeyT, Key::Character("t".into())),
        "u" => (KeyCode::KeyU, Key::Character("u".into())),
        "v" => (KeyCode::KeyV, Key::Character("v".into())),
        "w" => (KeyCode::KeyW, Key::Character("w".into())),
        "x" => (KeyCode::KeyX, Key::Character("x".into())),
        "y" => (KeyCode::KeyY, Key::Character("y".into())),
        "z" => (KeyCode::KeyZ, Key::Character("z".into())),
        "0" => (KeyCode::Digit0, Key::Character("0".into())),
        "1" => (KeyCode::Digit1, Key::Character("1".into())),
        "2" => (KeyCode::Digit2, Key::Character("2".into())),
        "3" => (KeyCode::Digit3, Key::Character("3".into())),
        "4" => (KeyCode::Digit4, Key::Character("4".into())),
        "5" => (KeyCode::Digit5, Key::Character("5".into())),
        "6" => (KeyCode::Digit6, Key::Character("6".into())),
        "7" => (KeyCode::Digit7, Key::Character("7".into())),
        "8" => (KeyCode::Digit8, Key::Character("8".into())),
        "9" => (KeyCode::Digit9, Key::Character("9".into())),
        "-" => (KeyCode::Minus, Key::Character("-".into())),
        "=" => (KeyCode::Equal, Key::Character("=".into())),
        "[" => (KeyCode::BracketLeft, Key::Character("[".into())),
        "]" => (KeyCode::BracketRight, Key::Character("]".into())),
        ";" => (KeyCode::Semicolon, Key::Character(";".into())),
        "'" => (KeyCode::Quote, Key::Character("'".into())),
        "," => (KeyCode::Comma, Key::Character(",".into())),
        "." => (KeyCode::Period, Key::Character(".".into())),
        "/" => (KeyCode::Slash, Key::Character("/".into())),
        "`" => (KeyCode::Backquote, Key::Character("`".into())),
        _ => return None,
    };
    Some((PhysicalKey::Code(mapped.0), mapped.1))
}

/// Entry point when `-menu_backend gpui` is requested on macOS.
/// Runs GPUI as the sole OS window and event loop with live 3D WGPU embedded.
pub fn run_cnc_game_in_gpui(
    width: u32,
    height: u32,
    cmd_args: Arc<CommandLineArgs>,
    archive_images: Vec<crate::assets::archive::ArchiveImage>,
) -> anyhow::Result<()> {
    let _main_services_scope = crate::main_services::MainServicesScope::new();
    info!(
        "🎮 Starting Command & Conquer Generals Zero Hour (single-process GPUI + live 3D WGPU, {}x{})",
        width, height
    );

    let startup_error: Arc<std::sync::Mutex<Option<String>>> =
        Arc::new(std::sync::Mutex::new(None));
    let startup_error_out = Arc::clone(&startup_error);

    gpui::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |app: &mut App| {
            gpui::init(app);
            crate::gpui_menu::configure_menu_theme(app);
            app.bind_keys([gpui::KeyBinding::new("escape", Cancel, Some("GeneralsMenu"))]);
            let (tx, rx) = std::sync::mpsc::sync_channel::<MenuEvent>(64);
            app.set_global(MenuEventDispatcher { tx });

            let bounds = Bounds::centered(None, size(px(width as f32), px(height as f32)), app);
            let err_slot = Arc::clone(&startup_error);
            let mut built_root: Option<Entity<GeneralsGpuiHostView>> = None;
            let opened = app.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(860.), px(600.))),
                    window_background: WindowBackgroundAppearance::Transparent,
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
                        match GeneralsGpuiHostView::new(
                            window,
                            cx,
                            cmd_args,
                            archive_images,
                            rx,
                        ) {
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
                                GeneralsGpuiHostView {
                                    gpui_host: None,
                                    engine: None,
                                    services: None,
                                    menu_view: None,
                                    menu_visible: false,
                                    menu_events: std::sync::mpsc::sync_channel(1).1,
                                    game_focus: cx.focus_handle(),
                                    last_physical_size: (width, height),
                                    last_frame_start: None,
                                    last_modifiers: gpui::Modifiers::default(),
                                    init_error: Some(err),
                                    _activation_sub: None,
                                }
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
                    let keep_going = app
                        .update_window(handle.into(), |_, window, app| {
                            root_view.update(app, |view, cx| view.step_frame(window, cx))
                        })
                        .unwrap_or(false);
                    if !keep_going {
                        break;
                    }
                    timer.timer(Duration::from_millis(16)).await;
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
