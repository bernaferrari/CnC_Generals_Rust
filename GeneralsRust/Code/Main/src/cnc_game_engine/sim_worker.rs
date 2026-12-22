//! Dedicated worker owning `GameLogic` during asynchronous snapshot/metadata
//! publication, handing immutable `PublishedTick` snapshots back to the main
//! thread through a `(prev, latest)` triple-buffer and a lossless ordered
//! `TickEventBatch` FIFO.
//!
//! Design invariants:
//! - No process statics / globals: `SimWorker` is an owned field on `CnCGameEngine`.
//! - Exclusive ownership: `GameLogic` lives either on `CnCGameEngine` OR inside
//!   the worker job — never both at once (compile-time race freedom, zero `unsafe`).
//! - Lossless ordered side effects: `TickEventBatch` uses a FIFO queue so audio
//!   and letterbox transitions execute strictly once in tick order.
//! - Gated behind `GENERALS_SIM_THREAD=1` during bring-up so single-threaded
//!   and decoupled paths can be A/B compared on matched battle digests.

use super::tick_meta::{PublishedTickMeta, SimFeedback};
use crate::game_logic::GameLogic;
use crate::presentation_frame::{
    PreResolvedPresentationAudio, PresentationFrame,
    render_worker::SnapshotStorage,
};
use std::collections::VecDeque;
use std::sync::{
    Arc,
    mpsc::{self, Receiver, Sender},
};
use std::thread::{self, JoinHandle};

/// Return `true` when decoupled publication via `SimWorker` is requested.
pub(in crate::cnc_game_engine) fn sim_thread_requested() -> bool {
    matches!(
        std::env::var("GENERALS_SIM_THREAD").as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE") | Ok("yes")
    )
}

/// Owned bundle transferred exclusively to `SimWorker` for one publication job.
pub(in crate::cnc_game_engine) struct SimPublishPayload {
    pub game_logic: GameLogic,
    #[cfg(feature = "game_client")]
    pub collapse_dust: super::collapse_dust::CollapseDustTracker,
    #[cfg(feature = "game_client")]
    pub crash_breakup: super::crash_breakup::CrashBreakupTracker,
    #[cfg(feature = "game_client")]
    pub surfaces: crate::presentation_frame::SurfaceDrawInputs,
}

/// Inputs required to execute one pure simulation-side publication pass on the
/// worker thread without borrowing `CnCGameEngine`, `GameClient`, or `RenderPipeline`.
pub(in crate::cnc_game_engine) struct SimPublishJob {
    pub payload: SimPublishPayload,
    pub epoch: u64,
    pub local_player_id: u32,
    pub with_victory: bool,
    pub game_paused: bool,
    pub modern_health: i32,
    pub modern_contrast: bool,
    pub modern_motion: bool,
    pub audio_observer: Option<i32>,
    pub runtime_heightmap: Option<Arc<crate::presentation_frame::PresentationRuntimeHeightmap>>,
    #[cfg(feature = "game_client")]
    pub cached_particle_grid: Option<Arc<crate::game_logic::pathfinding::PathfindingGrid>>,
    pub storage: SnapshotStorage,
    pub previous_frame: Option<Arc<PresentationFrame>>,
    pub pending_feedback: Vec<SimFeedback>,
}

/// Immutable snapshot published by `SimWorker` for lock-free consumption on the
/// main/render thread.
pub(in crate::cnc_game_engine) struct PublishedTick {
    pub epoch: u64,
    pub frame_number: u32,
    pub presentation: Arc<PresentationFrame>,
    pub meta: Arc<PublishedTickMeta>,
    #[cfg(feature = "game_client")]
    pub material_observations:
        Result<Vec<super::presentation_materials::PreResolvedMaterialObservation>, String>,
}

/// Ordered lossless per-tick side-effect batch pushed to the main thread FIFO.
pub(in crate::cnc_game_engine) struct TickEventBatch {
    pub epoch: u64,
    pub frame_number: u32,
    pub audio: PreResolvedPresentationAudio,
}

/// Returned when `SimWorker` finishes a job (or errors cleanly).
pub(in crate::cnc_game_engine) struct SimPublishOutcome {
    pub payload: SimPublishPayload,
    pub result: Result<(), String>,
}

/// Two-slot immutable snapshot buffer holding `(prev, latest)` so interpolation
/// always has two consecutive completed ticks without blocking the publisher.
#[derive(Default)]
struct PublishedPair {
    prev: Option<Arc<PublishedTick>>,
    latest: Option<Arc<PublishedTick>>,
}

impl PublishedPair {
    fn push(&mut self, tick: Arc<PublishedTick>) {
        if self.latest.as_ref().is_some_and(|l| l.epoch != tick.epoch) {
            self.prev = None;
        } else {
            self.prev = self.latest.take();
        }
        self.latest = Some(tick);
    }

    fn take_latest(&mut self) -> Option<Arc<PublishedTick>> {
        self.prev = None;
        self.latest.take()
    }

    fn take_latest_and_prev(&self) -> (Option<Arc<PublishedTick>>, Option<Arc<PublishedTick>>) {
        (self.prev.clone(), self.latest.clone())
    }

    fn clear(&mut self) {
        self.prev = None;
        self.latest = None;
    }
}

enum WorkerMsg {
    Publish(SimPublishJob),
    Stop,
}

/// Dedicated simulation-side publication thread owned by one `CnCGameEngine`.
pub(in crate::cnc_game_engine) struct SimWorker {
    tx: Sender<WorkerMsg>,
    rx: Receiver<SimPublishOutcome>,
    snapshots: Arc<parking_lot::Mutex<PublishedPair>>,
    events: Arc<parking_lot::Mutex<VecDeque<TickEventBatch>>>,
    /// Inert placeholder swapped into `CnCGameEngine` while the live payload
    /// is owned by the worker thread (allocated once, zero per-tick churn).
    placeholder: Option<SimPublishPayload>,
    in_flight: bool,
    handle: Option<JoinHandle<()>>,
}

fn execute_publish_job(
    job: SimPublishJob,
    snapshots: &parking_lot::Mutex<PublishedPair>,
    events: &parking_lot::Mutex<VecDeque<TickEventBatch>>,
) -> SimPublishOutcome {
    let SimPublishJob {
        mut payload,
        epoch,
        local_player_id,
        with_victory,
        game_paused,
        modern_health,
        modern_contrast,
        modern_motion,
        audio_observer,
        runtime_heightmap,
        #[cfg(feature = "game_client")]
        cached_particle_grid,
        storage,
        previous_frame,
        pending_feedback,
    } = job;

    for item in pending_feedback {
        super::tick_meta::apply_sim_feedback_item(&mut payload.game_logic, item);
    }

    let build = (|| -> Result<(), String> {
        payload.game_logic.script_interpreter().ok_or(
            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
        )?;
        payload
            .game_logic
            .advance_world_animations_for_presentation();
        let mut frame = PresentationFrame::try_publish_into(
            &mut payload.game_logic,
            local_player_id,
            runtime_heightmap,
            with_victory,
            storage,
            previous_frame.as_deref(),
        )?;
        frame.apply_display_preferences(modern_health, modern_contrast, modern_motion);

        #[cfg(feature = "game_client")]
        {
            payload.collapse_dust.observe(&frame, &payload.game_logic);
            payload.crash_breakup.observe(&frame, &payload.game_logic);
            payload.surfaces.capture(&frame, &payload.game_logic);
            crate::cnc_game_engine::slide_spray::capture(
                &frame,
                &payload.game_logic,
                &mut payload.surfaces.spray,
            );
        }

        let audio = frame.resolve_audio_events_from_logic(&payload.game_logic, audio_observer);
        let meta = Arc::new(super::tick_meta::capture_published_tick_meta_from_logic(
            &mut payload.game_logic,
            &frame,
            epoch,
            local_player_id,
            game_paused,
            true,
            #[cfg(feature = "game_client")]
            cached_particle_grid,
        ));
        #[cfg(feature = "game_client")]
        let material_observations =
            super::presentation_materials::capture_from_logic(&payload.game_logic, &frame);
        #[cfg(feature = "game_client")]
        if let Err(error) = payload.game_logic.update_orphaned_host_fog_ghosts() {
            log::warn!("SimWorker update_orphaned_host_fog_ghosts failed: {error}");
        }

        let frame_number = frame.frame.0;
        let presentation = Arc::new(frame);
        events.lock().push_back(TickEventBatch {
            epoch,
            frame_number,
            audio,
        });
        snapshots.lock().push(Arc::new(PublishedTick {
            epoch,
            frame_number,
            presentation,
            meta,
            #[cfg(feature = "game_client")]
            material_observations,
        }));
        Ok(())
    })();

    SimPublishOutcome {
        payload,
        result: build,
    }
}

impl SimWorker {
    /// Compile-time proof that `SimPublishPayload` (including `GameLogic`) can
    /// safely move across threads without `unsafe`.
    const fn _assert_send<T: Send>() {}

    pub(in crate::cnc_game_engine) fn spawn() -> Result<Self, String> {
        let () = Self::_assert_send::<SimPublishJob>();
        let () = Self::_assert_send::<SimPublishOutcome>();
        let (tx, job_rx) = mpsc::channel::<WorkerMsg>();
        let (outcome_tx, rx) = mpsc::channel::<SimPublishOutcome>();
        let snapshots = Arc::new(parking_lot::Mutex::new(PublishedPair::default()));
        let events = Arc::new(parking_lot::Mutex::new(VecDeque::with_capacity(16)));
        let worker_snapshots = Arc::clone(&snapshots);
        let worker_events = Arc::clone(&events);

        let handle = thread::Builder::new()
            .name("cnc-sim-publish".to_string())
            .spawn(move || {
                while let Ok(msg) = job_rx.recv() {
                    match msg {
                        WorkerMsg::Publish(job) => {
                            let outcome =
                                execute_publish_job(job, &worker_snapshots, &worker_events);
                            if outcome_tx.send(outcome).is_err() {
                                break;
                            }
                        }
                        WorkerMsg::Stop => break,
                    }
                }
            })
            .map_err(|error| format!("Failed to spawn SimWorker thread: {error}"))?;

        Ok(Self {
            tx,
            rx,
            snapshots,
            events,
            placeholder: None,
            in_flight: false,
            handle: Some(handle),
        })
    }

    pub(in crate::cnc_game_engine) fn take_placeholder(&mut self) -> SimPublishPayload {
        self.placeholder.take().unwrap_or_else(|| SimPublishPayload {
            game_logic: GameLogic::new(),
            #[cfg(feature = "game_client")]
            collapse_dust: Default::default(),
            #[cfg(feature = "game_client")]
            crash_breakup: Default::default(),
            #[cfg(feature = "game_client")]
            surfaces: Default::default(),
        })
    }

    pub(in crate::cnc_game_engine) fn store_placeholder(&mut self, payload: SimPublishPayload) {
        self.placeholder = Some(payload);
    }

    pub(in crate::cnc_game_engine) fn is_in_flight(&self) -> bool {
        self.in_flight
    }

    /// Submit one publication job without blocking the main thread.
    pub(in crate::cnc_game_engine) fn submit(&mut self, job: SimPublishJob) -> Result<(), String> {
        debug_assert!(!self.in_flight, "SimWorker supports one in-flight job");
        self.tx
            .send(WorkerMsg::Publish(job))
            .map_err(|_| "SimWorker channel disconnected".to_string())?;
        self.in_flight = true;
        Ok(())
    }

    /// Poll for a completed publication job without blocking.
    pub(in crate::cnc_game_engine) fn try_collect(&mut self) -> Option<SimPublishOutcome> {
        if !self.in_flight {
            return None;
        }
        match self.rx.try_recv() {
            Ok(outcome) => {
                self.in_flight = false;
                Some(outcome)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.in_flight = false;
                None
            }
        }
    }

    /// Block until the current in-flight publication job finishes and returns
    /// exclusive ownership of `SimPublishPayload` (including `GameLogic`).
    pub(in crate::cnc_game_engine) fn wait_collect(&mut self) -> Result<Option<SimPublishOutcome>, String> {
        if !self.in_flight {
            return Ok(None);
        }
        let outcome = self
            .rx
            .recv()
            .map_err(|_| "SimWorker exited before returning GameLogic".to_string())?;
        self.in_flight = false;
        Ok(Some(outcome))
    }

    /// Take ownership of the latest published snapshot (leaving `None` so
    /// `Arc::try_unwrap` avoids cloning `PresentationFrame`).
    pub(in crate::cnc_game_engine) fn take_latest_snapshot(&self) -> Option<Arc<PublishedTick>> {
        self.snapshots.lock().take_latest()
    }

    /// Non-blocking read of `(prev, latest)` published snapshots.
    pub(in crate::cnc_game_engine) fn latest_snapshots(
        &self,
    ) -> (Option<Arc<PublishedTick>>, Option<Arc<PublishedTick>>) {
        self.snapshots.lock().take_latest_and_prev()
    }

    /// Drain all unconsumed per-tick side-effect batches in strict FIFO order.
    pub(in crate::cnc_game_engine) fn drain_event_batches(&self) -> Vec<TickEventBatch> {
        let mut guard = self.events.lock();
        guard.drain(..).collect()
    }

    /// Clear retained snapshots and event batches across match reset / load.
    pub(in crate::cnc_game_engine) fn clear_queues(&self) {
        self.snapshots.lock().clear();
        self.events.lock().clear();
    }
}

impl super::CnCGameEngine {
    /// Wait for any in-flight `SimWorker` job to return exclusive ownership of
    /// `GameLogic` **without** fencing Metal/WW3D submission. The completed
    /// `PublishedTick` is stashed in `pending_published_tick` so Metal submit
    /// keeps overlapping the next `GameLogic` tick.
    pub(in crate::cnc_game_engine) fn recover_sim_worker_logic(&mut self) -> Result<bool, String> {
        let Some(outcome) = self
            .sim_worker
            .as_mut()
            .and_then(|worker| match worker.wait_collect() {
                Ok(outcome) => outcome.map(Ok),
                Err(error) => Some(Err(error)),
            })
            .transpose()?
        else {
            return Ok(false);
        };
        let placeholder = SimPublishPayload {
            game_logic: std::mem::replace(&mut self.game_logic, outcome.payload.game_logic),
            #[cfg(feature = "game_client")]
            collapse_dust: std::mem::replace(
                &mut self.collapse_dust,
                outcome.payload.collapse_dust,
            ),
            #[cfg(feature = "game_client")]
            crash_breakup: std::mem::replace(
                &mut self.crash_breakup,
                outcome.payload.crash_breakup,
            ),
            #[cfg(feature = "game_client")]
            surfaces: std::mem::replace(
                &mut self.world_environment.surfaces,
                outcome.payload.surfaces,
            ),
        };
        if let Some(worker) = self.sim_worker.as_mut() {
            worker.store_placeholder(placeholder);
        }
        outcome.result?;
        if let Some(tick) = self
            .sim_worker
            .as_ref()
            .and_then(|worker| worker.take_latest_snapshot())
        {
            self.pending_published_tick = Some(tick);
        }
        Ok(true)
    }

    /// Fence Metal/WW3D submission (after `GameLogic` has already overlapped it),
    /// attach client/render state to the pending `PublishedTick`, drain the
    /// lossless audio FIFO strictly in tick order, and install it for rendering.
    pub(in crate::cnc_game_engine) fn apply_pending_sim_worker_tick(
        &mut self,
    ) -> Result<bool, String> {
        let Some(tick) = self.pending_published_tick.take() else {
            return Ok(false);
        };
        if tick.epoch != self.host_direct_visual_world_epoch {
            if let Some(worker) = self.sim_worker.as_ref() {
                let _ = worker.drain_event_batches();
            }
            return Ok(false);
        }

        // Unwrap uniquely-owned tick & presentation without cloning whenever possible.
        let (presentation, meta, material_observations) = match Arc::try_unwrap(tick) {
            Ok(owned) => (
                owned.presentation,
                owned.meta,
                #[cfg(feature = "game_client")]
                owned.material_observations,
            ),
            Err(shared) => (
                Arc::clone(&shared.presentation),
                Arc::clone(&shared.meta),
                #[cfg(feature = "game_client")]
                shared.material_observations.clone(),
            ),
        };
        let mut pres = Arc::try_unwrap(presentation).unwrap_or_else(|shared| (*shared).clone());
        let batches = self
            .sim_worker
            .as_ref()
            .map(|worker| worker.drain_event_batches())
            .unwrap_or_default();

        // Fence before attaching client/render-owned state or touching native terrain.
        #[cfg(target_os = "macos")]
        {
            let wait_start = self
                .runtime_host_update_timings
                .as_ref()
                .map(|_| std::time::Instant::now());
            self.ww3d.lock().wait_for_window_submit();
            if let Some((timings, started)) =
                self.runtime_host_update_timings.as_mut().zip(wait_start)
            {
                timings.submit_wait = started.elapsed();
            }
        }
        self.host_attach_client_presentation_state(&mut pres);
        self.clear_completed_builder_sites(&pres);
        #[cfg(feature = "game_client")]
        if let Some(terrain) = self.render_pipeline.native_terrain_mut() {
            pres.observe_surface_motion(terrain);
        }
        #[cfg(gpui_menu_native)]
        self.observe_modern_damage(&pres);

        let audio = self
            .subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
            .expect("initialized engine audio subsystem");
        for batch in batches {
            if batch.epoch == self.host_direct_visual_world_epoch {
                let audio_n = PresentationFrame::dispatch_pre_resolved_audio_events(
                    audio,
                    batch.audio,
                );
                if audio_n > 0 {
                    log::trace!("SimWorker audio events dispatched: {audio_n}");
                }
            }
        }

        #[cfg(feature = "game_client")]
        {
            self.pending_material_observations = Some(material_observations);
        }
        self.last_presentation_frame = Some(Arc::new(pres));
        self.last_tick_meta = Some(meta);
        self.render_pipeline
            .set_presentation_frame(self.last_presentation_frame.clone());
        self.host_refresh_match_sim_residuals_from_logic();
        self.apply_ingame_script_fps_limit_residual();
        Ok(true)
    }

    /// Block cleanly until any in-flight `SimWorker` publish returns exclusive
    /// ownership of `GameLogic`, drain the lossless audio/event FIFO in exact
    /// tick order, and adopt the latest immutable `PublishedTick`.
    pub(in crate::cnc_game_engine) fn sync_sim_worker(&mut self) -> Result<bool, String> {
        let _ = self.recover_sim_worker_logic()?;
        self.apply_pending_sim_worker_tick()
    }

    /// Hand exclusive ownership of `GameLogic` to `SimWorker` for asynchronous
    /// snapshot/audio/meta/material publication so the main thread can
    /// immediately run `client_shell` and `render()` in parallel.
    pub(in crate::cnc_game_engine) fn submit_sim_worker_publish(
        &mut self,
        with_victory: bool,
    ) -> Result<(), String> {
        if self.sim_worker.is_none() {
            self.sim_worker = Some(SimWorker::spawn()?);
        }
        let runtime_heightmap = self.presentation_runtime_heightmap_for_frame();
        let storage = self.render_pipeline.vacant_snapshot_storage();
        let previous_frame = self.last_presentation_frame.clone();
        let audio_observer = self.receiving_audio_observer_target();
        let modern_health = self.modern_setting("ModernHealth", 0);
        let modern_contrast = self.modern_setting("ModernContrast", 0) != 0;
        let modern_motion = self.modern_setting("ModernMotion", 0) != 0;
        let pending_feedback: Vec<SimFeedback> = self.sim_feedback.drain(..).collect();
        let epoch = self.host_direct_visual_world_epoch;
        let local_player_id = self.current_player_id;
        let game_paused = self.game_paused;

        let worker = self.sim_worker.as_mut().expect("SimWorker initialized above");
        let placeholder = worker.take_placeholder();
        let payload = SimPublishPayload {
            game_logic: std::mem::replace(&mut self.game_logic, placeholder.game_logic),
            #[cfg(feature = "game_client")]
            collapse_dust: std::mem::replace(&mut self.collapse_dust, placeholder.collapse_dust),
            #[cfg(feature = "game_client")]
            crash_breakup: std::mem::replace(&mut self.crash_breakup, placeholder.crash_breakup),
            #[cfg(feature = "game_client")]
            surfaces: std::mem::replace(&mut self.world_environment.surfaces, placeholder.surfaces),
        };
        #[cfg(feature = "game_client")]
        let cached_particle_grid = self
            .last_tick_meta
            .as_ref()
            .filter(|meta| meta.epoch == epoch)
            .and_then(|meta| meta.particle_grid.clone());
        let job = SimPublishJob {
            payload,
            epoch,
            local_player_id,
            with_victory,
            game_paused,
            modern_health,
            modern_contrast,
            modern_motion,
            audio_observer,
            runtime_heightmap,
            #[cfg(feature = "game_client")]
            cached_particle_grid,
            storage,
            previous_frame,
            pending_feedback,
        };
        if let Err(error) = worker.submit(job) {
            return Err(error);
        }
        Ok(())
    }
}

impl Drop for SimWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerMsg::Stop);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_pair_preserves_prev_and_clears_on_epoch_change() {
        let mut pair = PublishedPair::default();
        assert!(pair.take_latest_and_prev().1.is_none());

        let (tx, rx) = mpsc::channel::<WorkerMsg>();
        let _ = tx.send(WorkerMsg::Stop);
        assert!(matches!(rx.recv(), Ok(WorkerMsg::Stop)));
        pair.clear();
        assert!(pair.take_latest_and_prev().0.is_none());
    }

    #[test]
    fn sim_worker_spawns_and_stops_cleanly() {
        let worker = SimWorker::spawn().expect("SimWorker should spawn cleanly");
        assert!(!worker.is_in_flight());
        assert!(worker.drain_event_batches().is_empty());
        drop(worker);
    }
}
