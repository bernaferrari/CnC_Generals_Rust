//! Startup stage timing and background prewarm workers (headless WW3D device + audio sink).
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

/// Millisecond timer for the otherwise silent constructor path before the
/// loading-state bootstage transitions exist.  Drop logging is intentional:
/// a failed `?` still leaves one ordered timing line at the abandonment point.
pub(in super::super) struct BootStageTimer {
    label: &'static str,
    started_at: Instant,
    log_on_drop: bool,
}

impl BootStageTimer {
    pub(in super::super) fn start(label: &'static str) -> Self {
        Self {
            label,
            started_at: Instant::now(),
            log_on_drop: true,
        }
    }

    fn write_log(&self, elapsed: Duration, outcome: &str) {
        info!(
            "⏱️ bootstage {} {} in {:.2}ms",
            self.label,
            outcome,
            elapsed.as_secs_f64() * 1000.0
        );
    }

    pub(in super::super) fn finish(mut self) -> Duration {
        self.log_on_drop = false;
        let elapsed = self.started_at.elapsed();
        self.write_log(elapsed, "completed");
        elapsed
    }
}

impl Drop for BootStageTimer {
    fn drop(&mut self) {
        if self.log_on_drop {
            self.write_log(self.started_at.elapsed(), "abandoned");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(in super::super) struct StartupHeadlessWw3dWorker {
    join_handle: std::thread::JoinHandle<
        Result<(ww3d_engine::SharedEngine, Duration), String>,
    >,
}

#[cfg(target_arch = "wasm32")]
pub(in super::super) struct StartupHeadlessWw3dWorker;

#[cfg(not(target_arch = "wasm32"))]
pub(in super::super) struct StartupPrewarmWorkers {
    pub(in super::super) headless_ww3d: Option<StartupHeadlessWw3dWorker>,
    pub(in super::super) audio_sink: Option<
        std::thread::JoinHandle<Option<std::sync::Arc<rodio::MixerDeviceSink>>>,
    >,
}

#[cfg(target_arch = "wasm32")]
pub(in super::super) struct StartupPrewarmWorkers;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn spawn_startup_headless_ww3d_worker(
    engine_config: EngineConfig,
) -> StartupHeadlessWw3dWorker {
    let join_handle = std::thread::spawn(move || {
        let started_at = Instant::now();
        match ww3d_engine::init_headless_blocking(engine_config) {
            Ok(engine) => {
                let elapsed = started_at.elapsed();
                info!(
                    "⏱️ bootstage ww3d.headless_device_worker completed in {:.2}ms",
                    elapsed.as_secs_f64() * 1000.0
                );
                Ok((engine, elapsed))
            }
            Err(error) => Err(format!("{error:?}")),
        }
    });
    StartupHeadlessWw3dWorker { join_handle }
}

#[cfg(not(target_arch = "wasm32"))]
fn join_startup_headless_ww3d_worker(
    worker: StartupHeadlessWw3dWorker,
) -> Result<ww3d_engine::SharedEngine, String> {
    let join_started = Instant::now();
    let produced = worker
        .join_handle
        .join()
        .map_err(|_| "headless WW3D worker panicked".to_string())?;
    let join_wait = join_started.elapsed();
    let (engine, worker_elapsed) = produced?;
    info!(
        "⏱️ bootstage ww3d.headless_device_join completed in {:.2}ms (worker {:.2}ms)",
        join_wait.as_secs_f64() * 1000.0,
        worker_elapsed.as_secs_f64() * 1000.0
    );
    Ok(engine)
}

impl CnCGameEngine {
    /// Start headless GPU discovery and audio output device opening before the
    /// serial startup GameData scan. Each worker is joined at its original
    /// construction point so observable initialization order is unchanged.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in super::super) fn start_prewarmed_startup_workers(
        window: &Arc<HostWindow>,
        command_line: &CommandLineArgs,
    ) -> StartupPrewarmWorkers {
        let headless_ww3d = if window.uses_offscreen_target() || RuntimeHostBridge::is_headless_mode(command_line) {
            let (logical_w, logical_h) = super::super::types::logical_window_extent_for_mode(window, true);
            let target = winit::dpi::PhysicalSize::new(logical_w, logical_h);
            let mut engine_config = EngineConfig::default();
            engine_config.width = target.width.max(1);
            engine_config.height = target.height.max(1);
            Some(spawn_startup_headless_ww3d_worker(engine_config))
        } else {
            None
        };
        let no_audio = command_line.no_audio && Self::allow_debug_startup_flags();
        let audio_sink = if !no_audio {
            Some(game_engine::common::audio::game_audio::spawn_rodio_default_sink_prewarm())
        } else {
            None
        };
        StartupPrewarmWorkers {
            headless_ww3d,
            audio_sink,
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(in super::super) fn start_prewarmed_startup_workers(
        _window: &Arc<HostWindow>,
        _command_line: &CommandLineArgs,
    ) -> StartupPrewarmWorkers {
        StartupPrewarmWorkers
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) async fn init_startup_headless_ww3d(
        worker: Option<StartupHeadlessWw3dWorker>,
        engine_config: EngineConfig,
    ) -> Result<ww3d_engine::SharedEngine, String> {
        if let Some(worker) = worker {
            return join_startup_headless_ww3d_worker(worker);
        }
        ww3d_engine::init_headless(engine_config)
            .await
            .map_err(|error| format!("{error:?}"))
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) async fn init_startup_headless_ww3d(
        _worker: Option<StartupHeadlessWw3dWorker>,
        engine_config: EngineConfig,
    ) -> Result<ww3d_engine::SharedEngine, String> {
        ww3d_engine::init_headless(engine_config)
            .await
            .map_err(|error| format!("{error:?}"))
    }
}
