//! Per-frame host orchestration, menu event draining, and restore gating.
mod admission;
mod presentation;
mod window;

use super::*;
use FrameEnd::{Failed, Stop, Wait};
use std::ops::ControlFlow::{self, Break, Continue};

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

/// Only GPUI events can be deferred without first collecting the worker.
/// Keep the original runtime line intact for the engine's argument parser.
#[derive(Debug, PartialEq)]
enum FrameCommand<'a> {
    Pointer(&'a str),
    Key(&'a str),
    Quickload(&'a str),
    World(&'a str),
}

impl<'a> FrameCommand<'a> {
    fn classify(line: &'a str) -> Self {
        let mut parts = line.splitn(2, '|');
        let name = parts.next().unwrap_or_default();
        match (name, parts.next()) {
            ("gpui_pointer", Some(args)) => Self::Pointer(args),
            ("gpui_key", Some(key)) => Self::Key(key),
            _ if name.trim().eq_ignore_ascii_case("quickload") => Self::Quickload(line),
            _ => Self::World(line),
        }
    }

    fn needs_world(&self) -> bool {
        matches!(self, Self::World(_) | Self::Quickload(_))
    }
}

// Shell.cpp:448-475 posts a clear when the startup shell map is disabled.
// A direct launch bypasses the menu interaction that normally lets this
// command reach GameLogic. The clear can also be waiting for the host
// after the logic cursor has consumed its input batch.
fn direct_map_waits_for_clear(
    stream: &game_engine::common::message_stream::MessageStream,
    pending: &crate::command_system::ReplayPendingState,
) -> bool {
    use game_engine::common::message_stream::GameMessageType;
    pending.deferred_clear_pending()
        || pending.receiving_clear_command_pending()
        || stream
            .get_messages()
            .iter()
            .any(|msg| matches!(msg.get_type(), GameMessageType::ClearGameData))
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
    let ack_start = quickload_received.map(|received| (received, Instant::now()));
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

/// Wait yields to the next paint without running the remaining stages.
/// Only Stop or a fatal error ends the window's timer.
enum FrameEnd {
    Wait,
    Stop,
    Failed(String),
}

type FrameStep<T = ()> = ControlFlow<FrameEnd, T>;

struct RenderTarget {
    window: PhysicalSize<u32>,
    surface: PhysicalSize<u32>,
}

struct DrawReport {
    presented: bool,
    elapsed_ms: Option<f32>,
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

    fn dispatch_pending_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FrameStep<bool> {
        // drive_frame_update can submit as well as collect. Run all earlier
        // input before either a submission or an explicit host command.
        self.drain_input();
        let lines = self
            .runtime_bridge
            .as_mut()
            .map(|bridge| bridge.drain_commands())
            .unwrap_or_default();
        let commands: Vec<_> = lines
            .iter()
            .map(|line| FrameCommand::classify(line))
            .collect();
        // Measure from command receipt, including any in-flight worker tick.
        let quickload_received = (!commands.is_empty()
            && crate::save_load::load_profile::enabled()
            && commands
                .iter()
                .any(|cmd| matches!(cmd, FrameCommand::Quickload(_))))
        .then(Instant::now);
        // The entire batch crosses one worker barrier before build plans run.
        if commands.iter().any(FrameCommand::needs_world) && !self.acquire_command_world() {
            cx.notify();
            return Break(if self.init_error.is_some() {
                Stop
            } else {
                Wait
            });
        }
        if let Some(received) = quickload_received {
            log::debug!(target: "quickload", "phase=worker_handoff us={}", received.elapsed().as_micros());
        }
        self.dispatch_frame_commands(commands, quickload_received, window, cx)
    }

    fn dispatch_frame_commands(
        &mut self,
        commands: Vec<FrameCommand<'_>>,
        quickload_received: Option<Instant>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FrameStep<bool> {
        let Some(engine) = self.engine.as_mut() else {
            return Break(Stop);
        };
        let collecting = engine.game_logic.is_simulating();
        if !collecting {
            engine.with_build_plans(|plans, engine| plans.run_schedule(engine));
        }
        // The same opt-in, per-process test channel as the Winit host.
        // A normal GPUI session neither polls files nor builds snapshots.
        if let Some(bridge) = self.runtime_bridge.as_mut() {
            for command in commands {
                let (command, received) = match command {
                    FrameCommand::Pointer(args) => {
                        if let Some(pointer) =
                            host_input::probe_pointer(args, window.viewport_size())
                        {
                            self.scripted = Some((Instant::now(), pointer.position));
                            window.defer(cx, move |window, cx| pointer.dispatch(window, cx));
                        }
                        continue;
                    }
                    FrameCommand::Key(key) => {
                        let key = host_input::probe_key(key);
                        window.defer(cx, move |window, cx| {
                            window.dispatch_keystroke(key, cx);
                        });
                        continue;
                    }
                    FrameCommand::Quickload(line) => (line, quickload_received),
                    FrameCommand::World(line) => (line, None),
                };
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
                        return Break(Wait);
                    }
                    if matches!(
                        command,
                        "probe_skirmish_crowd" | "probe_nuclear_crowd" | "probe_extreme_crowd"
                    ) {
                        engine.host.last_gameplay_cmd =
                            crowd_probe::crowd_probe(engine, command, probe);
                        if engine.host.last_gameplay_cmd.starts_with("crowd_ready:") {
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
                            engine.host.last_gameplay_cmd = "crowd_requires_local_skirmish".into();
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
                apply_and_publish_command(
                    engine,
                    bridge,
                    command,
                    received,
                    &mut self.pending_quickload,
                );
                if let Some(probe) = self.crowd_probe.as_ref() {
                    let report = probe.active.then(|| self.budget_monitor.report());
                    probe.append_status(report.as_ref());
                }
            }
            bridge.flush_capture(engine);
        }

        Continue(collecting)
    }

    pub(super) fn step_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.advance_frame(window, cx) {
            Continue(()) | Break(Wait) => true,
            Break(Stop) => false,
            Break(Failed(error)) => {
                if let Some(probe) = &self.crowd_probe {
                    probe.report_frame_failure(&error);
                }
                self.init_error = Some(error);
                cx.notify();
                false
            }
        }
    }

    fn advance_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FrameStep {
        let target = self.sync_window(window, cx)?;
        self.advance_startup(cx)?;
        let restoring = self.advance_restore(window, cx)?;
        self.admit_map_or_menu(restoring, cx)?;

        let started = Instant::now();
        let (projection, update_ms) = self.update_world(started, window, cx)?;
        self.apply_projection(projection, window, cx)?;
        let draw = self.draw_world(started, target, restoring, window, cx)?;
        self.publish_diagnostics(&draw, update_ms)?;
        self.resume_simulation()?;
        self.finish_presentation(window, cx, restoring, draw.presented)?;
        self.update_cursor(cx);
        Continue(())
    }

    fn update_world(
        &mut self,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FrameStep<(MenuProjection, f32)> {
        let collecting = self.dispatch_pending_input(window, cx)?;
        let mut update_ms = 0.;
        let Some(engine) = self.engine.as_mut() else {
            return Break(Stop);
        };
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
            && engine
                .application
                .gpui_menu
                .as_ref()
                .is_some_and(|host| host.hud_enabled))
        .then_some(engine.render.host_direct_visual_world_epoch);
        if let Some(renderer) = engine.control.game_client.ui_renderer_mut() {
            renderer.set_screen_hud_projection(hud_world);
        }
        if (engine.begin_window_frame(started, true) || engine.game_logic.is_simulating())
            && let Err(err) = engine.drive_frame_update(&mut self.last_frame_start)
        {
            error!("Engine update failed: {err}");
            return Break(Failed(err));
        }
        // A completed tick has already replayed receipts and published
        // its frame. Dispatch queued input before another tick can start.
        self.drain_input();
        let Some(engine) = self.engine.as_mut() else {
            return Break(Stop);
        };
        if collecting && !engine.game_logic.is_simulating() {
            engine.sync_hud_position();
            engine.with_build_plans(|plans, engine| plans.run_schedule(engine));
            engine.update_replay_timeline();
        }
        if restore_waiting(engine) {
            cx.notify();
            return Break(Wait);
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
        Continue((projection, update_ms))
    }

    fn enter_main_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FrameStep {
        // Test hosts can admit a map as soon as startup catalogs
        // exist, before creating or painting the first menu.
        if self.awaiting_main_menu
            && self.runtime_bridge.is_some()
            && let Ok(map) = std::env::var("GENERALS_PROBE_DIRECT_MAP")
            && let Some(engine) = self.engine.as_mut()
        {
            if direct_map_waits_for_clear(
                engine.host_message_stream(),
                &engine.game_logic.timing.replay_pending,
            ) {
                cx.notify();
                return Break(Wait);
            }
            self.awaiting_main_menu = false;
            let command = format!("queue_new_game|mode=skirmish|faction=USA|map={map}");
            if let Err(error) = engine.sync_sim_worker() {
                error!("SimWorker sync failed: {error}");
                return Break(Failed(error));
            }
            if let Err(error) = engine.apply_runtime_host_command(&command) {
                self.init_error = Some(format!("Direct skirmish failed {error}"));
                return Break(Stop);
            }
            cx.notify();
            return Break(Wait);
        }
        self.awaiting_main_menu = false;
        if let Some(art) = self.startup_art.take() {
            let _ = window.drop_image(art);
        }
        Continue(())
    }

    fn apply_projection(
        &mut self,
        projection: MenuProjection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FrameStep {
        #[cfg(feature = "network")]
        if self.lan_loading_status().is_some() {
            if !self.game_focus.is_focused(window) {
                self.game_focus.focus(window, cx);
            }
            self.menu_visible = false;
            self.menu_view = None;
            cx.notify();
            return Break(Wait);
        }

        let was_visible = self.menu_visible;
        match projection {
            MenuProjection::Active(screen) => {
                if screen.layout == "mainmenu.wnd" {
                    self.enter_main_menu(window, cx)?;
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
        Continue(())
    }

    /// Submit only after rendering and probe checkpoints have consumed the
    /// completed world. The worker can then overlap the next presentation.
    fn resume_simulation(&mut self) -> FrameStep {
        let Some(engine) = self.engine.as_mut() else {
            return Break(Stop);
        };
        if engine.game_logic.is_simulating() {
            return Continue(());
        }
        let ready = self.input.is_empty()
            && engine.async_full_tick_eligible()
            && engine.can_retain_scene()
            && !engine
                .simulation
                .sim_worker
                .as_ref()
                .is_some_and(|worker| worker.is_in_flight());
        if !ready {
            if let Err(error) = engine.recover_sim_worker_logic() {
                error!("SimWorker recover failed: {error}");
                return Break(Failed(error));
            }
            return Continue(());
        }
        let dt = if let Some(step) = engine.clock.fixed_logic_step {
            step.as_secs_f32()
        } else if engine
            .sim_tick_due_with_lead(Instant::now(), super::super::sim_worker::PRESENT_LEAD)
        {
            generals_sim::time::LOGIC_FRAME_TIMESTEP
        } else {
            return Continue(());
        };
        if let Err(error) = engine.start_worker_frame(dt) {
            error!("SimWorker TickAndPublish submit failed: {error}");
            return Break(Failed(error));
        }
        Continue(())
    }
}

fn restore_waiting(engine: &CnCGameEngine) -> bool {
    engine
        .application
        .gpui_menu
        .as_ref()
        .and_then(|host| host.restore.as_ref())
        .is_some_and(|restore| restore.waiting())
}

#[cfg(test)]
mod tests {
    use super::{WindowFrameOutput::*, restore_frame_visible};

    #[test]
    fn synthetic_input_defers_to_gpui_but_commands_require_the_world() {
        use super::FrameCommand::{self, *};

        let events = ["gpui_pointer|move|1", "gpui_key|quickload"].map(FrameCommand::classify);
        assert_eq!(events, [Pointer("move|1"), Key("quickload")]);
        assert!(!events.iter().any(FrameCommand::needs_world));

        let load = " QuickLoad |slot=quicksave";
        let mixed = ["gpui_key|escape", load, "probe_crowd_digest"].map(FrameCommand::classify);
        assert_eq!(
            mixed,
            [Key("escape"), Quickload(load), World("probe_crowd_digest")]
        );
        assert!(mixed.iter().any(FrameCommand::needs_world));
        assert!(FrameCommand::classify("quickload").needs_world());
        for line in [
            "gpui_key",
            "GPUI_POINTER|move",
            "quicksave",
            "quickload_extra",
        ] {
            assert_eq!(FrameCommand::classify(line), World(line));
            assert!(FrameCommand::classify(line).needs_world());
        }
    }

    #[test]
    fn direct_start_cannot_overtake_the_shell_clear_at_any_handoff() {
        use game_engine::common::message_stream::{GameMessage, GameMessageType, MessageStream};
        let mut stream = MessageStream::new();
        let mut pending = crate::command_system::ReplayPendingState::default();
        let peer = crate::command_system::ReplayPendingState::default();
        stream.append_message(GameMessageType::ClearGameData);
        assert!(super::direct_map_waits_for_clear(&stream, &pending));
        stream.consume_messages(|_| true);
        pending.receive_client_messages(vec![GameMessage::new(GameMessageType::ClearGameData)]);
        assert!(super::direct_map_waits_for_clear(&stream, &pending));
        assert!(!super::direct_map_waits_for_clear(&stream, &peer));
        assert!(pending.receiving_clear_command_pending());
        pending.clear();
        pending.defer_lifecycle_message(GameMessage::new(GameMessageType::ClearGameData));
        assert!(super::direct_map_waits_for_clear(&stream, &pending));
        assert_eq!(pending.take_lifecycle_messages_owned().len(), 1);
        assert!(!super::direct_map_waits_for_clear(&stream, &pending));
    }

    #[test]
    fn quickload_ack_waits_for_its_own_first_visible_frame() {
        use super::QuickloadPresentation;

        let now = std::time::Instant::now();
        let mut pending = Some(QuickloadPresentation {
            epoch: 7,
            received: now,
            acknowledged: now,
        });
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
