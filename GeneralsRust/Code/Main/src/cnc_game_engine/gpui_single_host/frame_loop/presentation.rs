//! Draw the admitted world, publish measurements, and retire visible previews.
use super::*;

impl GeneralsGpuiHostView {
    pub(super) fn draw_world(
        &mut self,
        started: Instant,
        target: RenderTarget,
        restoring: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FrameStep<DrawReport> {
        let Some(engine) = self.engine.as_mut() else {
            return Break(Stop);
        };
        // The replay card is projected before admission, while skirmish
        // waits for the resolved roster. Give both thumbnails a paint.
        if engine
            .application
            .gpui_menu
            .as_ref()
            .is_some_and(|host| host.prepared_map.is_some())
            || (self.menu_visible
                && engine
                    .transition
                    .pending_match_start
                    .as_ref()
                    .is_some_and(|start| {
                        start.request.mode == crate::cnc_game_engine::GameMode::Replay
                    }))
        {
            self.deployment_paint = Some(Instant::now());
            cx.notify();
            return Break(Wait);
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
                !restoring
                    && !self.menu_visible
                    && engine.transition.current_state == crate::cnc_game_engine::GameState::InGame,
            );
            if let Err(err) = engine.render() {
                warn!("Engine render failed: {err:#}");
                match err.downcast_ref::<ww3d_gpu::GpuError>() {
                    Some(ww3d_gpu::GpuError::SurfaceLost) => {
                        engine.resize_with_surface(target.window, Some(target.surface));
                    }
                    Some(ww3d_gpu::GpuError::OutOfMemory) => {
                        return Break(Failed(format!("{err:#}")));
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
        Continue(DrawReport {
            presented,
            elapsed_ms: render_elapsed_ms,
        })
    }

    pub(super) fn publish_diagnostics(&mut self, draw: &DrawReport, update_ms: f32) -> FrameStep {
        let Some(engine) = self.engine.as_mut() else {
            return Break(Stop);
        };
        if let (Some(bridge), Some(render_ms)) = (self.runtime_bridge.as_mut(), draw.elapsed_ms) {
            if draw.presented
                && let Some(output) = engine.render.render_pipeline.last_window_frame_output()
            {
                bridge.note_windowed_gpu_frame(output);
            }
            let status_start = Instant::now();
            let mut snapshot = engine.runtime_host_status_snapshot();
            snapshot.status_build_ms = status_start.elapsed().as_secs_f32() * 1000.;
            snapshot.host_update_ms = update_ms;
            snapshot.host_render_ms = render_ms;
            snapshot.present_period_ms = engine
                .clock
                .render_limit
                .period()
                .map(|p| p.as_secs_f32() * 1000.);
            if let Some(probe) = self.crowd_probe.as_mut() {
                if !probe.active
                    && let Some((trigger_frame, _)) = probe.auto_trigger.as_ref()
                    && engine
                        .last_presentation_frame
                        .as_ref()
                        .is_some_and(|p| p.frame.0 >= *trigger_frame)
                    && let Err(error) = engine.sync_sim_worker()
                {
                    return Break(Failed(error));
                }
                if !probe.active
                    && !engine.game_logic.is_simulating()
                    && let Some((trigger_frame, _)) = probe.auto_trigger.as_ref()
                    && crowd_probe::crowd_probe_allowed(engine)
                    && engine.host_game_logic().get_frame() >= *trigger_frame
                    && let Some((_, command)) = probe.auto_trigger.take()
                {
                    engine.host.last_gameplay_cmd =
                        crowd_probe::crowd_probe(engine, &command, probe);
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
        Continue(())
    }

    pub(super) fn finish_presentation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        restoring: bool,
        presented: bool,
    ) -> FrameStep {
        let Some(engine) = self.engine.as_mut() else {
            return Break(Stop);
        };
        if let Some(frames) = self.portable.as_mut() {
            match frames.update(
                window,
                engine.render.host_direct_visual_world_epoch,
                &engine.render.ww3d,
                presented,
            ) {
                Ok(true) => cx.notify(),
                Ok(false) => {}
                Err(error) => {
                    error!("GPUI compositor failed: {error}");
                    return Break(Failed(error));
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
        if restoring
            && frame_visible
            && let Some(restore) = engine
                .application
                .gpui_menu
                .as_mut()
                .and_then(|host| host.restore.take())
        {
            restore.retire(window);
            cx.notify();
        }
        if let Some(host) = engine.application.gpui_menu.as_mut()
            && host
                .surface
                .finish(window, !self.menu_visible && host.hud_enabled)
        {
            cx.notify();
        }
        if engine.is_quit_requested()
            || engine.transition.current_state == crate::cnc_game_engine::GameState::Exiting
        {
            self.shutdown();
            cx.quit();
            return Break(Stop);
        }
        Continue(())
    }
}
