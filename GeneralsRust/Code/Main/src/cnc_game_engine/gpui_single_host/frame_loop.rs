//! Per-frame host orchestration, menu event draining, and restore gating.
use super::*;
use ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput;

/// A command can be acknowledged before the window has its first new frame.
/// Never attribute a later match's surface or a stale portable copy to this load.
pub(super) struct QuickloadPresentation {
    epoch: u64,
    received: Instant,
    acknowledged: Instant,
}

impl QuickloadPresentation {
    fn take_visible(pending: &mut Option<Self>, epoch: u64, visible: bool) -> Option<Self> {
        if pending.as_ref()?.epoch != epoch {
            *pending = None;
            return None;
        }
        if visible { pending.take() } else { None }
    }

    fn record_visible(pending: &mut Option<Self>, epoch: u64, visible: bool) {
        if let Some(load) = Self::take_visible(pending, epoch, visible) {
            let now = Instant::now();
            log::debug!(target: "quickload",
                "phase=first_visible_frame epoch={} us={} after_ack_us={}",
                load.epoch, (now - load.received).as_micros(), (now - load.acknowledged).as_micros());
        }
    }
}

struct FrameCommands {
    commands: Vec<String>,
    quickload_received: Option<Instant>,
}

enum CommandDispatch {
    Update { collecting: bool },
    MatchChanged,
}

fn requires_command_world(command: &str) -> bool {
    !command.starts_with("gpui_pointer|") && !command.starts_with("gpui_key|")
}

fn quickload_command(command: &str) -> bool {
    command
        .split('|')
        .next()
        .is_some_and(|name| name.trim().eq_ignore_ascii_case("quickload"))
}

/// Publish every command result. Only successful loads that replaced the
/// current world may start the timer for a new visible frame.
fn apply_and_publish_command(
    engine: &mut CnCGameEngine,
    bridge: &mut super::super::RuntimeHostBridge,
    command: &str,
    quickload_received: Option<Instant>,
    pending: &mut Option<QuickloadPresentation>,
) {
    let previous_epoch = engine.render.host_direct_visual_world_epoch;
    let applied = engine.apply_runtime_host_command(command);
    if let Err(error) = &applied {
        warn!("GPUI runtime command failed: {error}");
    }
    let ack_start = quickload_received
        .filter(|_| quickload_command(command))
        .map(|received| (received, Instant::now()));
    let snapshot = engine.runtime_host_status_snapshot();
    bridge.publish_status(&snapshot);
    if let Some((received, publish)) = ack_start
        && applied.is_ok()
        && snapshot.last_gameplay_cmd == "load_ok:quicksave"
        && engine.render.host_direct_visual_world_epoch != previous_epoch
    {
        let acknowledged = Instant::now();
        let epoch = engine.render.host_direct_visual_world_epoch;
        log::debug!(target: "quickload",
            "phase=command_to_ack epoch={epoch} frame={} us={} publish_us={}",
            snapshot.logic_frame, (acknowledged - received).as_micros(),
            (acknowledged - publish).as_micros());
        *pending = Some(QuickloadPresentation {
            epoch,
            received,
            acknowledged,
        });
    }
}

fn restore_frame_visible(
    portable_frame: Option<bool>,
    rendered: bool,
    output: Option<WindowFrameOutput>,
) -> bool {
    portable_frame.unwrap_or(rendered && output == Some(WindowFrameOutput::Surface))
}

impl GeneralsGpuiHostView {
    fn drain_and_apply_menu_events(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let mut pending_actions: Vec<(MenuAction, Vec<crate::gpui_menu::MenuTextEdit>)> =
            Vec::new();
        let Some(menu) = self.menu_view.as_ref().filter(|_| self.menu_visible) else {
            // Late menu events must never become gameplay input.
            self.menu_events.try_iter().for_each(drop);
            return Ok(());
        };
        let view = menu.read(cx);
        let current_layout = view.current_layout();
        let revision = view.revision();
        // Credits advance every frame, including between paint and dispatch.
        let credits = current_layout == "creditsmenu.wnd";
        while let Ok(event) = self.menu_events.try_recv() {
            match event {
                MenuEvent::Escape(id) if id == revision || credits => {
                    if let Some(action) = view.escape_action() {
                        pending_actions.push((action, Vec::new()));
                    }
                }
                MenuEvent::Activate {
                    revision: id,
                    action,
                    edits,
                } if id == revision
                    || (credits && matches!(action, MenuAction::DismissCredits)) =>
                {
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
                _ => continue,
            }
        }

        if let Some(engine) = self.engine.as_mut() {
            for (action, edits) in pending_actions {
                // Presses can replace the active WND or open a confirmation
                // in-place. Do not replay a double-click into the new controls.
                let may_navigate = matches!(
                    action,
                    MenuAction::Press(_) | MenuAction::SubmitText(_) | MenuAction::DismissCredits
                );
                engine.apply_gpui_menu_action(current_layout, action, edits)?;
                if may_navigate {
                    break;
                }
            }
        }
        Ok(())
    }

    /// The entire batch crosses one worker barrier before build plans run.
    fn drain_frame_commands(&mut self) -> Option<FrameCommands> {
        let commands = self
            .runtime_bridge
            .as_mut()
            .map(|bridge| bridge.drain_commands())
            .unwrap_or_default();
        // Measure from command receipt, including any in-flight worker tick.
        let quickload_received = (!commands.is_empty()
            && crate::save_load::load_profile::enabled()
            && commands.iter().any(|command| quickload_command(command)))
        .then(Instant::now);
        // All explicit commands share one barrier, including crowd probes.
        // Synthetic pointer events enter the regular input queue instead.
        if commands.iter().any(|command| requires_command_world(command))
            && !self.acquire_command_world()
        {
            return None;
        }
        if let Some(received) = quickload_received {
            log::debug!(target: "quickload", "phase=worker_handoff us={}", received.elapsed().as_micros());
        }

        Some(FrameCommands {
            commands,
            quickload_received,
        })
    }

    fn dispatch_frame_commands(
        &mut self,
        batch: FrameCommands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CommandDispatch {
        let Some(engine) = self.engine.as_mut() else {
            return CommandDispatch::Update { collecting: false };
        };
        let FrameCommands {
            commands,
            quickload_received,
        } = batch;
        let collecting = engine.game_logic.is_simulating();
        if !collecting {
            engine.with_build_plans(|plans, engine| plans.run_schedule(engine));
        }
        // The same opt-in, per-process test channel as the Winit host.
        // A normal GPUI session neither polls files nor builds snapshots.
        if let Some(bridge) = self.runtime_bridge.as_mut() {
            for command in commands {
                // Opt-in crowd benchmarks and deterministic state digests
                // are active in both debug and release builds only when
                // GENERALS_CROWD_PROBE is set for a local skirmish.
                if let Some(probe) = self.crowd_probe.as_mut() {
                    if let Some(request) = command.strip_prefix("probe_next|") {
                        probe.next_match(engine, request);
                        self.last_frame_start = None;
                        self.budget_monitor.reset();
                        self.crowd_probe_4k = false;
                        self.deployment_paint = None;
                        self.radar = Default::default();
                        self.dock = Default::default();
                        self.housing = Default::default();
                        self.factory_tools = Default::default();
                        self.economy = Default::default();
                        self.hovered_order = None;
                        self.cancelled_site = None;
                        bridge.publish_status(&engine.runtime_host_status_snapshot());
                        probe.append_status(None);
                        cx.notify();
                        return CommandDispatch::MatchChanged;
                    }
                    if matches!(
                        command.as_str(),
                        "probe_skirmish_crowd" | "probe_nuclear_crowd" | "probe_extreme_crowd"
                    ) {
                        engine.host.last_gameplay_cmd =
                            crowd_probe::crowd_probe(engine, &command, probe);
                        if engine
                            .host.last_gameplay_cmd
                            .starts_with("crowd_ready:")
                        {
                            let digest = crowd_probe::crowd_battle_digest_from_engine(engine);
                            probe.activate(digest);
                            self.budget_monitor.reset();
                            self.crowd_probe_4k = std::env::var_os("GENERALS_CROWD_4K").is_some();
                        } else {
                            self.crowd_probe_4k = false;
                        }
                        continue;
                    }
                    if command == "probe_crowd_digest" {
                        if crowd_probe::crowd_probe_allowed(engine) {
                            let digest = crowd_probe::crowd_battle_digest_from_engine(engine);
                            probe.record_digest(digest, false);
                            engine.host.last_gameplay_cmd = format!(
                                "crowd_digest:{}:{}:{:016x}",
                                digest.logic_frame, digest.unit_count, digest.hash
                            );
                        } else {
                            engine.host.last_gameplay_cmd =
                                "crowd_requires_local_skirmish".into();
                        }
                        bridge.publish_status(&engine.runtime_host_status_snapshot());
                        let report = probe.active.then(|| self.budget_monitor.report());
                        probe.append_status(report.as_ref());
                        continue;
                    }
                }
                #[cfg(debug_assertions)]
                if let Some(code) = command.strip_prefix("gpui_blueprint|") {
                    let (anchor, code) = code
                        .split_once('|')
                        .and_then(|(coords, code)| {
                            let (x, z) = coords.split_once(',')?;
                            let point = glam::Vec3::new(x.parse().ok()?, 0., z.parse().ok()?);
                            point.is_finite().then_some((Some(point), code))
                        })
                        .unwrap_or((None, code));
                    engine
                        .with_build_plans(|plans, engine| plans.import_code(engine, code, anchor));
                    continue;
                }
                #[cfg(debug_assertions)]
                if command == "gpui_queue_blueprint" {
                    engine.with_build_plans(|plans, engine| plans.probe_queue(engine));
                    continue;
                }
                if let Some(args) = command.strip_prefix("gpui_pointer|") {
                    if let Some(pointer) = host_input::probe_pointer(args, window.viewport_size()) {
                        self.scripted = Some((std::time::Instant::now(), pointer.position));
                        window.defer(cx, move |window, cx| pointer.dispatch(window, cx));
                    }
                    continue;
                }
                if let Some(key) = command.strip_prefix("gpui_key|") {
                    let key = host_input::probe_key(key);
                    window.defer(cx, move |window, cx| {
                        window.dispatch_keystroke(key, cx);
                    });
                    continue;
                }

                apply_and_publish_command(
                    engine,
                    bridge,
                    &command,
                    quickload_received,
                    &mut self.pending_quickload,
                );
                if let Some(probe) = self.crowd_probe.as_ref() {
                    let report = probe.active.then(|| self.budget_monitor.report());
                    probe.append_status(report.as_ref());
                }
            }
            if engine.take_runtime_host_pending_capture() {
                bridge.force_capture_request(&engine.render.ww3d);
            }
        }

        CommandDispatch::Update { collecting }
    }

    pub(super) fn step_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        #[cfg(target_os = "macos")]
        {
            let dark = matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            );
            if self.icon_dark != Some(dark) {
                super::super::app_icon::dock(dark);
                self.icon_dark = Some(dark);
            }
        }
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
        // Benchmark a fixed backing surface independently of the display's
        // available desktop area. Only the opt-in crowd probe command sets it.
        let surface = if self.crowd_probe_4k {
            (3840, 2160)
        } else if let Some(engine) = self.engine.as_ref() {
            engine.scene_options().surface((phys_w, phys_h), self.portable.is_some())
        } else {
            (phys_w, phys_h)
        };
        let fullscreen = window.is_fullscreen();
        let fullscreen_changed = self.gpui_host.as_ref().is_some_and(|host| host.is_fullscreen() != fullscreen);
        let scale_changed = self.gpui_host.as_ref().is_some_and(|host| host.scale_factor() != scale);
        let window_changed = scale_changed || (phys_w, phys_h) != self.last_physical_size;
        // Finish gestures against the old viewport before changing the
        // scale, projection, or native window layout.
        if (window_changed || fullscreen_changed || surface != self.last_surface_size)
            && !self.acquire_command_world()
        {
            return self.init_error.is_none();
        }
        let Some(gpui_host) = self.gpui_host.as_ref() else {
            return false;
        };
        // GPUI and AppKit size the content view in logical points. The
        // existing resize notification below remains the sole place that
        // changes the WGPU target, HUD layout and input scale.
        if let Some(host) = self.engine.as_mut().and_then(|engine| engine.application.gpui_menu.as_mut()) {
            let current = (
                f32::from(viewport.width).round() as i32,
                f32::from(viewport.height).round() as i32,
            );
            if host.projected_window.is_none() || window_changed || fullscreen_changed {
                let limit = window.display(cx).map_or(current, |display| {
                    let visible = display.visible_bounds().size;
                    let title = (f32::from(window.bounds().size.height) - f32::from(viewport.height))
                        .max(32.);
                    ((f32::from(visible.width) as i32).max(860),
                     ((f32::from(visible.height) - title) as i32).max(600))
                });
                let windowed = if fullscreen {
                    host.requested_window_size.or_else(|| host.projected_window.map(|w| w.current))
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
        if fullscreen_changed && let Some(engine) = self.engine.as_mut() {
            // The green AppKit button can change modes without a game command.
            engine.application.is_windowed = !fullscreen;
            engine.control.message_processor.set_fullscreen(fullscreen);
        }
        gpui_host.update_metrics(phys_w, phys_h, scale, fullscreen);
        if let Some(engine) = self.engine.as_mut()
            && !engine.game_logic.is_simulating()
        {
            engine.sync_hud_position();
        }

        // Progress is already visible on the startup art. Keep the native
        // title stable while the loader reports individual asset names.
        if let Some(title) = gpui_host.take_pending_title()
            && !(self.awaiting_main_menu && title.contains(" - Loading "))
        {
            window.set_window_title(&title);
        }
        if gpui_host.take_pending_fullscreen_toggle() {
            window.toggle_fullscreen();
        }

        if window_changed || surface != self.last_surface_size {
            self.last_physical_size = (phys_w, phys_h);
            let surface_changed = surface != self.last_surface_size;
            self.last_surface_size = surface;
            if let Some(engine) = self.engine.as_mut() {
                let size = PhysicalSize::new(phys_w, phys_h);
                let (w, h) = super::super::types::logical_surface_extent(size, scale);
                self.layout_scale.resize(engine, (w as i32, h as i32));
                let target = surface_changed.then_some(PhysicalSize::new(surface.0, surface.1));
                engine.resize_with_surface(size, target);
            }
        }

        // Advance background startup loading while keeping the window responsive.
        if let Some(engine) = self.engine.as_mut()
            && matches!(
                engine.startup.load_state,
                StartupLoadState::InProgress { .. }
            )
        {
            if engine.control.game_client.host_startup_notice_active() {
                cx.notify();
                return true;
            }
            if let Err(err) = engine.update_startup_loading() {
                error!("GPUI single-host startup loading error: {err:#}");
                self.init_error = Some(format!("{err:#}"));
                cx.notify();
                return false;
            }
            cx.notify();
            return true;
        }

        // The chosen file is fixed by the original handler, including Ctrl+L.
        // Let GPUI present its preview before entering synchronous map admission.
        let mut restoring = false;
        if let Some(engine) = self.engine.as_mut()
            && let Some(restore) = engine.application.gpui_menu.as_mut().and_then(|host| host.restore.as_mut())
        {
            self.menu_events.try_iter().for_each(drop);
            restoring = true;
            if restore.waiting() {
                let Some(slot) = restore.begin(Instant::now()) else {
                    cx.notify();
                    return true;
                };
                let popup = restore.popup_confirmation;
                let result = engine.load_game_from_ui(&slot);
                // Time spent decoding a save is not elapsed simulation time.
                self.last_frame_start = None;
                self.budget_monitor.reset();
                if let Some(eligible) = popup {
                    engine.finish_popup_restore(&slot, eligible, result.clone());
                }
                let host = engine.application.gpui_menu.as_mut();
                if let Err(error) = &result {
                    error!("GPUI restore failed: {error}");
                    if engine.transition.current_state == super::super::GameState::Exiting {
                        self.init_error = Some(error.clone());
                        cx.notify();
                        return false;
                    }
                }
                cx.notify();
                if let Some(host) = host {
                    if result.is_ok() && host.restore.as_ref().is_some_and(|r| r.accepted()) {
                        // Publish the admitted roster before the first new world frame.
                        return true;
                    }
                    // Rejection or a campaign checkpoint that queued a fresh start.
                    if let Some(restore) = host.restore.take() { restore.retire(window); }
                }
            }
        }
        // Let GPUI resolve the image paths requested by the first paint.
        // Bound this wait even when AppKit stops painting a hidden window.
        if let Some(queued) = self.deployment_paint {
            if queued.elapsed() < Duration::from_millis(80) {
                cx.notify();
                return true;
            }
            self.deployment_paint = None;
        }
        if let Some(engine) = self.engine.as_mut()
            && let Some(prepared) = engine.application.gpui_menu.as_mut().and_then(|host| host.prepared_map.take())
        {
            self.menu_events.try_iter().for_each(drop);
            if let Err(error) = engine.load_prepared_map(prepared) {
                self.init_error = Some(error);
                cx.notify();
                return false;
            }
            self.last_frame_start = None;
            self.budget_monitor.reset();
        } else if !restoring && let Err(err) = self.drain_and_apply_menu_events(cx) {
            error!("GPUI menu action failed: {err}");
            // A failed retirement can invalidate the old world. Never keep
            // ticking or forwarding input into a partially dismantled session.
            if self.engine.as_ref().is_some_and(|engine| engine.transition.current_state == super::super::GameState::Exiting) {
                self.init_error = Some(err);
                cx.notify();
                return false;
            }
        }

        if self.restore_waiting() {
            cx.notify();
            return true;
        }

        let started = Instant::now();
        // drive_frame_update can submit as well as collect. Run all earlier
        // input before either a submission or an explicit host command.
        self.drain_input();
        let Some(batch) = self.drain_frame_commands() else {
            cx.notify();
            return self.init_error.is_none();
        };
        let collecting = match self.dispatch_frame_commands(batch, window, cx) {
            CommandDispatch::Update { collecting } => collecting,
            CommandDispatch::MatchChanged => return true,
        };
        let mut update_ms = 0.;
        let projection = if let Some(engine) = self.engine.as_mut() {
            if let Some(host) = engine.application.gpui_menu.as_mut()
                && host.session_epoch != Some(engine.render.host_direct_visual_world_epoch)
            {
                host.session_epoch = Some(engine.render.host_direct_visual_world_epoch);
                host.freeze = engine.replay.seek_target.is_some();
                host.fork_prompt = false;
                host.transport_error = None;
            }
            if !collecting {
                engine.update_replay_timeline();
            }
            let hud_world = (engine.transition.current_state == super::super::GameState::InGame
                && engine.application.gpui_menu.as_ref().is_some_and(|host| host.hud_enabled))
                .then_some(engine.render.host_direct_visual_world_epoch);
            if let Some(renderer) = engine.control.game_client.ui_renderer_mut() {
                renderer.set_screen_hud_projection(hud_world);
            }
            let mut before_logic =
                |_: &mut CnCGameEngine, _: &super::super::FrameTiming| -> Result<(), String> { Ok(()) };
            if (engine.begin_window_frame(started, true) || engine.game_logic.is_simulating())
                && let Err(err) = engine.drive_frame_update(&mut self.last_frame_start, &mut before_logic)
            {
                error!("Engine update failed: {err}");
                self.init_error = Some(err);
                cx.notify();
                return false;
            }
            // A completed tick has already replayed receipts and published
            // its frame. Dispatch queued input before another tick can start.
            self.drain_input();
            let Some(engine) = self.engine.as_mut() else { return false };
            if collecting && !engine.game_logic.is_simulating() {
                engine.sync_hud_position();
                engine.with_build_plans(|plans, engine| plans.run_schedule(engine));
                engine.update_replay_timeline();
            }
            if engine.application.gpui_menu.as_ref().and_then(|host| host.restore.as_ref())
                .is_some_and(|r| r.waiting())
            {
                cx.notify();
                return true;
            }
            if let Some(bridge) = self.runtime_bridge.as_mut() {
                let elapsed = started.elapsed();
                update_ms = elapsed.as_secs_f32() * 1000.;
                bridge.note_update_cpu(elapsed);
            }
            let projection = if engine.game_logic.is_simulating() {
                MenuProjection::Transitioning
            } else {
                engine.offer_context_tip();
                engine.project_in_process_gpui_menu()
            };
            if let Some(host) = engine.application.gpui_menu.as_mut()
                && host.loading_video.finish(window, &projection)
            {
                cx.notify();
            }
            Some(projection)
        } else {
            return false;
        };

        #[cfg(feature = "network")]
        if self.lan_loading_status().is_some() {
            if !self.game_focus.is_focused(window) {
                self.game_focus.focus(window, cx);
            }
            self.menu_visible = false;
            self.menu_view = None;
            cx.notify();
            return true;
        }

        if let Some(projection) = projection {
            let was_visible = self.menu_visible;
            match projection {
                MenuProjection::Active(screen) => {
                    if screen.layout == "mainmenu.wnd" {
                        // Test hosts can admit a map as soon as startup catalogs
                        // exist, before creating or painting the first menu.
                        if self.awaiting_main_menu
                            && self.runtime_bridge.is_some()
                            && let Ok(map) = std::env::var("GENERALS_PROBE_DIRECT_MAP")
                            && let Some(engine) = self.engine.as_mut()
                        {
                            self.awaiting_main_menu = false;
                            let command = format!("queue_new_game|mode=skirmish|faction=USA|map={map}");
                            if let Err(error) = engine.sync_sim_worker() {
                                error!("SimWorker sync failed: {error}");
                                self.init_error = Some(error);
                                cx.notify();
                                return false;
                            }
                            if let Err(error) = engine.apply_runtime_host_command(&command) {
                                self.init_error = Some(format!("Direct skirmish failed {error}"));
                                return false;
                            }
                            cx.notify();
                            return true;
                        }
                        self.awaiting_main_menu = false;
                        if let Some(art) = self.startup_art.take() {
                            let _ = window.drop_image(art);
                        }
                    }
                    if let Some(menu) = &self.menu_view {
                        menu.update(cx, |view, cx| {
                            let changed = view.replaces_controls(&screen);
                            view.update_screen(screen, cx);
                            if changed {
                                view.focus_menu(window, cx);
                            }
                        });
                    } else {
                        let menu = cx.new(|cx| MenuView::new_in_process(screen, true, window, cx));
                        self.menu_view = Some(menu);
                    }
                    self.menu_visible = true;
                    if !was_visible {
                        // Key-up events now go to the overlay. Clear the
                        // gameplay keyboard without synthesizing HUD hotkeys.
                        self.cancel_mouse_capture();
                        self.last_modifiers = gpui::Modifiers::default();
                        if let Some(engine) = self.engine.as_mut() {
                            engine.release_gameplay_keys();
                            self.translated.clear();
                        }
                        cx.notify();
                    }
                }
                MenuProjection::Transitioning => {}
                MenuProjection::Close => {
                    if was_visible {
                        self.menu_visible = false;
                        self.menu_view = None;
                        self.game_focus.focus(window, cx);
                        self.accept_input(Input::Modifiers(window.modifiers()));
                        cx.notify();
                    }
                }
            }
        }

        if let Some(engine) = self.engine.as_mut() {
            // The replay card is projected before admission, while skirmish
            // waits for the resolved roster. Give both thumbnails a paint.
            if engine.application.gpui_menu.as_ref().is_some_and(|host| host.prepared_map.is_some())
                || (self.menu_visible && engine.transition.pending_match_start.as_ref()
                    .is_some_and(|start| start.request.mode == super::super::GameMode::Replay))
            {
                self.deployment_paint = Some(Instant::now());
                cx.notify();
                return true;
            }
            let present = engine.clock.render_limit.due(started) && engine.should_present_w3d_frame();
            if present && engine.update_gpui_hud(!self.menu_visible, window) {
                cx.notify();
            }
            let render_start = self.runtime_bridge.as_ref().map(|_| Instant::now());
            let mut presented = false;
            if present {
                engine.roll_film();
                #[cfg(target_os = "macos")]
                engine.render.ww3d.lock().overlap_window_submit(
                    // Submit the first restored drawable before uncovering the window.
                    !restoring && !self.menu_visible && engine.transition.current_state == super::super::GameState::InGame,
                );
                if let Err(err) = engine.render() {
                    warn!("Engine render failed: {err:#}");
                    match err.downcast_ref::<ww3d_gpu::GpuError>() {
                        Some(ww3d_gpu::GpuError::SurfaceLost) => {
                            engine.resize_with_surface(
                                PhysicalSize::new(phys_w, phys_h),
                                Some(PhysicalSize::new(surface.0, surface.1)),
                            );
                        }
                        Some(ww3d_gpu::GpuError::OutOfMemory) => {
                            self.init_error = Some(format!("{err:#}"));
                            cx.notify();
                            return false;
                        }
                        _ => {}
                    }
                } else {
                    presented = true;
                    self.inspector.observe(engine);
                    let present_ms = engine.render.render_pipeline.debug_last_present_ms();
                    if present_ms.is_finite() && present_ms > 0.0 {
                        self.budget_monitor
                            .record(crowd_probe::frame_timings_from_present_ms(present_ms));
                    }
                    // Retain the last complete radar while its owner advances.
                    if !engine.game_logic.is_simulating()
                        && self.radar.update_native(engine, !self.menu_visible, window)
                    {
                        cx.notify();
                    }
                }
            }
            let render_elapsed_ms = render_start.map(|s| s.elapsed().as_secs_f32() * 1000.);
            if let (Some(bridge), Some(render_ms)) = (self.runtime_bridge.as_mut(), render_elapsed_ms) {
                if presented && let Some(output) = engine.render.render_pipeline.last_window_frame_output() {
                    bridge.note_windowed_gpu_frame(output);
                }
                let status_start = Instant::now();
                let mut snapshot = engine.runtime_host_status_snapshot();
                snapshot.status_build_ms = status_start.elapsed().as_secs_f32() * 1000.;
                snapshot.host_update_ms = update_ms;
                snapshot.host_render_ms = render_ms;
                snapshot.present_period_ms = engine.clock.render_limit.period().map(|p| p.as_secs_f32() * 1000.);
                if let Some(probe) = self.crowd_probe.as_mut() {
                    if !probe.active
                        && let Some((trigger_frame, _)) = probe.auto_trigger.as_ref()
                        && engine
                            .last_presentation_frame
                            .as_ref()
                            .is_some_and(|p| p.frame.0 >= *trigger_frame)
                        && let Err(error) = engine.sync_sim_worker()
                    {
                        self.init_error = Some(error);
                        cx.notify();
                        return false;
                    }
                    if !probe.active
                        && !engine.game_logic.is_simulating()
                        && let Some((trigger_frame, _)) = probe.auto_trigger.as_ref()
                        && crowd_probe::crowd_probe_allowed(engine)
                        && engine.host_game_logic().get_frame() >= *trigger_frame
                        && let Some((_, command)) = probe.auto_trigger.take()
                    {
                        engine.host.last_gameplay_cmd = crowd_probe::crowd_probe(engine, &command, probe);
                        if engine.host.last_gameplay_cmd.starts_with("crowd_ready:") {
                            let digest = crowd_probe::crowd_battle_digest_from_engine(engine);
                            probe.activate(digest);
                            self.budget_monitor.reset();
                            self.crowd_probe_4k = std::env::var_os("GENERALS_CROWD_4K").is_some();
                        }
                    }
                    if probe.active && !engine.game_logic.is_simulating() {
                        let frame = engine.host_game_logic().get_frame();
                        if frame >= probe.next_checkpoint_frame {
                            let digest = crowd_probe::crowd_battle_digest_from_engine(engine);
                            probe.record_digest(digest, true);
                        }
                    }
                }
                bridge.publish_runtime(&engine.render.ww3d, &snapshot);
                if let Some(probe) = self.crowd_probe.as_ref() {
                    let report = probe.active.then(|| self.budget_monitor.report());
                    probe.append_status(report.as_ref());
                }
            }
            engine.simulation.observe_sim_frame = self.crowd_probe.as_ref().and_then(|probe| {
                if probe.active {
                    Some(probe.next_checkpoint_frame)
                } else {
                    probe.auto_trigger.as_ref().map(|(frame, _)| *frame)
                }
            });
            // In full decoupled mode, launch the next 30 Hz tick onto `SimWorker`
            // right after the tick-landing frame has refreshed `render_items`,
            // `last_prepared_particles`, and crowd_probe checkpoints, so it overlaps
            // GPU work and the next interpolated 60–120 Hz frames.
            #[cfg(feature = "game_client")]
            if !engine.game_logic.is_simulating()
                && self.input.is_empty()
                && engine.async_full_tick_eligible()
                && !engine.render.needs_scene_recollect
                && !engine.simulation.sim_worker.as_ref().is_some_and(|w| w.is_in_flight())
            {
                let submit_dt = if let Some(step) = engine.clock.fixed_logic_step {
                    Some(step.as_secs_f32())
                } else if engine.sim_tick_due_with_lead(
                    std::time::Instant::now(),
                    super::super::sim_worker::PRESENT_LEAD,
                ) {
                    Some(generals_sim::time::LOGIC_FRAME_TIMESTEP)
                } else {
                    None
                };
                if let Some(dt) = submit_dt {
                    if let Err(error) = engine.start_worker_frame(dt) {
                        error!("SimWorker TickAndPublish submit failed: {error}");
                        self.init_error = Some(error);
                        cx.notify();
                        return false;
                    }
                }
            } else if !engine.game_logic.is_simulating() {
                if let Err(error) = engine.recover_sim_worker_logic() {
                    error!("SimWorker recover failed: {error}");
                    self.init_error = Some(error);
                    cx.notify();
                    return false;
                }
            }
            #[cfg(not(feature = "game_client"))]
            if let Err(error) = engine.recover_sim_worker_logic() {
                error!("SimWorker recover failed: {error}");
                self.init_error = Some(error);
                cx.notify();
                return false;
            }
            if let Some(frames) = self.portable.as_mut() {
                match frames.update(window, engine.render.host_direct_visual_world_epoch, &engine.render.ww3d, presented) {
                    Ok(true) => cx.notify(),
                    Ok(false) => {}
                    Err(error) => {
                        error!("GPUI compositor failed: {error}");
                        self.init_error = Some(error);
                        cx.notify();
                        return false;
                    }
                }
            }
            // Keep the restore preview until this world's first frame has
            // actually reached the compositor, including asynchronous copies.
            let frame_visible = (restoring || self.pending_quickload.is_some())
                && restore_frame_visible(
                    self.portable.as_ref().map(|frames| frames.has_frame()),
                    presented,
                    engine.render.render_pipeline.last_window_frame_output(),
                );
            QuickloadPresentation::record_visible(
                &mut self.pending_quickload,
                engine.render.host_direct_visual_world_epoch,
                frame_visible,
            );
            if restoring && frame_visible
                && let Some(restore) = engine.application.gpui_menu.as_mut().and_then(|host| host.restore.take())
            {
                restore.retire(window);
                cx.notify();
            }
            if let Some(host) = engine.application.gpui_menu.as_mut()
                && host.surface.finish(window, !self.menu_visible && host.hud_enabled)
            {
                cx.notify();
            }
            if engine.is_quit_requested() || engine.transition.current_state == super::super::GameState::Exiting {
                self.shutdown();
                cx.quit();
                return false;
            }
        }
        if !self.menu_visible
            && let Some(host) = &self.gpui_host
        {
            let current = if self.hand.anchor.is_some() {
                gpui::CursorStyle::ClosedHand
            } else if self.hand.active() && self.engine.as_ref().is_some_and(|e| e.game_logic.is_simulating()) {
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
        true
    }

    fn restore_waiting(&self) -> bool {
        self.engine.as_ref().and_then(|engine| engine.application.gpui_menu.as_ref())
            .and_then(|host| host.restore.as_ref()).is_some_and(|r| r.waiting())
    }
}

#[cfg(test)]
mod tests {
    use super::{WindowFrameOutput::*, restore_frame_visible};

    #[test]
    fn synthetic_input_defers_to_gpui_but_commands_require_the_world() {
        use super::{quickload_command, requires_command_world};

        assert!(!requires_command_world("gpui_pointer|move"));
        assert!(!requires_command_world("gpui_key|escape"));
        assert!(requires_command_world("probe_crowd_digest"));
        assert!(requires_command_world("quickload"));
        assert!(quickload_command(" QuickLoad |slot=quicksave"));
        assert!(!quickload_command("gpui_key|quickload"));
        assert!(!quickload_command("quicksave"));
    }

    #[test]
    fn quickload_ack_waits_for_its_own_first_visible_frame() {
        use super::QuickloadPresentation;

        let now = std::time::Instant::now();
        let mut pending = Some(QuickloadPresentation { epoch: 7, received: now, acknowledged: now });
        assert!(QuickloadPresentation::take_visible(&mut pending, 7, false).is_none());
        let frame = QuickloadPresentation::take_visible(&mut pending, 7, true).unwrap();
        assert!(QuickloadPresentation::take_visible(&mut pending, 7, true).is_none());
        pending = Some(frame);
        assert!(QuickloadPresentation::take_visible(&mut pending, 8, true).is_none());
        assert!(pending.is_none());
    }

    #[test]
    fn restore_waits_for_a_current_native_drawable_or_completed_portable_copy() {
        assert!(!restore_frame_visible(None, false, Some(Surface)));
        assert!(!restore_frame_visible(None, true, None));
        assert!(!restore_frame_visible(None, true, Some(OcclusionFallback)));
        assert!(restore_frame_visible(None, true, Some(Surface)));
        assert!(!restore_frame_visible(Some(false), true, Some(Surface)));
        assert!(restore_frame_visible(Some(true), false, None));
    }
}
