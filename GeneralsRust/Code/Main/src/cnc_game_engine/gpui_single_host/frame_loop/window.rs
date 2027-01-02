//! Synchronize native window metrics, layout preferences, and the cursor.
use super::*;

impl GeneralsGpuiHostView {
    pub(super) fn sync_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FrameStep<RenderTarget> {
        #[cfg(target_os = "macos")]
        if !self.runtime_bridge.as_ref().is_some_and(|bridge| bridge.virtual_host) {
            self.sync_dock_icon(window);
        }
        if self.init_error.is_some() {
            return Break(Stop);
        }
        let metrics = window_metrics(window);
        let (phys_w, phys_h) = (metrics.size.width, metrics.size.height);
        let scale = metrics.scale;
        let fullscreen = metrics.fullscreen;
        let surface = self.surface_size((phys_w, phys_h));
        let Some(previous) = self.gpui_host.as_ref().map(|host| host.metrics()) else {
            return Break(Stop);
        };
        let fullscreen_changed = previous.fullscreen != fullscreen;
        let window_changed = metrics.size != previous.size || metrics.scale != previous.scale;
        let surface_changed = surface != self.last_surface_size;
        // Finish gestures against the old viewport before changing the
        // scale, projection, or native window layout.
        if (window_changed || fullscreen_changed || surface_changed)
            && !self.acquire_command_world()
        {
            return Break(if self.init_error.is_some() {
                Stop
            } else {
                Wait
            });
        }
        let Some(gpui_host) = self.gpui_host.as_ref() else {
            return Break(Stop);
        };
        if let Some(host) = self
            .engine
            .as_mut()
            .and_then(|engine| engine.application.gpui_menu.as_mut())
        {
            sync_window_preferences(
                host,
                window,
                cx,
                fullscreen,
                window_changed || fullscreen_changed,
            );
        }
        if fullscreen_changed && let Some(engine) = self.engine.as_mut() {
            // The green AppKit button can change modes without a game command.
            engine.application.is_windowed = !fullscreen;
            engine.control.message_processor.set_fullscreen(fullscreen);
        }
        gpui_host.publish_metrics(metrics);
        if let Some(engine) = self.engine.as_mut()
            && !engine.game_logic.is_simulating()
        {
            engine.sync_hud_position();
        }

        apply_window_requests(gpui_host, window, self.awaiting_main_menu);

        let target = RenderTarget {
            window: metrics.size,
            surface: PhysicalSize::new(surface.0, surface.1),
        };
        if window_changed || surface_changed {
            self.last_surface_size = surface;
            if let Some(engine) = self.engine.as_mut() {
                let (w, h) =
                    crate::cnc_game_engine::types::logical_surface_extent(metrics.size, scale);
                engine.control.game_client.ui_owner().update(|ui| ui.set_screen_size(w as i32, h as i32));
                engine.resize_with_surface(metrics.size, surface_changed.then_some(target.surface));
            }
        }
        Continue(target)
    }

    fn surface_size(&self, size: (u32, u32)) -> (u32, u32) {
        // Benchmark a fixed backing surface independently of the display's
        // available desktop area. Only the opt-in crowd probe command sets it.
        if self.crowd_probe_4k {
            (3840, 2160)
        } else if let Some(engine) = self.engine.as_ref() {
            engine
                .scene_options()
                .surface(size, self.portable.is_some())
        } else {
            size
        }
    }

    #[cfg(target_os = "macos")]
    fn sync_dock_icon(&mut self, window: &Window) {
        let dark = matches!(
            window.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        if self.icon_dark != Some(dark) {
            crate::cnc_game_engine::app_icon::dock(dark);
            self.icon_dark = Some(dark);
        }
    }

    pub(super) fn update_cursor(&mut self, cx: &mut Context<Self>) {
        if !self.menu_visible
            && let Some(host) = &self.gpui_host
        {
            let current = if self.hand.anchor.is_some() {
                gpui::CursorStyle::ClosedHand
            } else if self.hand.active()
                && self
                    .engine
                    .as_ref()
                    .is_some_and(|e| e.game_logic.is_simulating())
            {
                // The last complete frame owns the hand's eligibility while
                // communicator focus and window capture are being updated.
                self.last_cursor
            } else if self.hand.active() && self.can_navigate(true) {
                gpui::CursorStyle::OpenHand
            } else {
                host_input::map_winit_cursor(host.current_cursor())
            };
            if self.last_cursor != current {
                self.last_cursor = current;
                cx.notify();
            }
        }
    }
}

fn sync_window_preferences(
    host: &mut GpuiMenuHost,
    window: &mut Window,
    cx: &mut Context<GeneralsGpuiHostView>,
    fullscreen: bool,
    changed: bool,
) {
    let viewport = window.viewport_size();
    let current = (
        f32::from(viewport.width).round() as i32,
        f32::from(viewport.height).round() as i32,
    );
    if host.projected_window.is_none() || changed {
        let limit = window.display(cx).map_or(current, |display| {
            let visible = display.visible_bounds().size;
            let title =
                (f32::from(window.bounds().size.height) - f32::from(viewport.height)).max(32.);
            (
                (f32::from(visible.width) as i32).max(860),
                ((f32::from(visible.height) - title) as i32).max(600),
            )
        });
        let windowed = if fullscreen {
            host.requested_window_size
                .or_else(|| host.projected_window.map(|w| w.current))
                .unwrap_or((1280.min(limit.0), 800.min(limit.1)))
        } else {
            current
        };
        host.projected_window = Some(game_client::gui::callbacks::ProjectedWindowSize {
            current: windowed,
            limit,
        });
    }
    if let Some(display) = host.projected_window.as_mut()
        && let Some((width, height)) = host.requested_window_size
    {
        let target = (width.min(display.limit.0), height.min(display.limit.1));
        if fullscreen {
            // Native fullscreen always follows the display. Remember
            // the selected size for the next return to windowed mode.
            display.current = target;
        } else {
            host.requested_window_size = None;
            if target != current {
                window.resize(size(px(target.0 as f32), px(target.1 as f32)));
            }
        }
    }
}

fn apply_window_requests(host: &GpuiNativeHostWindow, window: &mut Window, loading: bool) {
    // Progress is already visible on the startup art. Keep the native
    // title stable while the loader reports individual asset names.
    if let Some(title) = host.take_pending_title()
        && !(loading && title.contains(" - Loading "))
    {
        window.set_window_title(&title);
    }
    if host.take_pending_fullscreen_toggle() {
        window.toggle_fullscreen();
    }
}
