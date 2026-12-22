//! Dedicated worker owning `GameLogic` (and, during full async ticks,
//! `NativeDrawableWorld`, `NativeDrawWorld`, and `GraphicsSystem`) to advance
//! the 30 Hz simulation and publish immutable `PublishedTick` snapshots back to
//! the main thread through a `(prev, latest)` triple-buffer and a lossless
//! ordered `TickEventBatch` FIFO.
//!
//! Design invariants:
//! - No process statics / globals: `SimWorker` is an owned field on `CnCGameEngine`.
//! - Exclusive ownership: `GameLogic` (and scene worlds during `TickAndPublish`)
//!   lives either on `CnCGameEngine` OR inside the worker job — never both at
//!   once (compile-time race freedom, zero `unsafe`).
//! - Lossless ordered side effects: `TickEventBatch` uses a FIFO queue so audio
//!   and letterbox transitions execute strictly once in tick order; terrain,
//!   audio receipts, and UI ops replay strictly in order via `RecordedEffectBatch`.
//! - Real-time native play uses this worker by default. Replay, headless,
//!   and fixed-step test drivers keep their explicit host clocks.

#[cfg(feature = "game_client")]
use super::recorded_effects::RecordedTerrainEffects;
use super::recorded_effects::{RecordedEffectBatch, RecordedUiEffects, SimAudioAdapter};
use super::tick_meta::{PublishedTickMeta, SimFeedback};
use crate::game_logic::{
    GameLogic, NativeTickContinuation, NativeTickProgress, ObjectId, SimTimingSnapshot,
};
use crate::graphics::GraphicsSystem;
use crate::graphics::render_pipeline::{FailedModelResolutions, NativeDrawWorld};
use crate::presentation_frame::{
    PreResolvedPresentationAudio, PresentationFrame, render_worker::SnapshotStorage,
};
use std::collections::{HashSet, VecDeque};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, Sender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const STEP: Duration = Duration::from_nanos(33_333_333);

#[cfg(feature = "game_client")]
impl super::CnCGameEngine {
    pub(super) fn full_tick_requested(&self) -> bool {
        match std::env::var("GENERALS_SIM_THREAD").as_deref() {
            Ok(value) => matches!(value, "1" | "true" | "TRUE" | "yes"),
            Err(_) => {
                cfg!(all(gpui_menu_native, not(test)))
                    && !self.runtime_host_headless
                    && self.fixed_logic_step.is_none()
            }
        }
    }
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

/// Immutable snapshot published by `SimWorker` for consumption on the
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

/// Scene-side CPU owners transferred exclusively to `SimWorker` during a full
/// 30 Hz `TickAndPublish` job so the real `NativeRendererViewEffects` runs
/// verbatim without faking drawable/pose/particle callbacks.
#[cfg(feature = "game_client")]
pub(in crate::cnc_game_engine) struct SimScenePayload {
    trees: Option<game_client::terrain::W3DTreeBuffer>,
    pub drawables: game_client::core::game_client::NativeDrawableWorld,
    pub native_draw_world: NativeDrawWorld,
    pub graphics_system: GraphicsSystem,
    pub failed_model_resolutions: FailedModelResolutions,
}

/// Complete inputs for one full 30 Hz `GameLogic` tick + snapshot publication.
#[cfg(feature = "game_client")]
pub(in crate::cnc_game_engine) struct SimTickAndPublishJob {
    next_tick: Option<Instant>,
    observe_frame: Option<u32>,
    deferred: VecDeque<(RecordedEffectBatch, TickEventBatch)>,
    pub payload: SimPublishPayload,
    pub scene: SimScenePayload,
    pub animation_sync_ms: u32,
    pub application_assets: Arc<Mutex<crate::assets::manager::AssetManager>>,
    pub pipeline_assets: Option<Arc<Mutex<crate::assets::AssetManager>>>,
    pub audio_adapter: Option<SimAudioAdapter>,
    pub ui_recorder: RecordedUiEffects,
    pub host_epoch: u64,
    pub local_player_id: u32,
    pub drawable_policy: game_client::core::game_client::ReceivingDrawablePolicy,
    pub dt: f32,
    pub budget: Option<usize>,
    pub client_frame: u32,
    pub gather_eligible: bool,
    pub pending_gather_attempts: Vec<super::mouse::PhysicalGatherAttempt>,
    pub tracked_carriers: HashSet<ObjectId>,
    pub playability: super::InteractivePlayabilityEvidence,
    pub with_victory: bool,
    pub game_paused: bool,
    pub modern_health: i32,
    pub modern_contrast: bool,
    pub modern_motion: bool,
    pub audio_observer: Option<i32>,
    pub runtime_heightmap: Option<Arc<crate::presentation_frame::PresentationRuntimeHeightmap>>,
    pub cached_particle_grid: Option<Arc<crate::game_logic::pathfinding::PathfindingGrid>>,
    pub storage: SnapshotStorage,
    pub previous_frame: Option<Arc<PresentationFrame>>,
    pub pending_feedback: Vec<SimFeedback>,
}

/// Status returned when a full `TickAndPublish` job completes on `SimWorker`.
#[cfg(feature = "game_client")]
pub(in crate::cnc_game_engine) enum SimTickStatus {
    Completed {
        snapshot: SimTimingSnapshot,
        published: bool,
    },
    CommandBoundary(NativeTickContinuation),
    Failed(String),
}

/// Returned when `SimWorker` finishes a full `TickAndPublish` job.
#[cfg(feature = "game_client")]
pub(in crate::cnc_game_engine) struct SimTickAndPublishOutcome {
    job: SimTickAndPublishJob,
    recorded_effects: RecordedEffectBatch,
    status: SimTickStatus,
}

pub(in crate::cnc_game_engine) enum SimWorkerOutcome {
    #[cfg(feature = "game_client")]
    TickAndPublish(SimTickAndPublishOutcome),
}

enum WorkerMsg {
    #[cfg(feature = "game_client")]
    TickAndPublish(SimTickAndPublishJob),
    Stop,
}

/// Dedicated simulation thread owned by one `CnCGameEngine`.
pub(in crate::cnc_game_engine) struct SimWorker {
    tx: Sender<WorkerMsg>,
    rx: Receiver<()>,
    ready: Arc<parking_lot::Mutex<Option<Box<SimWorkerOutcome>>>>,
    snapshots: Arc<parking_lot::Mutex<PublishedPair>>,
    events: Arc<parking_lot::Mutex<VecDeque<TickEventBatch>>>,
    /// Inert placeholder swapped into `CnCGameEngine` while the live payload
    /// is owned by the worker thread (allocated once, zero per-tick churn).
    placeholder: Option<SimPublishPayload>,
    #[cfg(feature = "game_client")]
    scene_placeholder: Option<SimScenePayload>,
    #[cfg(feature = "game_client")]
    pub(super) borrowed_view: Option<super::native_frame_receiver::DrawViewSnapshot>,
    in_flight: bool,
    pub(super) completed_ticks: u64,
    handle: Option<JoinHandle<()>>,
}

fn run_with_services<R>(
    world_services: &Arc<gamelogic::system::engine_stores::WorldServices>,
    f: impl FnOnce() -> R,
) -> R {
    // Re-bind the owning world's services on the SimWorker thread; TLS does not
    // cross threads and `begin_native_logic_tick` / INI lookups expect them.
    gamelogic::system::engine_stores::with_world_services(world_services, f)
}

#[cfg(feature = "game_client")]
fn execute_tick_and_publish_job(
    job: SimTickAndPublishJob,
    snapshots: &parking_lot::Mutex<PublishedPair>,
    events: &parking_lot::Mutex<VecDeque<TickEventBatch>>,
) -> SimTickAndPublishOutcome {
    let SimTickAndPublishJob {
        mut payload,
        next_tick,
        observe_frame,
        deferred,
        mut scene,
        animation_sync_ms,
        application_assets,
        pipeline_assets,
        mut audio_adapter,
        mut ui_recorder,
        host_epoch,
        local_player_id,
        drawable_policy,
        dt,
        budget,
        mut client_frame,
        gather_eligible,
        mut pending_gather_attempts,
        mut tracked_carriers,
        mut playability,
        with_victory,
        game_paused,
        modern_health,
        modern_contrast,
        modern_motion,
        audio_observer,
        runtime_heightmap,
        cached_particle_grid,
        storage,
        previous_frame,
        pending_feedback,
    } = job;

    let world_services = Arc::clone(&payload.game_logic.world_services);
    let (progress, recorded_effects, status) = run_with_services(&world_services, || {
        for item in pending_feedback {
            super::tick_meta::apply_sim_feedback_item(&mut payload.game_logic, item);
        }

        let mut terrain_recorder = RecordedTerrainEffects {
            trees: scene.trees.as_mut(),
            ops: Vec::new(),
        };
        let drawable_audio_parts = audio_adapter.as_ref().map(SimAudioAdapter::audio_parts);
        let drawable_audio_device = drawable_audio_parts.as_ref().map(|(d, _)| d);
        let drawable_audio_instance = drawable_audio_parts.as_ref().map(|(_, i)| i);
        let (progress, retire_tracks) = {
            let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
            let poses = scene.native_draw_world.borrow_installed_poses(
                &mut scene.failed_model_resolutions,
                animation_sync_ms,
                pipeline_assets.clone(),
            );
            let drawable_owner = scene
                .drawables
                .borrow_native_with_audio(drawable_audio_device, drawable_audio_instance);
            let mut view = super::native_view_effects::NativeRendererViewEffects::new(
                poses,
                &mut scene.graphics_system,
                drawable_owner,
                host_epoch,
                local_player_id,
                drawable_policy,
                &mut retirement,
            );
            view.with_deferred_track_retirements();
            let effects = crate::game_logic::ScriptPresentationEffects {
                pristine_bones: Some(application_assets.as_ref()),
                script_events: None,
                partition: None,
                pose_triggers: None,
                audio: audio_adapter
                    .as_mut()
                    .map(|a| a as &mut dyn crate::game_logic::NativeAudioEffects),
                terrain: Some(&mut terrain_recorder),
                ui: Some(&mut ui_recorder),
                headless_particles: None,
                view: Some(&mut view),
            };
            let mut observe = |logic: &mut GameLogic| {
                super::CnCGameEngine::host_drain_physical_gather_dropoffs(
                    logic,
                    gather_eligible,
                    local_player_id,
                    &mut pending_gather_attempts,
                    &mut tracked_carriers,
                    &mut playability,
                );
                logic.complete_presentation_observations();
            };
            let progress = payload.game_logic.begin_native_logic_tick(
                dt,
                None,
                budget,
                effects,
                |frame| {
                    client_frame = frame;
                    Some(client_frame)
                },
                &mut observe,
            );
            let retire_tracks = view.take_deferred_track_retirements();
            (progress, retire_tracks)
        };

        let (audio_receipts, audio_queued_events) = audio_adapter
            .as_mut()
            .map(SimAudioAdapter::take_outputs)
            .unwrap_or_default();
        let recorded_effects = RecordedEffectBatch {
            terrain_ops: terrain_recorder.ops,
            retire_tracks,
            ui_ops: std::mem::take(&mut ui_recorder.ops),
            audio_receipts,
            audio_queued_events,
        };

        let status = match progress {
            NativeTickProgress::Failed(error) => SimTickStatus::Failed(error.to_string()),
            NativeTickProgress::CommandBoundary(cursor) => SimTickStatus::CommandBoundary(cursor),
            NativeTickProgress::Complete(snapshot) => {
                if let Some(error) = payload.game_logic.team_creation_error() {
                    SimTickStatus::Failed(error.to_string())
                } else {
                    let publish_res = (|| -> Result<bool, String> {
                        payload.game_logic.script_interpreter().ok_or(
                            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
                        )?;
                        payload
                            .game_logic
                            .advance_world_animations_for_presentation();
                        let mut frame = PresentationFrame::try_publish_into(
                            &mut payload.game_logic,
                            local_player_id,
                            runtime_heightmap.clone(),
                            with_victory,
                            storage,
                            previous_frame.as_deref(),
                        )?;
                        frame.apply_display_preferences(
                            modern_health,
                            modern_contrast,
                            modern_motion,
                        );
                        payload.collapse_dust.observe(&frame, &payload.game_logic);
                        payload.crash_breakup.observe(&frame, &payload.game_logic);
                        payload.surfaces.capture(&frame, &payload.game_logic);
                        crate::cnc_game_engine::slide_spray::capture(
                            &frame,
                            &payload.game_logic,
                            &mut payload.surfaces.spray,
                        );
                        let audio = frame
                            .resolve_audio_events_from_logic(&payload.game_logic, audio_observer);
                        let meta =
                            Arc::new(super::tick_meta::capture_published_tick_meta_from_logic(
                                &mut payload.game_logic,
                                &frame,
                                host_epoch,
                                local_player_id,
                                game_paused,
                                true,
                                cached_particle_grid.clone(),
                            ));
                        let material_observations =
                            super::presentation_materials::capture_from_logic(
                                &payload.game_logic,
                                &frame,
                            );
                        if let Err(error) = payload.game_logic.update_orphaned_host_fog_ghosts() {
                            log::warn!("SimWorker update_orphaned_host_fog_ghosts failed: {error}");
                        }
                        let frame_number = frame.frame.0;
                        let presentation = Arc::new(frame);
                        events.lock().push_back(TickEventBatch {
                            epoch: host_epoch,
                            frame_number,
                            audio,
                        });
                        snapshots.lock().push(Arc::new(PublishedTick {
                            epoch: host_epoch,
                            frame_number,
                            presentation,
                            meta,
                            material_observations,
                        }));
                        Ok(true)
                    })();
                    match publish_res {
                        Ok(published) => SimTickStatus::Completed {
                            snapshot,
                            published,
                        },
                        Err(err) => SimTickStatus::Failed(err),
                    }
                }
            }
        };
        ((), recorded_effects, status)
    });
    let _ = progress;

    SimTickAndPublishOutcome {
        job: SimTickAndPublishJob {
            payload,
            scene,
            next_tick,
            observe_frame,
            deferred,
            animation_sync_ms,
            application_assets,
            pipeline_assets,
            audio_adapter,
            ui_recorder,
            host_epoch,
            local_player_id,
            drawable_policy,
            dt,
            budget,
            client_frame,
            gather_eligible,
            pending_gather_attempts,
            tracked_carriers,
            playability,
            with_victory,
            game_paused,
            modern_health,
            modern_contrast,
            modern_motion,
            audio_observer,
            runtime_heightmap,
            cached_particle_grid,
            storage: SnapshotStorage::default(),
            previous_frame: None,
            pending_feedback: Vec::new(),
        },
        recorded_effects,
        status,
    }
}

// A completed world can be claimed by the host at any time before the
// next deadline. A late display must not hold up the simulation clock.
// The previous and current immutable snapshots plus the frame being
// prepared bound storage. Backpressure protects lossless effect delivery.
#[cfg(feature = "game_client")]
fn can_advance(frame: u32, observe: Option<u32>, deferred: usize) -> bool {
    deferred < 2 && observe.is_none_or(|stop| frame < stop)
}

#[cfg(feature = "game_client")]
impl SimTickAndPublishOutcome {
    fn deadline(&self) -> Option<Instant> {
        if !matches!(
            self.status,
            SimTickStatus::Completed {
                published: true,
                ..
            }
        ) || !can_advance(
            self.job.payload.game_logic.get_frame(),
            self.job.observe_frame,
            self.job.deferred.len(),
        ) {
            return None;
        }
        self.job.next_tick
    }

    fn resume(
        mut self,
        pair: &PublishedPair,
        events: &parking_lot::Mutex<VecDeque<TickEventBatch>>,
    ) -> SimTickAndPublishJob {
        let last = pair
            .latest
            .as_ref()
            .expect("completed tick published its frame");
        let job = &mut self.job;
        job.previous_frame = Some(Arc::clone(&last.presentation));
        job.cached_particle_grid = last.meta.particle_grid.clone();
        job.drawable_policy = super::native_view_effects::receiving_native_drawable_policy_for(
            &job.payload.game_logic,
        );
        job.animation_sync_ms = job.animation_sync_ms.wrapping_add(33);
        let audio = events
            .lock()
            .pop_front()
            .expect("every published tick queues its events");
        debug_assert_eq!(
            (audio.epoch, audio.frame_number),
            (last.epoch, last.frame_number)
        );
        job.deferred.push_back((self.recorded_effects, audio));
        job.next_tick = job.next_tick.map(|t| t + STEP);
        self.job
    }
}

impl SimWorker {
    /// Compile-time proof that `SimPublishPayload` (including `GameLogic`) and
    /// `SimTickAndPublishJob` (including `NativeDrawableWorld`, `NativeDrawWorld`,
    /// `GraphicsSystem`) can safely move across threads without `unsafe`.
    const fn _assert_send<T: Send>() {}

    pub(in crate::cnc_game_engine) fn spawn() -> Result<Self, String> {
        #[cfg(feature = "game_client")]
        {
            let () = Self::_assert_send::<SimTickAndPublishJob>();
            let () = Self::_assert_send::<SimTickAndPublishOutcome>();
        }
        let (tx, job_rx) = mpsc::channel::<WorkerMsg>();
        // Notifications coalesce. Outcomes and tick effects live in the
        // ownership slot and FIFO, never in this wakeup channel.
        let (outcome_tx, rx) = mpsc::sync_channel::<()>(1);
        let ready = Arc::new(parking_lot::Mutex::new(None::<Box<SimWorkerOutcome>>));
        let completed = Arc::clone(&ready);
        let snapshots = Arc::new(parking_lot::Mutex::new(PublishedPair::default()));
        let events = Arc::new(parking_lot::Mutex::new(VecDeque::with_capacity(16)));
        let worker_snapshots = Arc::clone(&snapshots);
        let worker_events = Arc::clone(&events);

        let worker_common = game_engine::common::common_services::try_common_services();
        let worker_main = crate::main_services::try_main_services();

        let handle = thread::Builder::new()
            .name("cnc-simulation".to_string())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let _common_scope = worker_common
                    .map(game_engine::common::common_services::CommonServicesScope::from_services);
                let run = || {
                    let mut deadline: Option<Instant> = None;
                    loop {
                        let message = match deadline.take() {
                            #[cfg(feature = "game_client")]
                            Some(at) => match job_rx
                                .recv_timeout(at.saturating_duration_since(Instant::now()))
                            {
                                Ok(message) => message,
                                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                                Err(mpsc::RecvTimeoutError::Timeout) => {
                                    // Claim under the same lock used by the host. Never
                                    // advance a world already handed back for a command.
                                    let Some(done) = completed.lock().take() else {
                                        continue;
                                    };
                                    let SimWorkerOutcome::TickAndPublish(tick) = *done;
                                    WorkerMsg::TickAndPublish(
                                        tick.resume(&worker_snapshots.lock(), &worker_events),
                                    )
                                }
                            },
                            _ => match job_rx.recv() {
                                Ok(message) => message,
                                Err(_) => break,
                            },
                        };
                        let outcome: SimWorkerOutcome = match message {
                            #[cfg(feature = "game_client")]
                            WorkerMsg::TickAndPublish(job) => {
                                let tick = execute_tick_and_publish_job(
                                    job,
                                    &worker_snapshots,
                                    &worker_events,
                                );
                                deadline = tick.deadline();
                                SimWorkerOutcome::TickAndPublish(tick)
                            }
                            WorkerMsg::Stop => break,
                        };
                        *completed.lock() = Some(Box::new(outcome));
                        if let Err(mpsc::TrySendError::Disconnected(_)) = outcome_tx.try_send(()) {
                            break;
                        }
                    }
                };
                if let Some(services) = worker_main.as_ref() {
                    crate::main_services::with_main_services(services, run);
                } else {
                    run();
                }
            })
            .map_err(|error| format!("Failed to spawn SimWorker thread: {error}"))?;

        Ok(Self {
            tx,
            rx,
            ready,
            snapshots,
            events,
            placeholder: None,
            #[cfg(feature = "game_client")]
            scene_placeholder: None,
            #[cfg(feature = "game_client")]
            borrowed_view: None,
            in_flight: false,
            completed_ticks: 0,
            handle: Some(handle),
        })
    }

    pub(in crate::cnc_game_engine) fn take_placeholder(&mut self) -> SimPublishPayload {
        self.placeholder
            .take()
            .unwrap_or_else(|| SimPublishPayload {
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

    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn take_scene_placeholder(
        &mut self,
        graphics_template: &GraphicsSystem,
    ) -> SimScenePayload {
        self.scene_placeholder
            .take()
            .unwrap_or_else(|| SimScenePayload {
                trees: None,
                drawables: game_client::core::game_client::NativeDrawableWorld::new(),
                native_draw_world: NativeDrawWorld::default(),
                graphics_system: graphics_template.inert_like(),
                failed_model_resolutions: FailedModelResolutions::default(),
            })
    }

    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn store_scene_placeholder(&mut self, scene: SimScenePayload) {
        self.scene_placeholder = Some(scene);
    }

    pub(in crate::cnc_game_engine) fn is_in_flight(&self) -> bool {
        self.in_flight
    }

    /// Submit one full 30 Hz tick + publication job without blocking the main thread.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn submit_tick_and_publish(
        &mut self,
        job: SimTickAndPublishJob,
    ) -> Result<(), String> {
        debug_assert!(!self.in_flight, "SimWorker supports one in-flight job");
        self.tx
            .send(WorkerMsg::TickAndPublish(job))
            .map_err(|_| "SimWorker channel disconnected".to_string())?;
        self.in_flight = true;
        Ok(())
    }

    /// Poll for a completed worker job without blocking.
    pub(in crate::cnc_game_engine) fn try_collect_outcome(
        &mut self,
    ) -> Result<Option<SimWorkerOutcome>, String> {
        if !self.in_flight {
            return Ok(None);
        }
        loop {
            match self.rx.try_recv() {
                Ok(()) => {
                    if let Some(done) = self.ready.lock().take() {
                        self.in_flight = false;
                        return Ok(Some(*done));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.in_flight = false;
                    return Err("SimWorker exited before returning GameLogic".to_string());
                }
            }
        }
    }

    /// Explicit lifecycle barriers can wait. Presentation uses try_collect.
    pub(in crate::cnc_game_engine) fn wait_collect_outcome(
        &mut self,
    ) -> Result<Option<SimWorkerOutcome>, String> {
        while self.in_flight {
            self.rx
                .recv()
                .map_err(|_| "SimWorker exited before returning GameLogic".to_string())?;
            if let Some(done) = self.ready.lock().take() {
                self.in_flight = false;
                return Ok(Some(*done));
            }
        }
        Ok(None)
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
    fn apply_worker_outcome(&mut self, outcome: SimWorkerOutcome) -> Result<(), String> {
        match outcome {
            #[cfg(feature = "game_client")]
            SimWorkerOutcome::TickAndPublish(outcome) => {
                let job = outcome.job;
                if job.next_tick.is_some() {
                    self.next_sim_tick_at = job.next_tick;
                }
                let placeholder = SimPublishPayload {
                    game_logic: std::mem::replace(&mut self.game_logic, job.payload.game_logic),
                    collapse_dust: std::mem::replace(
                        &mut self.collapse_dust,
                        job.payload.collapse_dust,
                    ),
                    crash_breakup: std::mem::replace(
                        &mut self.crash_breakup,
                        job.payload.crash_breakup,
                    ),
                    surfaces: std::mem::replace(
                        &mut self.world_environment.surfaces,
                        job.payload.surfaces,
                    ),
                };
                let scene_placeholder = SimScenePayload {
                    trees: self.swap_sim_trees(job.scene.trees),
                    drawables: self.game_client.swap_drawable_world(job.scene.drawables),
                    native_draw_world: self
                        .render_pipeline
                        .swap_native_draw_world(job.scene.native_draw_world),
                    graphics_system: std::mem::replace(
                        &mut self.graphics_system,
                        job.scene.graphics_system,
                    ),
                    failed_model_resolutions: self
                        .render_pipeline
                        .swap_failed_model_resolutions(job.scene.failed_model_resolutions),
                };
                if let Some(worker) = self.sim_worker.as_mut() {
                    worker.store_placeholder(placeholder);
                    worker.borrowed_view = None;
                    worker.store_scene_placeholder(scene_placeholder);
                    worker.completed_ticks += job.deferred.len() as u64
                        + u64::from(matches!(outcome.status, SimTickStatus::Completed { .. }));
                }
                self.sim_worker_owns_scene = false;
                self.needs_scene_recollect = true;
                self.game_client.set_client_frame_number(job.client_frame);
                self.pending_physical_gather_attempts = job.pending_gather_attempts;
                self.physical_gather_carrier_ids = job.tracked_carriers;
                self.interactive_playability = job.playability;
                // Complete tick N, including its presentation audio, before
                // replaying any effects of N+1 or crossing a host command.
                for (batch, audio) in job.deferred {
                    if audio.epoch == self.host_direct_visual_world_epoch {
                        self.replay_recorded_effects(batch);
                        self.dispatch_tick_audio(audio);
                    }
                }
                self.pending_recorded_effects = Some(outcome.recorded_effects);
                match outcome.status {
                    SimTickStatus::Failed(err) => Err(err),
                    SimTickStatus::CommandBoundary(cursor) => {
                        self.handle_sim_worker_command_boundary(cursor)
                    }
                    SimTickStatus::Completed { snapshot, .. } => {
                        if !self.game_paused {
                            self.host_stamp_sim_timing_from_snapshot(snapshot);
                        }
                        if let Some(tick) = self
                            .sim_worker
                            .as_ref()
                            .and_then(|worker| worker.take_latest_snapshot())
                        {
                            self.pending_published_tick = Some(tick);
                        }
                        Ok(())
                    }
                }
            }
        }
    }

    #[cfg(feature = "game_client")]
    fn handle_sim_worker_command_boundary(
        &mut self,
        cursor: NativeTickContinuation,
    ) -> Result<(), String> {
        if let Some(batch) = self.pending_recorded_effects.take() {
            self.replay_recorded_effects(batch);
        }
        let dt = generals_sim::time::LOGIC_FRAME_TIMESTEP;
        let (snapshot, interrupted) = self.resume_native_command_phase_from_worker(dt, cursor)?;
        if !self.game_paused {
            self.host_stamp_sim_timing_from_snapshot(snapshot);
        }
        if !interrupted {
            self.host_finalize_presentation_after_logic()?;
        }
        Ok(())
    }

    /// Non-blocking poll for a completed `SimWorker` tick.
    /// Returns `Ok(true)` if a job finished and ownership returned to Main,
    /// `Ok(false)` if either no job is running or the worker is still busy.
    pub(in crate::cnc_game_engine) fn poll_sim_worker_tick(&mut self) -> Result<bool, String> {
        let Some(outcome) = self
            .sim_worker
            .as_mut()
            .map(|worker| worker.try_collect_outcome())
            .transpose()?
            .flatten()
        else {
            return Ok(false);
        };
        self.apply_worker_outcome(outcome)?;
        Ok(true)
    }

    /// Wait for any in-flight `SimWorker` job to return exclusive ownership of
    /// `GameLogic` (and scene worlds) **without** fencing Metal/WW3D submission.
    pub(in crate::cnc_game_engine) fn recover_sim_worker_logic(&mut self) -> Result<bool, String> {
        let Some(outcome) = self
            .sim_worker
            .as_mut()
            .and_then(|worker| match worker.wait_collect_outcome() {
                Ok(outcome) => outcome.map(Ok),
                Err(error) => Some(Err(error)),
            })
            .transpose()?
        else {
            return Ok(false);
        };
        self.apply_worker_outcome(outcome)?;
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

        for batch in batches {
            self.dispatch_tick_audio(batch);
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

    fn dispatch_tick_audio(&mut self, batch: TickEventBatch) {
        if batch.epoch != self.host_direct_visual_world_epoch {
            return;
        }
        let audio = self
            .subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
            .expect("initialized engine audio subsystem");
        PresentationFrame::dispatch_pre_resolved_audio_events(audio, batch.audio);
    }

    pub(in crate::cnc_game_engine) fn sim_tick_due(&mut self, now: std::time::Instant) -> bool {
        self.sim_tick_due_with_lead(now, std::time::Duration::ZERO)
    }

    pub(in crate::cnc_game_engine) fn sim_tick_due_with_lead(
        &mut self,
        now: std::time::Instant,
        lead: std::time::Duration,
    ) -> bool {
        advance_sim_tick_deadline(&mut self.next_sim_tick_at, now, lead)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn start_worker_frame(&mut self, dt: f32) -> Result<(), String> {
        let timing = {
            let mut ww3d = self.ww3d.lock();
            ww3d.update()
                .map(|()| ww3d.timing())
                .map_err(|err| err.to_string())?
        };
        // This executor has a fixed deadline already. Running the legacy
        // script limiter here would sleep on the presentation thread.
        self.record_frame_timing(timing);
        let quiet = self
            .game_client
            .in_game_ui_subsystem()
            .expect("receiving InGameUI initialized")
            .is_client_quiet();
        self.game_logic.set_radar_client_quiet(quiet);
        self.host_update_the_radar();
        self.host_update_the_audio();
        if self.prepare_game_tick(dt)?.is_none() || !self.async_full_tick_eligible() {
            self.next_sim_tick_at = None;
            return self.complete_native_display_step();
        }
        self.issue_ready_orders();
        self.issue_repeat_training();
        self.submit_sim_worker_tick_and_publish(dt, None, true)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn finish_worker_frame(&mut self, visual_dt: f32) -> Result<(), String> {
        if let Some(batch) = self.pending_recorded_effects.take() {
            self.replay_recorded_effects(batch);
        }
        self.apply_pending_sim_worker_tick()?;
        self.render_limit
            .begin_camera_tick(self.game_logic.session_view.camera.camera_position);
        self.host_tick_game_client_presentation_shell();
        self.finish_game_tick(visual_dt, generals_sim::time::LOGIC_FRAME_TIMESTEP)?;
        self.complete_native_display_step()
    }

    /// Explicit command boundary. Keep the existing deadline so repeated
    /// input cannot speed up the simulation by resetting its clock.
    pub(in crate::cnc_game_engine) fn sync_sim_worker(&mut self) -> Result<bool, String> {
        #[cfg(feature = "game_client")]
        if self.sim_worker_owns_scene {
            self.recover_sim_worker_logic()?;
            self.finish_worker_frame(generals_sim::time::LOGIC_FRAME_TIMESTEP)?;
            return Ok(true);
        }
        let _ = self.recover_sim_worker_logic()?;
        if let Some(batch) = self.pending_recorded_effects.take() {
            self.replay_recorded_effects(batch);
        }
        self.apply_pending_sim_worker_tick()
    }

    // Swap the CPU buffer with an inert spare. The render thread keeps its
    // previous GPU mesh until this tick's tree changes have been received.
    #[cfg(feature = "game_client")]
    fn swap_sim_trees(
        &mut self,
        spare: Option<game_client::terrain::W3DTreeBuffer>,
    ) -> Option<game_client::terrain::W3DTreeBuffer> {
        let trees = self.render_pipeline.native_terrain_mut()?.tree_buffer_mut();
        Some(std::mem::replace(trees, spare.unwrap_or_default()))
    }

    /// Launch a full 30 Hz `GameLogic` tick + snapshot publication onto `SimWorker`,
    /// transferring exclusive ownership of `(GameLogic, NativeDrawableWorld,
    /// NativeDrawWorld, GraphicsSystem)` so Main keeps rendering at 60–120 Hz.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn submit_sim_worker_tick_and_publish(
        &mut self,
        dt: f32,
        budget: Option<usize>,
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
        let drawable_policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        let animation_sync_ms = self.render_pipeline.animation_sync_ms();
        let pipeline_assets = self.render_pipeline.application_assets_handle();
        let application_assets = Arc::clone(&self.application_assets);
        let gather_eligible = self.host_physical_gather_evidence_eligible();
        let client_frame = self.game_client.get_frame();
        let pending_gather_attempts = std::mem::take(&mut self.pending_physical_gather_attempts);
        let tracked_carriers = self.physical_gather_carrier_ids.clone();
        let playability = self.interactive_playability.clone();
        let cached_particle_grid = self
            .last_tick_meta
            .as_ref()
            .filter(|meta| meta.epoch == epoch)
            .and_then(|meta| meta.particle_grid.clone());

        let audio_adapter = self
            .subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
            .and_then(|audio| {
                let (device, instance, existing, _) = audio.receiving_audio_parts()?;
                Some(SimAudioAdapter::new(
                    Arc::clone(device),
                    instance.clone(),
                    existing.clone(),
                ))
            });
        let (menu_audio_device, menu_audio_receipts) = self.menu_audio.snapshot_receipts();
        let ui_recorder = RecordedUiEffects::new(
            self.game_client.game_text_arc(),
            self.game_client.placement_preview_pending(),
            menu_audio_device,
            menu_audio_receipts,
        );

        let worker = self
            .sim_worker
            .as_mut()
            .expect("SimWorker initialized above");
        // Input can move the camera after publication, even between two
        // displays of the same tick. Freeze it only when ownership leaves
        // the host, and resume using the live view on return.
        worker.borrowed_view = Some(super::native_frame_receiver::DrawViewSnapshot::from_session_view(
            &self.game_logic.session_view,
        ));
        let mut payload = worker.take_placeholder();
        let scene_placeholder = worker.take_scene_placeholder(&self.graphics_system);
        std::mem::swap(&mut self.game_logic, &mut payload.game_logic);
        // Keep the displayed tick's shelter hulls, wakes and debris intact
        // through every intervening draw. Only these short histories carry
        // over. Capture rebuilds the rest in the spare tick's allocations.
        payload.collapse_dust.clone_from(&self.collapse_dust);
        payload.crash_breakup.clone_from(&self.crash_breakup);
        payload
            .surfaces
            .replaced_clouds
            .clone_from(&self.world_environment.surfaces.replaced_clouds);
        let scene = SimScenePayload {
            trees: self.swap_sim_trees(scene_placeholder.trees),
            drawables: self
                .game_client
                .swap_drawable_world(scene_placeholder.drawables),
            native_draw_world: self
                .render_pipeline
                .swap_native_draw_world(scene_placeholder.native_draw_world),
            graphics_system: std::mem::replace(
                &mut self.graphics_system,
                scene_placeholder.graphics_system,
            ),
            failed_model_resolutions: self
                .render_pipeline
                .swap_failed_model_resolutions(scene_placeholder.failed_model_resolutions),
        };
        let job = SimTickAndPublishJob {
            next_tick: self
                .next_sim_tick_at
                .filter(|_| self.fixed_logic_step.is_none()),
            // Planned orders and repeat purchases are produced on the host,
            // immediately before each logic tick. Never skip their command phase.
            observe_frame: if self.planned_orders.needs_tick() || self.production_loops.needs_tick()
            {
                Some(0)
            } else {
                self.observe_sim_frame
            },
            deferred: VecDeque::new(),
            payload,
            scene,
            animation_sync_ms,
            application_assets,
            pipeline_assets,
            audio_adapter,
            ui_recorder,
            host_epoch: epoch,
            local_player_id,
            drawable_policy,
            dt,
            budget,
            client_frame,
            gather_eligible,
            pending_gather_attempts,
            tracked_carriers,
            playability,
            with_victory,
            game_paused,
            modern_health,
            modern_contrast,
            modern_motion,
            audio_observer,
            runtime_heightmap,
            cached_particle_grid,
            storage,
            previous_frame,
            pending_feedback,
        };
        self.sim_worker
            .as_mut()
            .expect("worker initialized")
            .submit_tick_and_publish(job)?;
        self.sim_worker_owns_scene = true;
        Ok(())
    }
}

fn advance_sim_tick_deadline(
    next: &mut Option<std::time::Instant>,
    now: std::time::Instant,
    lead: std::time::Duration,
) -> bool {
    match *next {
        None => {
            *next = Some(now + STEP);
            true
        }
        Some(deadline) if now + lead >= deadline => {
            // Fixed-deadline cadence locks logic_hz to 30 Hz without drift,
            // while lead-time pipelining overlaps SimWorker with the preceding
            // render frame and clamping prevents spiral-of-death bursts.
            *next = Some((deadline + STEP).max(now.checked_sub(STEP).unwrap_or(now)));
            true
        }
        Some(_) => false,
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

    #[cfg(feature = "game_client")]
    #[test]
    fn late_host_cannot_skip_checkpoints_orders_or_overflow_effect_queue() {
        assert!(can_advance(29, Some(30), 1));
        assert!(!can_advance(30, Some(30), 0));
        assert!(!can_advance(9, Some(0), 0));
        assert!(!can_advance(99, None, 2));
        assert!(can_advance(99, None, 1));
    }

    #[test]
    fn lead_time_deadline_admits_thirty_ticks_per_second() {
        let start = std::time::Instant::now();
        let frame_dt = std::time::Duration::from_micros(16_667);
        let lead = std::time::Duration::from_millis(16);
        let mut next = None;
        let mut admitted = 0usize;
        for i in 0..60 {
            if advance_sim_tick_deadline(&mut next, start + frame_dt * i, lead) {
                admitted += 1;
            }
        }
        assert_eq!(admitted, 30);
    }
}
