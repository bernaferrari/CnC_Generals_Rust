//! GPUI view rendering for startup, errors, loading overlays, and live gameplay.
use super::*;

// Keep the full diagnostic in the log. A Rust backtrace can push both the
// cause and the exit button outside the window on a failed launch.
fn visible_error(error: &str) -> &str {
    error.split_once("\nStack backtrace:").map_or(error, |(cause, _)| cause).trim_end()
}

// Per-window diagnostic only. Delayed motion may be coalesced, and a draw
// can still use an older worker publication after the translator has run.
struct PendingPan {
    preview: Option<battlefield_input::PanPreview>,
    epoch: u64,
    accepted: Instant,
    delivered: Instant,
    x: f32,
    eye: glam::Vec3,
    target: glam::Vec3,
}

#[derive(Default)]
pub(super) struct Inspector {
    pub(super) enabled: bool,
    pan: Option<PendingPan>,
    input_events: u32,
    input_peak: Duration,
    merged_moves: u32,
    since: Option<(Instant, u64)>,
    surfaces: u32,
    lines: Vec<SharedString>,
    press: Option<(u64, Instant, f32)>,
    last_press_ms: Option<(f32, f32)>,
}

impl Inspector {
    pub(super) fn reset_match(&mut self) {
        *self = Self { enabled: self.enabled, ..Default::default() };
    }

    pub(super) fn delivered(&mut self, wait: Duration) {
        self.input_events += 1;
        self.input_peak = self.input_peak.max(wait);
    }

    pub(super) fn merged_motion(&mut self) {
        self.merged_moves += 1;
    }

    pub(super) fn pan_delivered(
        &mut self,
        engine: &CnCGameEngine,
        accepted: Instant,
        delivered: Instant,
        before: glam::Vec3,
        x: f32,
        preview: Option<battlefield_input::PanPreview>,
    ) {
        let eye = engine.game_logic.view.session_view.camera.camera_position;
        if before != eye {
            self.pan = Some(PendingPan {
                preview,
                epoch: engine.render.host_direct_visual_world_epoch,
                accepted,
                delivered,
                x,
                eye,
                target: engine.game_logic.view.session_view.target,
            });
        }
    }

    pub(super) fn observe(&mut self, engine: &CnCGameEngine) {
        if let Some(pan) = &self.pan
            && let Some(output) = engine.render.render_pipeline.last_window_frame_output()
            && engine.render.host_direct_visual_world_epoch == pan.epoch
            && engine.clock.render_limit.last_draw_eye(glam::Vec3::NAN).abs_diff_eq(pan.eye, 0.001)
        {
            let preview = pan.preview.map_or_else(String::new, |p| format!(
                " preview_us={} preview_output={:?} preview_error={} preview_target_error={}",
                p.elapsed.as_micros(), p.output, p.eye.distance(pan.eye),
                (p.target - pan.target).with_y(0.).length()
            ));
            log::trace!(target: "pan_latency",
                "pan_draw x={} epoch={} output={output:?} queue_us={} total_us={}{preview}",
                pan.x, pan.epoch, (pan.delivered - pan.accepted).as_micros(), pan.accepted.elapsed().as_micros());
            self.pan = None;
        }
        if !self.enabled { return; }
        let Some(worker) = engine.simulation.sim_worker.as_ref() else { return };
        let pipe = &engine.render.render_pipeline;
        let now = Instant::now();
        if let Some((epoch, at, wait)) = self.press.take()
            && epoch == engine.render.host_direct_visual_world_epoch
        {
            self.last_press_ms = Some((wait, now.saturating_duration_since(at).as_secs_f32() * 1000.));
        }
        let Some((start, previous)) = self.since else {
            self.since = Some((now, worker.draws.surface.fresh));
            return;
        };
        if matches!(pipe.last_window_frame_output(), Some(ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput::Surface)) {
            self.surfaces += 1;
        }
        let elapsed = (now - start).as_secs_f32();
        if elapsed < 0.5 { return; }
        let step = worker.latest_sample();
        let work = step.work;
        let fresh = worker.draws.surface.fresh.saturating_sub(previous);
        let (begin, finish) = pipe.debug_frame_phases_ms();
        let (calls, meshes, _) = pipe.debug_forward_renderer_stats();
        self.lines.clear();
        self.lines.extend([
            format!("{:.1} FPS    {:.1} fresh Hz    {} repeated", self.surfaces as f32 / elapsed,
                fresh as f32 / elapsed, (self.surfaces as u64).saturating_sub(fresh)),
            format!("Input queue    {} events    {:.2} ms peak    {} moves merged",
                self.input_events, self.input_peak.as_secs_f32() * 1000., self.merged_moves),
            format!("Logic {:.2} ms    Poses {:.2} ms    {} changes", step.logic_ms, step.pose_ms, step.changes),
            format!("Move {:.2}   Combat {:.2}   Impacts {:.2}   Contacts {:.2}   Vision {:.2} ms",
                work.movement_us as f32 / 1000., work.combat_us as f32 / 1000., work.impacts_us as f32 / 1000.,
                work.partition_us as f32 / 1000., work.vision_us as f32 / 1000.),
            format!("{} scans   {} visibility updates   {} contacts   {} heat rays   {} merges",
                work.scans, step.targets, work.contacts, work.heat_rays, work.air_merges),
            format!("Frame start {begin:.2} ms    Finish {finish:.2} ms"),
            format!("{} awake    {} sleeping    {} sight sources", step.awake,
                step.population.saturating_sub(step.awake), step.sight),
            format!("{} occupied cells    {} paths queued    {} flow fields", step.cells, step.paths, step.fields),
            format!("{} pressure fronts    {} air parcels", step.fronts, step.parcels),
            format!("{calls} draws    {meshes} meshes    {} terrain chunks", pipe.debug_last_terrain_chunks()),
        ].map(SharedString::from));
        if let Some((wait, render)) = self.last_press_ms {
            self.lines.push(format!("Last press    World wait {wait:.1} ms    Next render {render:.1} ms").into());
        }
        if let Some(peak) = worker.slowest_recent_step() {
            self.lines.push(
                format!(
                    "Late tick {}   {:.2} ms   {} scans   {} contacts   {} heat rays",
                    peak.tick,
                    peak.logic_ms + peak.pose_ms,
                    peak.work.scans,
                    peak.work.contacts,
                    peak.work.heat_rays
                )
                .into(),
            );
        }
        self.surfaces = 0;
        self.input_events = 0;
        self.input_peak = Duration::ZERO;
        self.merged_moves = 0;
        self.since = Some((now, worker.draws.surface.fresh));
    }
}

impl GeneralsGpuiHostView {
    fn begin_pointer_command(&mut self, over_viewport: bool) -> bool {
        let press = self.inspector.enabled.then(Instant::now);
        if !over_viewport && !self.acquire_command_world() {
            return false;
        }
        if let (Some(start), Some(engine)) = (press, self.engine.as_ref()) {
            // World wait measures time blocked in the event callback. The
            // separate queue row tracks delivery of deferred battlefield input.
            let wait = if over_viewport { 0. } else { start.elapsed().as_secs_f32() * 1000. };
            self.inspector.press = Some((engine.render.host_direct_visual_world_epoch, start, wait));
        }
        true
    }

    // Explicit HUD and lifecycle actions still require the live world. They
    // must never overtake a battlefield gesture waiting for its input turn.
    pub(super) fn acquire_command_world(&mut self) -> bool {
        let epoch = self.engine.as_ref().map(|engine| engine.render.host_direct_visual_world_epoch);
        if let Some(engine) = self.engine.as_mut()
            && engine.game_logic.is_simulating()
            && let Err(error) = engine.sync_sim_worker()
        {
            self.init_error = Some(error);
            return false;
        }
        self.drain_input();
        epoch == self.engine.as_ref().map(|engine| engine.render.host_direct_visual_world_epoch)
    }
}

impl Render for GeneralsGpuiHostView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let foreground = self.foreground(window, cx);
        let Some(frames) = self.portable.as_ref() else {
            return foreground;
        };
        div().relative().size_full().bg(rgba(0x000000ff))
            .children(frames.image().map(|frame| {
                gpui::img(frame).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Fill)
            }))
            .child(foreground)
            .into_any_element()
    }
}

impl GeneralsGpuiHostView {
    #[cfg(feature = "network")]
    pub(super) fn lan_loading_status(&self) -> Option<crate::live_multiplayer::LoadingStatus> {
        let engine = self.engine.as_ref()?;
        if engine.transition.current_state != super::super::GameState::Loading { return None; }
        engine.live_multiplayer.as_ref()?.loading_status()
    }

    #[cfg(feature = "network")]
    fn leave_loading_match(&mut self, cx: &mut Context<Self>) {
        if self.lan_loading_status().is_some()
            && let Some(engine) = self.engine.as_mut()
            && let Err(error) = engine.return_to_main_menu_after_match()
        {
            self.init_error = Some(error);
        }
        cx.notify();
    }

    fn foreground(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if let Some(err) = &self.init_error {
            return div()
                .size_full()
                .bg(rgba(0x09111dff))
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .child(div().w(px(500.)).max_w_full().flex().flex_col().gap_4()
                    .p_6().bg(rgba(0x101f32ff)).border_1().border_color(rgba(0x37516cff))
                    .child(div().text_xl().font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffd38aff)).child("Unable to continue"))
                    .child(div().id("session-error-detail").max_h(px(180.)).overflow_y_scroll()
                        .text_sm().text_color(rgba(0xd0dceaff))
                        .child(SharedString::from(visible_error(err).to_owned())))
                    .child(div().id("exit-failed-session").cursor_pointer().px_4().py_2()
                        .bg(rgba(0xffd38aff)).text_color(rgba(0x09111dff)).text_center()
                        .hover(|s| s.bg(rgba(0xffe2acff))).child("Exit game")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.shutdown();
                            cx.quit();
                        }))))
                .into_any_element();
        }

        if let Some(engine) = self.engine.as_ref()
            && (matches!(engine.startup.load_state, StartupLoadState::InProgress { .. })
                || (self.awaiting_main_menu && !self.menu_visible
                    && engine.transition.current_state == super::super::GameState::Menu))
        {
            return engine.startup_screen(window, self.startup_art.clone()).into_any_element();
        }

        #[cfg(feature = "network")]
        if let Some(status) = self.lan_loading_status() {
            let left = status.remaining.as_secs_f32();
            let fraction = (left / status.timeout.as_secs_f32().max(0.001)).clamp(0., 1.);
            let seconds = left.ceil() as u32;
            let accent = if seconds <= 10 { 0xff966bff } else { 0xf3c77bff };
            let deployment = self.engine.as_ref().and_then(|e| e.application.gpui_menu.as_ref())
                .and_then(|host| host.deployment.as_ref());
            let compact = f32::from(window.viewport_size().width) < 600.;
            let image = deployment.and_then(|(map, _)| map.image.as_ref());
            // Paint an opaque deployment scene. The original loading screen
            // has its own roster and should never bleed through this view.
            return div().size_full().relative().overflow_hidden().bg(rgba(0x071422ff))
                .flex().items_center().justify_center().p_4()
                .track_focus(&self.game_focus)
                .on_action(cx.listener(|view, _: &Cancel, _, cx| view.leave_loading_match(cx)))
                .children(image.map(|picture| gpui::img(picture).absolute().inset_0().size_full()
                    .object_fit(gpui::ObjectFit::Cover).opacity(0.21)))
                .child(div().absolute().inset_0().bg(gpui::linear_gradient(155.,
                    gpui::linear_color_stop(rgba(0x08192e55), 0.),
                    gpui::linear_color_stop(rgba(0x030b16f5), 1.))))
                .child(div().relative().w(px(684.)).max_w_full().max_h_full().flex()
                    .rounded_lg().overflow_hidden().border_1().border_color(rgba(0x42627eff))
                    .bg(rgba(0x0b1929ff))
                    .children(image.filter(|_| !compact).map(|picture|
                        div().relative().w(px(246.)).flex_shrink_0().overflow_hidden()
                            .child(gpui::img(picture).absolute().inset_0().size_full()
                                .object_fit(gpui::ObjectFit::Cover))))
                    .child(div().min_w(px(0.)).flex_1().flex().flex_col().gap_4().p_6()
                    .children(deployment.map(|(map, _)| div().flex().flex_col().gap_1()
                        .child(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(0xe6bc76ff)).child("LOCAL NETWORK"))
                        .child(div().text_2xl().font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgba(0xf4f8fcff)).child(map.name.clone()))))
                    .children(deployment.map(|(_, names)| div().min_h(px(0.)).flex().flex_col()
                        .id("lan-deployment-roster").overflow_y_scroll()
                        .children(names.iter().map(|(index, name)| {
                            let ready = status.loaded_slots & (1u16 << *index) != 0;
                            div().flex().flex_shrink_0().gap_3().items_center().py_2().border_b_1()
                                .border_color(rgba(0x243c52ff)).text_sm()
                                .child(div().flex_1().truncate().text_color(rgba(0xe5eff7ff)).child(name.clone()))
                                .child(div().text_color(if ready { rgba(0x78d7aeff) } else { rgba(0xb5c8daff) })
                                    .child(if ready { "Ready" } else { "Loading…" }))
                        }))))
                    .child(div().flex().items_center().justify_between().gap_3()
                        .child(div().flex().flex_col().gap_1()
                            .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgba(0xe5eff7ff)).child("Waiting for players"))
                            .child(div().text_sm().text_color(rgba(0xaac0d5ff))
                                .child(format!("{} of {} ready", status.ready, status.total))))
                        .child(div().text_xl().font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(accent)).child(format!("{}:{:02}", seconds / 60, seconds % 60))))
                    .child(div().id("leave-loading-match").tab_index(0).cursor_pointer()
                        .role(gpui::accesskit::Role::Button).aria_label("Leave game".to_string())
                        .relative().overflow_hidden().rounded_sm().border_1().border_color(rgba(0x48617aff))
                        .h(px(44.)).flex().justify_center().items_center().bg(rgba(0x16293fff))
                        .hover(|d| d.bg(rgba(0x29455fff))).focus_visible(|d| d.border_color(rgba(accent)))
                        .child(div().absolute().left_0().top_0().bottom_0().w(gpui::relative(fraction))
                            .bg(rgba((accent & 0xffffff00) | 0x30)).border_r_2().border_color(rgba(accent)))
                        .child(div().relative().text_color(rgba(0xf2f7fcff)).child("Leave game"))
                        .on_click(cx.listener(|view,_,_,cx|view.leave_loading_match(cx))))))
                .into_any_element();
        }

        if let Some(restore) = self.engine.as_mut()
            .and_then(|engine| engine.application.gpui_menu.as_mut())
            .and_then(|host| host.restore.as_mut())
        {
            return restore.render(window);
        }

        if self.menu_visible
            && let Some(menu) = &self.menu_view
        {
            if let Some(movie) = self.engine.as_ref()
                .and_then(|engine| engine.application.gpui_menu.as_ref())
                .and_then(|host| host.loading_video.render(window))
            {
                // The original prelude includes its own text, progress and portraits.
                return div().relative().size_full().child(movie).into_any_element();
            }
            return div().size_full().child(menu.clone()).into_any_element();
        }

        // Active 3D gameplay: transparent overlay forwarding all mouse/key
        // input straight to the live WGPU game view right beneath GPUI.
        // The HUD is a sibling of the battlefield. Listen in the capture
        // phase so occlusion never breaks an existing drag, even over the
        // radar. A normal hitbox leaves HUD clicks and wheel events untouched.
        let owner = cx.entity().downgrade();
        let pointer = gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                // The sibling HUD occludes the viewport over its controls.
                // Only those controls need synchronous capture. Battlefield
                // events are admitted by their actual target below.
                let down_box = hitbox.clone();
                let press = owner.clone();
                window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                    if !phase.bubble() && let Some(view) = press.upgrade()
                        && !view.update(cx, |view, _| {
                            view.begin_pointer_command(down_box.is_hovered_at(event.position, window))
                        })
                    {
                        cx.stop_propagation();
                    }
                });
                let up_box = hitbox.clone();
                let release = owner.clone();
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                    if phase.bubble() { return; }
                    let Some(view) = release.upgrade() else { return };
                    // A key pressed mid-drag suppresses GPUI hover styling,
                    // but must not move the release off the battlefield.
                    let over_viewport = up_box.is_hovered_at(event.position, window);
                    let consumed = view.update(cx, |view, _| {
                        let native = match event.button {
                            MouseButton::Left => Some(NativeButton::Left),
                            MouseButton::Right => Some(NativeButton::Right),
                            MouseButton::Middle => Some(NativeButton::Middle),
                            _ => None,
                        };
                        if let Some(button) = native.filter(|&button| view.owns_pointer(button)) {
                            if over_viewport {
                                view.accept_input(Input::Up(event.position, button));
                            } else {
                                view.finish_outside(event.position, button, window);
                            }
                            true
                        } else {
                            !over_viewport && !view.acquire_command_world()
                        }
                    });
                    if consumed { cx.stop_propagation(); }
                });
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() { return; }
                    let Some(view) = owner.upgrade() else { return };
                    let hovered = hitbox.is_hovered(window);
                    view.update(cx, |view, cx| {
                        if std::mem::replace(&mut view.pointer_on_field, hovered) != hovered || hovered { cx.notify(); }
                        if view.scripted_pointer_owns(event.position) { cx.stop_propagation(); return; }
                        // A minimap drag continues in its own HUD handler.
                        if view.radar.pan_button.is_some() && !view.acquire_command_world() {
                            cx.stop_propagation();
                            return;
                        }
                        view.accept_input(Input::Motion(event.clone(), hovered));
                    });
                });
            },
        ).absolute().inset_0().size_full();
        let mut viewport = div()
            .id("generals-live-3d-viewport")
            .key_context("GeneralsBattlefield")
            .size_full()
            .relative()
            .children(self.engine.as_ref().and_then(|engine| engine.application.gpui_menu.as_ref())
                .and_then(|host| host.surface.render(window, &host.hud)))
            .cursor(self.last_cursor)
            .track_focus(&self.game_focus)
            .child(pointer)
            .on_mouse_exit(cx.listener(|view, _: &gpui::MouseExitEvent, _, _| {
                if view.scripted_pointer_owns(Default::default()) { return; }
                view.hovered_order = None;
                view.pointer_on_field = false;
                view.accept_input(Input::Exit);
            }));
        for (button, native) in [
            (MouseButton::Left, winit::event::MouseButton::Left),
            (MouseButton::Right, winit::event::MouseButton::Right),
            (MouseButton::Middle, winit::event::MouseButton::Middle),
        ] {
            viewport = viewport
                .on_mouse_down(
                    button,
                    cx.listener(move |view, ev: &gpui::MouseDownEvent, window, cx| {
                        // A grid rebuild between press and release must never
                        // turn a production click into a battlefield order.
                        if view.engine.as_ref().filter(|e| e.native_bar_visible())
                            .and_then(|e| e.side_layout(window))
                            .is_some_and(|side| side.covers_deck(ev.position)) {
                            return;
                        }
                        view.game_focus.focus(window, cx);
                        if view.economy.open {
                            view.economy.open = false;
                            cx.notify();
                        }
                        view.accept_input(Input::Down(ev.position, native, ev.modifiers));
                    }),
                );
        }
        let viewport = viewport
            .on_pinch(cx.listener(|view, ev: &gpui::PinchEvent, _, _| {
                view.accept_input(Input::Pinch(ev.clone()));
            }))
            .on_scroll_wheel(cx.listener(|view, ev: &gpui::ScrollEvent, _, _| {
                view.accept_input(Input::Wheel(ev.clone()));
            }))
            // GPUI normally uses Tab for focus traversal. In an offline match
            // it belongs to the communicator unless a field or remap owns it.
            .capture_key_down(cx.listener(|view, ev: &gpui::KeyDownEvent, window, cx| {
                if !matches!(ev.keystroke.key.as_str(), "escape" | "tab") {
                    return;
                }
                if !view.acquire_command_world() {
                    cx.stop_propagation();
                    return;
                }
                let Some(engine) = view.engine.as_mut() else { return };
                if view.economy.open && !view.menu_visible
                    && ev.keystroke.key == "escape" && engine.native_bar_visible()
                    && !engine.control.game_client.diplomacy().is_active()
                    && !engine.control.control_bar.get_science_state().is_visible
                {
                    view.economy.open = false;
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                let mods = ev.keystroke.modifiers;
                let tab = ev.keystroke.key == "tab" && !mods.control && !mods.shift
                    && !mods.alt && !mods.platform;
                if view.menu_visible || (!tab && ev.keystroke.key != "escape")
                    || !engine.communicator_accepts_key()
                    || (!tab && !engine.control.game_client.diplomacy().is_active())
                {
                    return;
                }
                if tab {
                    let map = engine.control.game_client.meta_map();
                    let binding = engine.lookup_command_map_remap(&Key::Named(NamedKey::Tab),
                        Some(&PhysicalKey::Code(KeyCode::Tab)), false, true);
                    if !binding.as_deref().map_or_else(
                        || !map.binds_command("DIPLOMACY"),
                        |command| command.eq_ignore_ascii_case("DIPLOMACY"),
                    ) {
                        return;
                    }
                }
                if !ev.is_held {
                    if tab {
                        engine.toggle_diplomacy_panel_hotkey();
                    } else {
                        engine.dismiss_communicator();
                    }
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(|view, ev: &gpui::KeyDownEvent, window, cx| {
                let mods = ev.keystroke.modifiers;
                let inspector = mods.control && mods.shift && ev.keystroke.key.eq_ignore_ascii_case("p");
                let clipboard = (mods.control || mods.platform) && !mods.alt && !mods.shift
                    && matches!(ev.keystroke.key.as_str(), "c" | "v");
                if (inspector || clipboard) && !view.acquire_command_world() {
                    cx.stop_propagation();
                    return;
                }
                if !view.menu_visible && inspector {
                    if !ev.is_held {
                        view.inspector = Inspector { enabled: !view.inspector.enabled, ..Default::default() };
                    }
                    view.translated.insert(ev.keystroke.key.clone(), None);
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if clipboard && !ev.is_held
                    && !view.menu_visible
                    && view.held_buttons.is_empty()
                    && let Some(engine) = view.engine.as_mut()
                    && engine.with_build_plans(|plans, engine| plans.clipboard_key(engine, &ev.keystroke, cx))
                {
                    view.translated.insert(ev.keystroke.key.clone(), None);
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                view.accept_input(Input::key(&ev.keystroke, true, ev.is_held));
            }))
            .on_key_up(cx.listener(|view, ev: &gpui::KeyUpEvent, _, _| {
                view.accept_input(Input::key(&ev.keystroke, false, false));
            }))
            .on_modifiers_changed(cx.listener(|view, ev: &gpui::ModifiersChangedEvent, _, cx| {
                view.accept_input(Input::Modifiers(ev.modifiers));
                cx.notify();
            }));
        div()
            .relative()
            .size_full()
            .child(viewport)
            .when(self.engine.as_ref().is_some_and(|e| e.native_bar_visible()), |view| {
                view.children(self.squad_plights(window))
                    .children(self.factory_tools.overlay(self.engine.as_deref(), window, self.last_modifiers.alt))
                    .children(self.drag_box())
                    .children(self.native_damage(window, cx))
                    .children(self.native_notices(window, cx))
                    .children(self.native_bar(window, cx))
                    .children(self.native_radar(window, cx))
                    .children(self.native_command_grid(window, cx))
                    .children(self.build_plan_overlay(window, cx))
                    .children(self.native_observer(window, cx))
                    .children(self.production_browser(window, cx))
                    .children(self.alert_history(window, cx))
                    .children(self.chat_line(window))
                    .children(self.native_pointer(window))
            })
            .children(self.transport(window, cx))
            .map(|view| {
                #[cfg(not(target_arch = "wasm32"))]
                let view = view.children(self.last_moments(window, cx));
                view
            })
            .children(self.native_briefing(window, cx))
            .children(self.promotions(window, cx))
            .when(self.inspector.enabled && !self.inspector.lines.is_empty(), |root| {
                root.child(div().absolute().left(px(16.)).top(px(16.)).p_3().rounded_md()
                    .bg(rgba(0x08141dec)).text_color(rgba(0xc5e8faff)).text_sm()
                    .children(self.inspector.lines.iter().cloned().map(|line| div().child(line))))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_delay_counts_deliveries_and_resets_on_match_change() {
        let mut inspector = Inspector { enabled: true, ..Default::default() };
        inspector.delivered(Duration::from_millis(13));
        inspector.merged_motion();
        inspector.delivered(Duration::from_millis(3));
        assert_eq!(inspector.input_events, 2);
        assert_eq!(inspector.input_peak, Duration::from_millis(13));
        assert_eq!(inspector.merged_moves, 1);
        inspector.reset_match();
        assert!(inspector.enabled);
        assert_eq!((inspector.input_events, inspector.input_peak, inspector.merged_moves),
            (0, Duration::ZERO, 0));
    }

    #[test]
    fn session_error_preserves_causes_without_debug_frames() {
        let cause = "Could not load data\nMissing Object.ini";
        assert_eq!(visible_error(cause), cause);
        assert_eq!(visible_error(&format!("{cause}\n\nStack backtrace:\n  0: main")), cause);
    }
}
