#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

mod window;
pub use window::run_cnc_game_with_archive_images;

/// C++ `GameEngine.h:13` `DEFAULT_MAX_FPS` — execute present cap, not logic Hz.
pub(super) const DEFAULT_MAX_FPS: u32 = 45;
/// Original execute-only interval before W3DDisplay applies its draw wait.
/// C++ `GameEngine::execute` (`GameEngine.cpp:856-857`) uses
/// `DWORD limit = (1000.0f/m_maxFPS)-1` after `m_maxFPS = DEFAULT_MAX_FPS`
/// (`GameEngine.cpp:271`). This is the windowed present/execute cap only;
/// logic stays 30 Hz (`HEADLESS_LOGIC_INTERVAL` / `LOGICFRAMES_PER_SECOND`).
pub(super) const FRAME_INTERVAL: Duration =
    Duration::from_micros(1_000_000 / DEFAULT_MAX_FPS as u64);
/// Headless logic: ~30 Hz fixed step without waiting on GPU present.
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

/// Winit and GPUI own different resize targets but share presentation failure policy.
fn render_result(result: Result<()>, recover: impl FnOnce()) -> Result<bool, String> {
    let Err(error) = result else { return Ok(true) };
    warn!("Engine render failed: {error:#}");
    match error.chain().find_map(|cause| cause.downcast_ref::<ww3d_gpu::GpuError>()) {
        Some(ww3d_gpu::GpuError::SurfaceLost) => recover(),
        Some(ww3d_gpu::GpuError::OutOfMemory) => return Err(format!("{error:#}")),
        _ => {}
    }
    Ok(false)
}

impl CnCGameEngine {
    pub(super) fn render_window_frame(&mut self, recover: impl FnOnce(&mut Self)) -> Result<bool, String> {
        render_result(self.render(), || recover(self))
    }

    /// A published tick may still be waiting for a draw deadline. Keep
    /// ownership on the host until the renderer has built its matching scene.
    #[cfg(feature = "game_client")]
    pub(super) fn can_retain_scene(&self) -> bool {
        self.last_presentation_frame.as_deref()
            .is_some_and(|frame| self.render.render_pipeline.has_collected_scene(frame))
    }

    pub(super) fn async_full_tick_eligible(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            self.game_logic.can_dispatch_retained_draws()
                && self.full_tick_requested()
                && !self.planning_frozen()
                && !self.presentation_or_boot_in_replay_game()
                && self.presentation_or_boot_visual_speed() == 1.
                && self.modern_setting("ModernSpeed", 100) == 100
                && self.transition.current_state == GameState::InGame
                && !self.pause.game_paused
                && self.published_render_meta().is_some()
                && self.last_presentation_frame.as_ref().is_some_and(|p| !p.fow_shell_bypass)
                && self.replay.seek_target.is_none()
                && self.host.golden_capture.is_none()
                && self.live_multiplayer.is_none()
                // A skirmish speed override changes the number of original
                // steps per second. The fixed-rate worker can only drive a
                // normal-speed window. Explicit non-window runners own dt.
                && (self.clock.fixed_logic_step.is_some()
                    || self.host.headless
                    || self.clock.render_limit.worker_matches_window(
                        self.render.host_direct_visual_world_epoch,
                        self.window_tick_period(),
                    ))
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }

    /// The update half of one C++ `GameEngine::execute` iteration
    /// (GameEngine.cpp:732-752, 856-866): WW3D clock, radar, audio, then the
    /// client/logic update. Shared by the windowed run loop and every engine
    /// of a multi-instance host so both drive the same frame order.
    pub(super) fn drive_frame_update(
        &mut self,
        last_drive_frame_start: &mut Option<Instant>,
    ) -> std::result::Result<HostFrameUpdate, String> {
        let frame_started = Instant::now();
        // Full decoupled 30 Hz mode: poll `SimWorker` without blocking so Main
        // keeps rendering interpolated 60–120 Hz frames while the tick executes.
        #[cfg(feature = "game_client")]
        if self.game_logic.is_simulating() {
            let _ = self.poll_sim_worker_tick()?;
            if self.game_logic.is_simulating() {
                // The worker still owns the match. Only the previous frame is available.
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
            self.finish_worker_frame(visual_dt)?;
            return Ok(HostFrameUpdate {
                frame_started,
                ww3d_elapsed: Duration::ZERO,
                update_elapsed: update_started.elapsed(),
            });
        }
        // Prevent fast `<33ms` ticks from falling back to a synchronous
        // `GameLogic` tick on Main while full decoupled mode is eligible.
        #[cfg(feature = "game_client")]
        if self.async_full_tick_eligible() {
            if !self.can_retain_scene()
                || (self.clock.fixed_logic_step.is_none() && !self.sim_tick_due(frame_started))
            {
                return Ok(HostFrameUpdate {
                    frame_started,
                    ww3d_elapsed: Duration::ZERO,
                    update_elapsed: frame_started.elapsed(),
                });
            }
            let dt = self
                .clock.fixed_logic_step
                .map_or(generals_sim::time::LOGIC_FRAME_TIMESTEP, |s| s.as_secs_f32());
            self.start_worker_frame(dt)?;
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
                let mut ww3d = self.render.ww3d.lock();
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
        let fixed_logic_step = self.clock.fixed_logic_step;
        let frame_timing = frame_timing.map(|mut timing| {
            // A frozen capture deliberately has zero elapsed game time.
            if self.golden_frame_frozen() {
                return timing;
            }
            if let Some(step) = fixed_logic_step {
                timing.delta_time = step;
                return timing;
            }
            if let Some(prev_start) = *last_drive_frame_start {
                let true_elapsed = frame_started.duration_since(prev_start);
                if self.clock.render_limit.paced() {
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
        self.sync_radar_quiet_state()?;
        // C++ GameEngine::update (GameEngine.cpp:732-752):
        // VERIFY_CRC → TheRadar->UPDATE() → TheAudio->UPDATE() →
        // TheGameClient->UPDATE() → propagateMessages → … →
        // TheGameLogic->UPDATE().
        self.host_update_the_radar();
        self.host_update_the_audio();
        if let Some(timing) = frame_timing {
            self.update_with_timing(&timing)?;
        } else {
            self.update_with_frame_clock()?;
        }

        let update_elapsed = update_started.elapsed();
        Ok(HostFrameUpdate {
            frame_started,
            ww3d_elapsed,
            update_elapsed,
        })
    }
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
    pub(super) fn sync_radar_quiet_state(&mut self) -> Result<(), String> {
        // Admit the app's presentation control into this specific session.
        #[cfg(feature = "game_client")]
        let client_quiet = self
            .control
            .game_client
            .in_game_ui_subsystem()
            .ok_or("Radar update requires the receiving InGameUI")?
            .is_client_quiet();
        #[cfg(not(feature = "game_client"))]
        let client_quiet = false;
        self.host_game_logic_mut()
            .set_radar_client_quiet(client_quiet);
        Ok(())
    }

    /// C++ `GameEngine::update` (`GameEngine.cpp:732`) `TheRadar->UPDATE()`.
    pub(super) fn host_update_the_radar(&mut self) {
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            admit_radar_presentations(&mut self.game_logic, ui.take_radar_acknowledgments());
        }
        // C++ W3DRadar::refreshTerrain after WorldHeightMap tiles arrive.
        // Source tiles may hydrate after newMap's first black band admit.
        #[cfg(feature = "game_client")]
        {
            let colors_gen = self.render.render_pipeline.radar_terrain_colors_generation();
            if colors_gen != self.render.render_pipeline.radar_terrain_colors_admitted_generation {
                let logic = self.game_logic.host_mut();
                let colors = self
                    .render.render_pipeline
                    .frozen_radar_terrain_colors(logic.radar());
                if colors.iter().any(Option::is_some)
                    && logic.admit_radar_terrain_colors(colors, logic.radar_water_color())
                {
                    self.render.render_pipeline.radar_terrain_colors_admitted_generation = colors_gen;
                }
            }
        }
        let frame = self.game_logic.timing.frame;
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
        let shroud_handle = self.game_logic.services.world_services.shroud().clone();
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
            if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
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
        self.render.presentation_defer.next_frame_unseen = unseen;
    }

    pub(super) fn should_present_w3d_frame(&self) -> bool {
        self.application.native_display.should_present()
    }

    pub(super) fn begin_window_frame(&mut self, now: Instant, visible: bool) -> bool {
        let cadence = visible.then(|| self.window_tick_period()).flatten()
            .map(|period| (self.render.host_direct_visual_world_epoch, period));
        let planning_frozen = self.planning_frozen();
        let tick = self.clock.render_limit.begin_window(
            now, cadence, planning_frozen, &mut self.simulation.next_sim_tick_at,
        );
        // Async tracking captures its eye in finish_worker_frame, when the
        // new pose arrives. A scheduling wake alone has no new camera pose.
        if tick && !self.game_logic.is_simulating() && !self.async_full_tick_eligible() {
            self.clock.render_limit.begin_camera_tick(self.game_logic.view.session_view.camera.camera_position);
        }
        tick
    }

    pub(super) fn window_deadline(&self, started: Instant) -> Instant {
        self.clock.render_limit.wake().unwrap_or_else(|| {
            execute_wait_deadline(started, self.live_present_interval())
        })
    }

    // A render-only wake reuses the completed presentation. It never runs
    // the command phase, client update, audio, radar or script clock again.
    pub(super) fn window_tick_period(&self) -> Option<Duration> {
        #[cfg(gpui_menu_native)]
        if self.modern_camera_enabled() && !self.host.headless && self.clock.fixed_logic_step.is_none()
            && self.host.golden_capture.is_none() && !self.pause.game_paused && self.get_state()==GameState::InGame
            && self.live_multiplayer.is_none() && self.presentation_or_boot_visual_speed() <= 1.0
        {
            if self.presentation_or_boot_in_replay_game() {
                return if self.replay.seek_target.is_some() || self.replay.fast_forward {None} else {Some(HEADLESS_LOGIC_INTERVAL)};
            }
            let speed = self.modern_setting("ModernSpeed",100);
            if speed != 100 && matches!(self.presentation_or_live_game_mode(),GameMode::Skirmish|GameMode::SinglePlayer){
                return Some(HEADLESS_LOGIC_INTERVAL.mul_f64(100. / speed as f64));
            }
        }
        if self.host.headless || self.clock.fixed_logic_step.is_some()
            || self.host.golden_capture.is_some() || self.pause.game_paused
            || self.presentation_or_boot_in_replay_game()
            || self.presentation_or_boot_visual_speed() > 1.0
        {
            return None;
        }
        if self.get_state() != GameState::InGame {
            return shell_motion_period(
                self.get_state(),
                self.last_presentation_frame.as_ref().map(|frame| frame.match_info.game_mode),
            );
        }
        match self.presentation_or_live_game_mode() {
            GameMode::Skirmish => self.clock.fps_limiter.skirmish_interval(),
            GameMode::SinglePlayer if !self.clock.fps_limiter.enabled()
                || self.clock.fps_limiter.rate() == self.clock.fps_limiter.configured_rate()
                || self.clock.fps_limiter.rate() == 30 => Some(HEADLESS_LOGIC_INTERVAL),
            _ => None,
        }
    }

    /// Windowed submission rate from the receiving engine's FPS policy.
    /// `None` = unlocked (m_useFpsLimit false) or time-fast / TiVO replay.
    pub(super) fn live_present_interval(&self) -> Option<Duration> {
        let visual_speed = self.presentation_or_boot_visual_speed();
        let max_fps = Self::effective_fps_limit_for_frame(
            self.clock.fps_limiter.enabled(),
            self.clock.fps_limiter.rate(),
            visual_speed,
            self.script_time_fast(),
            self.replay.fast_forward,
            self.presentation_or_boot_in_replay_game(),
        )?;
        windowed_present_interval(max_fps)
    }

    /// C++ `W3DDisplay::updateAverageFPS` + `findDynamicLODLevel` / force VERY_HIGH.
    pub(super) fn apply_live_draw_dynamic_lod(&mut self) {
        let average = self.clock.average_fps_tracker.note_frame();
        self.game_logic.apply_draw_dynamic_lod(average);
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_MAX_FPS, FRAME_INTERVAL, HEADLESS_LOGIC_INTERVAL, execute_wait_deadline};
    use std::time::{Duration, Instant};

    #[test]
    fn window_render_recovers_only_lost_surfaces_and_propagates_memory_exhaustion() {
        use ww3d_gpu::GpuError;
        let mut recoveries = 0;
        let mut render = |result| super::render_result(result, || recoveries += 1);
        assert_eq!(render(Ok(())), Ok(true));
        assert_eq!(render(Err(GpuError::SurfaceLost.into())), Ok(false));
        assert_eq!(render(Err(anyhow::Error::new(GpuError::SurfaceLost).context("present"))), Ok(false));
        assert_eq!(render(Err(anyhow::anyhow!("skipped"))), Ok(false));
        assert!(render(Err(GpuError::OutOfMemory.into())).is_err());
        let oom = anyhow::Error::new(GpuError::OutOfMemory).context("present");
        assert!(render(Err(oom)).is_err_and(|message| message.starts_with("present")));
        assert_eq!(recoveries, 2);
    }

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
