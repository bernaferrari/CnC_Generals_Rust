//! Frame delivery from winit redraws and idle callbacks.
use super::*;

/// Keep screenshot publication alive without paying the GPU cost every logic tick.
const HEADLESS_PRESENT_INTERVAL: Duration = Duration::from_millis(250);

/// One frame clock per window. A render-only callback cannot move the
/// previous simulation start time forward.
pub(super) struct WindowFrames {
    next_capture: Instant,
    last_drive_frame_start: Option<Instant>,
    last_slow_frame_log: Option<Instant>,
    last_render_health_log: Instant,
    slow: SlowFrames,
}

#[derive(Default)]
struct SlowFrames {
    count: u32,
    frame: Duration,
    ww3d: Duration,
    update: Duration,
    render: Duration,
}

impl WindowFrames {
    pub(super) fn new() -> Self {
        Self {
            next_capture: Instant::now(),
            last_drive_frame_start: None,
            last_slow_frame_log: None,
            last_render_health_log: Instant::now(),
            slow: SlowFrames::default(),
        }
    }

    fn observe(
        &mut self,
        engine: &CnCGameEngine,
        HostFrameUpdate {
            frame_started,
            ww3d_elapsed,
            update_elapsed,
        }: HostFrameUpdate,
        render_elapsed: Duration,
    ) {
        let frame_elapsed = frame_started.elapsed();
        if frame_elapsed >= Duration::from_millis(120) {
            self.slow.count = self.slow.count.saturating_add(1);
            self.slow.frame = self.slow.frame.max(frame_elapsed);
            self.slow.ww3d = self.slow.ww3d.max(ww3d_elapsed);
            self.slow.update = self.slow.update.max(update_elapsed);
            self.slow.render = self.slow.render.max(render_elapsed);
        }
        if frame_elapsed >= Duration::from_millis(300) {
            let should_log = self
                .last_slow_frame_log
                .is_none_or(|last| frame_started.duration_since(last) >= Duration::from_secs(1));
            if should_log {
                warn!(
                    "Severe slow frame {:?} in {:?} (ww3d={:?}, update={:?}, render={:?}, startup_progress={:.0}%)",
                    frame_elapsed,
                    engine.get_state(),
                    ww3d_elapsed,
                    update_elapsed,
                    render_elapsed,
                    engine.startup.last_reported_progress * 100.0
                );
                self.last_slow_frame_log = Some(frame_started);
            }
        }
        if frame_started.duration_since(self.last_render_health_log) >= Duration::from_secs(5) {
            if self.slow.count == 0 {
                info!(
                    "Render health: ok (state={:?}, render_items={}, no slow frames >120ms in last 5s, startup_progress={:.0}%)",
                    engine.get_state(),
                    engine.render.render_pipeline.debug_render_item_count(),
                    engine.startup.last_reported_progress * 100.0
                );
            } else {
                info!(
                    "Render health: slow_frames={} peak={:?} (ww3d_peak={:?}, update_peak={:?}, render_peak={:?}, state={:?}, render_items={}, startup_progress={:.0}%)",
                    self.slow.count,
                    self.slow.frame,
                    self.slow.ww3d,
                    self.slow.update,
                    self.slow.render,
                    engine.get_state(),
                    engine.render.render_pipeline.debug_render_item_count(),
                    engine.startup.last_reported_progress * 100.0
                );
            }
            self.slow = SlowFrames::default();
            self.last_render_health_log = frame_started;
        }
    }

    fn finish_headless(&mut self, now: Instant, capture: bool, filming: bool) -> Instant {
        if capture {
            self.next_capture = now + HEADLESS_PRESENT_INTERVAL;
        }
        if filming {
            now
        } else {
            now + HEADLESS_LOGIC_INTERVAL
        }
    }
}

impl LiveWindow {
    pub(super) fn redraw(
        &mut self,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        self.refresh_iconic_state();
        let now = Instant::now();
        if host.headless {
            if now >= host.next_redraw_at {
                self.headless_frame(now, target, host)?;
            }
            // Hidden windows can stop receiving AboutToWait without a redraw.
            self.window.request_redraw();
        } else if self.minimized {
            self.iconic_frame(target, host)?;
        } else if now >= host.next_redraw_at {
            self.visible_frame(target, host)?;
        }
        Ok(())
    }

    pub(super) fn about_to_wait(
        &mut self,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        let now = Instant::now();
        if now >= host.next_redraw_at {
            #[cfg(gpui_menu_native)]
            self.engine.tick_gpui_menu()?;
            self.refresh_iconic_state();
            // As in GameEngine::execute, pump the engine here even when the
            // platform stops delivering redraws while unfocused.
            if host.headless {
                self.headless_frame(now, target, host)?;
                self.window.request_redraw();
            } else if host.smoke_test || self.loading() {
                self.drive(target, host, false)?;
                if host.smoke_test && self.engine.is_quitting() {
                    target.exit();
                    return Ok(());
                }
                host.next_redraw_at = now + POLL_INTERVAL;
                if !host.smoke_test {
                    self.window.request_redraw();
                }
            } else if self.minimized {
                self.iconic_frame(target, host)?;
                host.next_redraw_at = now + POLL_INTERVAL;
            } else {
                self.visible_frame(target, host)?;
                self.window.request_redraw();
            }
        }
        // Keep menu and diagnostic hosts responsive after focus loss on macOS.
        #[cfg(gpui_menu_native)]
        let menu_open = self
            .engine
            .application
            .gpui_menu
            .as_ref()
            .is_some_and(|menu| menu.is_open());
        #[cfg(not(gpui_menu_native))]
        let menu_open = false;
        let uncapped = !host.headless
            && !host.smoke_test
            && !self.minimized
            && self.engine.live_present_interval().is_none();
        host.schedule(target, self.loading() || menu_open || uncapped);
        Ok(())
    }

    fn headless_frame(
        &mut self,
        now: Instant,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        let capture = now >= self.frames.next_capture || self.engine.golden_movie_rolls();
        self.drive(target, host, capture)?;
        host.next_redraw_at =
            self.frames
                .finish_headless(Instant::now(), capture, self.engine.golden_movie_rolls());
        Ok(())
    }

    fn iconic_frame(
        &mut self,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        if should_keep_logic_running_while_iconic(self.engine.presentation_or_live_game_mode()) {
            self.drive(target, host, false)?;
        }
        Ok(())
    }

    fn visible_frame(
        &mut self,
        target: &ActiveEventLoop,
        host: &mut WindowHost,
    ) -> Result<(), String> {
        // The wait budget includes this frame's update and draw.
        let started = Instant::now();
        self.drive(target, host, true)?;
        host.next_redraw_at = self.engine.window_deadline(started);
        Ok(())
    }

    fn drive(
        &mut self,
        elwt: &ActiveEventLoop,
        host: &mut WindowHost,
        render_frame: bool,
    ) -> Result<(), String> {
        let engine = &mut self.engine;
        if let Some(bridge) = &mut host.bridge {
            bridge.process_commands(engine)?;
        }
        let started = Instant::now();
        let film = engine.golden_movie_step();
        let update = film.unwrap_or_else(|| engine.begin_window_frame(started, render_frame));
        let timing = if update {
            let timing = engine.drive_frame_update(&mut self.frames.last_drive_frame_start)?;
            if matches!(engine.get_state(), GameState::InGame)
                && let Some(bridge) = &mut host.bridge
            {
                bridge.note_update_cpu(timing.update_elapsed);
            }
            timing
        } else {
            HostFrameUpdate {
                frame_started: started,
                ww3d_elapsed: Duration::ZERO,
                update_elapsed: Duration::ZERO,
            }
        };
        let render_started = Instant::now();
        if render_frame
            && (host.headless || film.is_some() || engine.clock.render_limit.due(started))
            && engine.should_present_w3d_frame()
        {
            self.present(host)?;
        }
        let engine = &mut self.engine;
        let render_elapsed = render_started.elapsed();
        let update_elapsed = timing.update_elapsed;
        self.frames.observe(engine, timing, render_elapsed);
        if should_exit_for_smoke_test(
            host.smoke_test,
            engine.get_state(),
            engine.startup.last_reported_progress,
            engine.is_state_change_pending(GameState::Exiting),
        ) {
            info!("Smoke test reached main menu; exiting successfully");
            engine.transition_to_state(GameState::Exiting)?;
            elwt.exit();
            return Ok(());
        }

        host.publish_frame(engine, update_elapsed, render_elapsed);
        Ok(())
    }

    fn present(&mut self, host: &mut WindowHost) -> Result<(), String> {
        let engine = &mut self.engine;
        engine.golden_movie_before_draw();
        if !engine.render_window_frame(|engine| engine.resize(self.window.inner_size()))? {
            return Ok(());
        }
        engine.golden_after_present();
        if !host.headless
            && let Some(bridge) = &mut host.bridge
            && let Some(output) = engine.render.render_pipeline.last_window_frame_output()
        {
            bridge.note_windowed_gpu_frame(output);
        }
        Ok(())
    }
}

impl WindowHost {
    fn publish_frame(
        &mut self,
        engine: &mut CnCGameEngine,
        update_elapsed: Duration,
        render_elapsed: Duration,
    ) {
        if let Some(bridge) = &mut self.bridge {
            let period = if self.headless {
                None
            } else {
                engine.clock.render_limit.period()
            };
            let snapshot = engine.frame_status_snapshot(
                update_elapsed.as_secs_f32() * 1000.0,
                render_elapsed.as_secs_f32() * 1000.0,
                period,
            );
            bridge.publish_runtime(&engine.render.ww3d, &snapshot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logic_only_wakes_do_not_postpone_the_next_capture() {
        let mut frames = WindowFrames::new();
        let now = Instant::now();
        let next = frames.finish_headless(now, true, false);
        assert_eq!(next, now + HEADLESS_LOGIC_INTERVAL);
        assert_eq!(
            frames.finish_headless(next, false, false),
            next + HEADLESS_LOGIC_INTERVAL
        );
        assert_eq!(frames.next_capture, now + HEADLESS_PRESENT_INTERVAL);
        assert_eq!(frames.finish_headless(next, true, true), next);
        assert_eq!(frames.next_capture, next + HEADLESS_PRESENT_INTERVAL);
    }
}
