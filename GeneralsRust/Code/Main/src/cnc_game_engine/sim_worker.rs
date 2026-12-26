//! A single handoff publishes the simulation result and its ordered effects.
//! During autonomous ticks the renderer retains the displayed snapshot, the
//! worker reads the last completed snapshot and writes a third. The host can
//! claim a completed job between ticks. A later visual replaces only the
//! image, never the events accumulated since the last claim.
//!
//! Design invariants:
//! - No process statics / globals: `SimWorker` is an owned field on `CnCGameEngine`.
//! - Exclusive ownership: `GameLogic`
//!   lives either on `CnCGameEngine` OR inside the worker job — never both at
//!   once (compile-time race freedom, zero `unsafe`).
//! - The worker cannot advance past an ordered host command, a pending
//!   letterbox transition, or a full effect queue.
//! - Real-time native play uses this worker by default. Replay, headless,
//!   and fixed-step test drivers keep their explicit host clocks.
//! - A browser has no thread to give, so there `submit` runs the tick itself
//!   and leaves the result in the same slot for the next poll.

#[cfg(feature = "game_client")]
use super::recorded_effects::RecordedTerrainEffects;
use super::recorded_effects::{RecordedEffectBatch, RecordedUiEffects, SimAudioAdapter};
use super::tick_meta::{PublishedTickMeta, SimFeedback};
use crate::game_logic::host_eva_log::EvaOperation;
use crate::game_logic::{
    GameLogic, NativeTickContinuation, NativeTickProgress, ObjectId, SimTimingSnapshot,
};
use crate::graphics::GraphicsSystem;
use crate::graphics::render_pipeline::{FailedModelResolutions, NativeDrawWorld};
use crate::presentation_frame::PresentationEvent;
use crate::presentation_frame::{
    PreResolvedPresentationAudio, PresentationFrame, render_worker::SnapshotStorage,
};
use std::collections::HashSet;
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, Sender},
};
#[cfg(not(target_arch = "wasm32"))]
use std::thread::{self, JoinHandle};
use std::time::Duration;
use crate::platform::MonotonicInstant as Instant;

const STEP: Duration = super::run_loop::HEADLESS_LOGIC_INTERVAL;
// The host and the autonomous worker must agree on when to start the same
// tick. Presentation never changes the gameplay timestep.
pub(super) const PRESENT_LEAD: Duration = Duration::from_millis(16);

/// A command or save needs the very next completed world. Reserve it before
/// waiting so a late worker can't reclaim it for another catch-up tick.
struct Handoff<T> {
    completed: Option<T>,
    requested: bool,
}

impl<T> Handoff<T> {
    fn new() -> Self {
        Self {
            completed: None,
            requested: false,
        }
    }

    fn publish(&mut self, value: T) {
        debug_assert!(self.completed.is_none());
        self.completed = Some(value);
    }

    fn reserve_for_host(&mut self) -> bool {
        self.requested = true;
        self.completed.is_some()
    }

    fn take_for_host(&mut self) -> Option<T> {
        // A notification can arrive after the worker reclaimed the result.
        // In that race reserve the next result, so an overdue simulation
        // cannot continuously win every deadline against an active renderer.
        let value = self.completed.take();
        self.requested = value.is_none();
        value
    }

    fn take_for_next_tick(&mut self) -> Option<T> {
        if self.requested {
            None
        } else {
            self.completed.take()
        }
    }
}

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

/// One match allocation throughout ordinary ticks, catch-up, and handback.
/// Only the renderer histories are double-buffered.
#[cfg(feature = "game_client")]
struct SimPublishPayload {
    game_logic: Box<GameLogic>,
    visuals: TickVisuals,
}

#[cfg(feature = "game_client")]
#[derive(Default)]
struct TickVisuals {
    collapse_dust: super::collapse_dust::CollapseDustTracker,
    crash_breakup: super::crash_breakup::CrashBreakupTracker,
    gunfire: super::gunfire::GunfireTracker,
    surfaces: crate::presentation_frame::SurfaceDrawInputs,
}

/// Immutable snapshot published by `SimWorker` for consumption on the
/// main/render thread.
pub(in crate::cnc_game_engine) struct PublishedTick {
    events: TickEventBatch,
    /// Retain the adjacent pose only when the host missed a publication.
    predecessor: Option<Arc<PresentationFrame>>,
    pub presentation: Arc<PresentationFrame>,
    pub meta: Arc<PublishedTickMeta>,
    #[cfg(feature = "game_client")]
    pub material_observations:
        Result<Vec<super::presentation_materials::PreResolvedMaterialObservation>, String>,
}

/// Travels with the completed tick, including through autonomous catch-up.
pub(in crate::cnc_game_engine) struct TickEventBatch {
    pub epoch: u64,
    pub frame_number: u32,
    pub audio: PreResolvedPresentationAudio,
}

/// Callback rights for the installed world. No drawable, playback table,
/// particle manager, terrain stand or frame pose cache travels in a job.
#[cfg(feature = "game_client")]
struct SceneTick {
    trees: Option<game_client::core::scene_access::TickAccess<game_client::terrain::TreeStand>>,
    drawables: game_client::core::scene_access::TickAccess<game_client::core::game_client::NativeDrawableWorld>,
    native_draw_world: game_client::core::scene_access::TickAccess<NativeDrawWorld>,
    pub graphics_system: GraphicsSystem,
    pub failed_model_resolutions: FailedModelResolutions,
}

/// Complete inputs for one full 30 Hz `GameLogic` tick + snapshot publication.
#[cfg(feature = "game_client")]
pub(in crate::cnc_game_engine) struct SimTickAndPublishJob {
    next_tick: Option<Instant>,
    wall_period: Duration,
    observe_frame: Option<u32>,
    advanced: u32,
    deferred: TickBacklog,
    payload: SimPublishPayload,
    scene: SceneTick,
    animation: super::display_clock::AnimationClock,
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
    // Alongside the displayed snapshot, at most two writable buffers rotate:
    // the renderer's retired frame and a previous interpolation source.
    storage: [SnapshotStorage; 2],
    pub previous_frame: Option<Arc<PresentationFrame>>,
    pub pending_feedback: Vec<SimFeedback>,
}

/// Status returned when a full `TickAndPublish` job completes on `SimWorker`.
#[cfg(feature = "game_client")]
pub(in crate::cnc_game_engine) enum SimTickStatus {
    Completed {
        snapshot: SimTimingSnapshot,
        published: Box<PublishedTick>,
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

#[cfg(not(target_arch = "wasm32"))]
enum WorkerMsg {
    #[cfg(feature = "game_client")]
    TickAndPublish(SimTickAndPublishJob),
    Stop,
}

/// Values sampled on the owning simulation thread. The inspector never
/// borrows a running world or stalls the renderer to request a snapshot.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub(super) struct StepSample {
    pub tick: u32,
    pub work: crate::game_logic::TickWork,
    pub targets: usize,
    pub logic_ms: f32,
    pub pose_ms: f32,
    pub changes: usize,
    pub population: usize,
    pub awake: usize,
    pub sight: usize,
    pub cells: usize,
    pub paths: usize,
    pub fields: usize,
    pub fronts: usize,
    pub parcels: usize,
}

/// Bounded presentation handoff. The expensive world walk and all mesh work
/// happen outside the lock. Only immutable step data and vacant buffers cross.
#[cfg(feature = "game_client")]
#[derive(Default)]
struct StepExchange {
    // Cumulative, not a sampled last-frame cost. Bucket n ends at n ms.
    // The final bucket represents anything over 100 ms.
    tick_ms: Vec<u64>,
    sample: StepSample,
    late: std::collections::VecDeque<StepSample>,
    drain_until: Option<Instant>,
    pending: std::collections::VecDeque<crate::presentation_frame::render_worker::WorldStep>,
    spare: Vec<
        Vec<(
            crate::presentation_frame::render_worker::InterpKey,
            glam::Mat4,
        )>,
    >,
}

#[cfg(feature = "game_client")]
impl StepExchange {
    fn publish(&mut self, step: crate::presentation_frame::render_worker::WorldStep) {
        if self.pending.len() == MAX_BATCH as usize && let Some(oldest) = self.pending.pop_front() {
            self.spare.push(oldest.changes);
        }
        self.pending.push_back(step);
    }

    /// Polling can happen several times between draws. A wake is not a
    /// consumed pose. Keep the current anchor until the renderer drains its
    /// predecessors, with one catch-up batch as the hard latency bound.
    fn draw_before_handoff(&mut self, now: Instant) -> bool {
        if self.pending.len() < 2 {
            self.drain_until = None;
            return false;
        }
        let deadline = self.drain_until.get_or_insert_with(|| now + STEP * (MAX_BATCH - 1));
        now < *deadline
    }

    fn reset(&mut self) {
        self.drain_until = None;
        self.spare
            .extend(self.pending.drain(..).map(|step| step.changes));
    }
}

/// Dedicated simulation thread owned by one `CnCGameEngine`.
pub(in crate::cnc_game_engine) struct SimWorker {
    #[cfg(not(target_arch = "wasm32"))]
    tx: Sender<WorkerMsg>,
    #[cfg(target_arch = "wasm32")]
    done: mpsc::SyncSender<()>,
    rx: Receiver<()>,
    ready: Arc<parking_lot::Mutex<Handoff<Box<SimWorkerOutcome>>>>,
    #[cfg(feature = "game_client")]
    spare_visuals: TickVisuals,
    #[cfg(feature = "game_client")]
    pub(super) pending_viewport_size: Option<(u32, u32)>,
    #[cfg(feature = "game_client")]
    catch_up_storage: SnapshotStorage,
    in_flight: bool,
    pub(super) completed_ticks: u64,
    pub(super) wall_period: Duration,
    #[cfg(feature = "game_client")]
    steps: Arc<parking_lot::Mutex<StepExchange>>,
    pub(super) rendered_steps: u64,
    pub(super) surface_steps: u64,
    pub(super) skipped_surface_steps: u64,
    surface_origin: Option<Instant>,
    pub(super) surface_elapsed: Duration,
    pub(super) last_surface_step: Option<(u64, u32)>,
    pub(super) retained_motion_steps: u64,
    pub(super) retained_mesh_updates: u64,
    last_motion_step: Option<(u64, u32)>,
    pub(super) last_rendered_step: Option<(u64, u32)>,
    #[cfg(not(target_arch = "wasm32"))]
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
    steps: &parking_lot::Mutex<StepExchange>,
    displayed: Option<&PresentationFrame>,
) -> SimTickAndPublishOutcome {
    let SimTickAndPublishJob {
        mut payload,
        mut next_tick,
        wall_period,
        observe_frame,
        mut advanced,
        deferred,
        mut scene,
        mut animation,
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
        storage: [storage, spare],
        previous_frame,
        pending_feedback,
    } = job;

    let world_services = Arc::clone(&payload.game_logic.world_services);
    let (recorded_effects, status) = run_with_services(&world_services, || {
        for item in pending_feedback {
            super::tick_meta::apply_sim_feedback_item(&mut payload.game_logic, item);
        }

        let mut surface_impacts = Vec::new();
        let mut stand = scene.trees.as_mut().map(|access| access.borrow());
        let mut terrain_recorder = RecordedTerrainEffects {
            trees: stand.as_deref_mut(),
            ops: Vec::new(),
        };
        let drawable_audio_parts = audio_adapter.as_ref().map(SimAudioAdapter::audio_parts);
        let drawable_audio_device = drawable_audio_parts.as_ref().map(|(d, _)| d);
        let drawable_audio_instance = drawable_audio_parts.as_ref().map(|(_, i)| i);
        let mut unbound_events = Vec::new();
        let (progress, retire_tracks) = {
            let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
            let mut draw_world = scene.native_draw_world.borrow();
            let mut drawables = scene.drawables.borrow();
            let poses = draw_world.borrow_installed_poses(
                &mut scene.failed_model_resolutions,
                animation.millis(),
                pipeline_assets.clone(),
            );
            let drawable_owner = drawables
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
            view.set_motion_rules(payload.game_logic.motion_rules);
            let mut observe = |logic: &mut GameLogic| {
                crate::presentation_frame::WorldEnvironment::collect_impacts(
                    logic, local_player_id, &mut surface_impacts,
                );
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
            // Check the next deadline after each completed step. A costly
            // step can itself make another tick due. Share publication in
            // that case, retaining each command phase, fixed dt and RNG.
            let logic = payload.game_logic.as_mut();
            let can_batch = budget.is_none()
                && !game_paused
                && dt == generals_sim::time::LOGIC_FRAME_TIMESTEP;
            let mut batch_steps = 0;
            // A resumed job still draws against the original collection.
            if advanced == 0 {
                logic.worker_pose_changes = displayed.map(|_| Default::default());
            }
            let progress = loop {
                let started = Instant::now();
                let frame = logic.frame;
                let letterbox = logic.cinematic_letterbox();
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
                let result = logic.begin_native_logic_tick(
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
                if matches!(result, NativeTickProgress::Complete(_)) {
                    // Resolve with this step's ownership and shroud, even when
                    // several steps share a publication. A host command resumes
                    // on the main thread and drains there after completion.
                    let admitted = logic.process_audio_events_with_receiving_audio(
                        audio_observer,
                        audio_adapter.as_mut().map(|a| a as &mut dyn crate::game_logic::NativeAudioEffects),
                    );
                    if let Some(adapter) = audio_adapter.as_mut() {
                        adapter.queued_events.extend(admitted);
                    } else {
                        unbound_events.extend(admitted);
                    }
                }
                let completed = logic.frame.wrapping_sub(frame);
                advanced += completed;
                if completed == 1
                    && matches!(result, NativeTickProgress::Complete(_))
                    && let Some(base) = displayed
                    && logic.host_visual_world_epoch() == base.host_physics_visuals.world_epoch
                {
                    let simulated = Instant::now();
                    let vacant = steps.lock().spare.pop().unwrap_or_default();
                    let step = crate::presentation_frame::render_worker::WorldStep::capture(
                        logic, base, vacant,
                    );
                    let (sight, cells) = logic.vision_work();
                    let sample = StepSample {
                        tick: logic.frame,
                        work: logic.tick_work,
                        targets: logic.vision_targets_visited(),
                        logic_ms: (simulated - started).as_secs_f32() * 1000.,
                        pose_ms: simulated.elapsed().as_secs_f32() * 1000.,
                        changes: step.changes.len(),
                        population: logic.objects.registered_len(),
                        awake: logic.objects.awake_count(),
                        sight, cells,
                        paths: logic.pathfinding_system.pending_path_count(),
                        fields: logic.pathfinding_system.crowd_routes(),
                        fronts: logic.atmosphere.fronts().len(),
                        parcels: logic.atmosphere.parcels().len(),
                    };
                    let mut exchange = steps.lock();
                    exchange.sample = sample;
                    if started.elapsed() > STEP {
                        if exchange.late.len() == 16 {
                            exchange.late.pop_front();
                        }
                        exchange.late.push_back(sample);
                    }
                    let ms = started.elapsed().as_nanos().div_ceil(1_000_000).min(101) as usize;
                    if exchange.tick_ms.is_empty() { exchange.tick_ms.resize(102, 0); }
                    exchange.tick_ms[ms] += 1;
                    exchange.publish(step);
                }
                batch_steps += 1;
                if !can_batch
                    || completed != 1
                    || !another_step_due(
                        Instant::now(),
                        next_tick,
                        batch_steps,
                        logic.frame,
                        observe_frame,
                    )
                    || !matches!(result, NativeTickProgress::Complete(_))
                    || logic.cinematic_letterbox() != letterbox
                    || logic.is_paused()
                    || logic.visual_speed_multiplier() != 1.
                    || super::native_visual_time::simulation_frozen(logic, game_paused)
                    || (with_victory && logic.current_victory_observation().match_over)
                {
                    break result;
                }
                logic.advance_world_animations_for_presentation();
                logic.settle_ground_units();
                animation.advance(1);
                view.set_animation_sync_ms(animation.millis());
                next_tick = next_tick.map(|t| t + wall_period);
            };
            let retire_tracks = view.take_deferred_track_retirements();
            (progress, retire_tracks)
        };

        let (audio_receipts, audio_queued_events) = audio_adapter
            .as_mut()
            .map(SimAudioAdapter::take_outputs)
            .unwrap_or_else(|| (Vec::new(), unbound_events));
        let recorded_effects = RecordedEffectBatch {
            terrain_ops: terrain_recorder.ops,
            surface_impacts,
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
                    let publish_res = (|| -> Result<Box<PublishedTick>, String> {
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
                        payload.visuals.collapse_dust.observe(&frame, &payload.game_logic);
                        payload.visuals.crash_breakup.observe(&frame, &payload.game_logic);
                        payload.visuals.gunfire.observe(&frame, &payload.game_logic);
                        payload.visuals.surfaces.capture(&frame, &payload.game_logic);
                        crate::cnc_game_engine::slide_spray::capture(
                            &frame,
                            &payload.game_logic,
                            &mut payload.visuals.surfaces.spray,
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
                        Ok(Box::new(PublishedTick {
                            events: TickEventBatch {
                                epoch: host_epoch,
                                frame_number,
                                audio,
                            },
                            predecessor: if deferred.effects.is_empty() {
                                None
                            } else {
                                previous_frame
                            },
                            presentation,
                            meta,
                            material_observations,
                        }))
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
        if matches!(status, SimTickStatus::Completed { .. }) {
            payload.game_logic.settle_ground_units();
        }
        (recorded_effects, status)
    });

    SimTickAndPublishOutcome {
        job: SimTickAndPublishJob {
            payload,
            scene,
            next_tick,
            wall_period,
            observe_frame,
            advanced,
            deferred,
            animation,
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
            storage: [spare, SnapshotStorage::default()],
            previous_frame: None,
            pending_feedback: Vec::new(),
        },
        recorded_effects,
        status,
    }
}

/// One-shot receipts travel independently of the three visual buffers.
/// Never resolve audio from this history: each tick already resolved its
/// sounds against its own visibility, player relationships and positions.
#[derive(Default)]
pub(super) struct DeferredPresentation {
    events: Vec<PresentationEvent>,
    eva: Vec<EvaOperation>,
}

impl DeferredPresentation {
    #[cfg(feature = "game_client")]
    fn take_from(&mut self, frame: &mut PresentationFrame) {
        // Radar is a non-consuming snapshot of the pending UI queue. The
        // current snapshot already contains every message since the last drain.
        self.events.extend(
            frame
                .events
                .drain(..)
                .filter(|event| !matches!(event, PresentationEvent::RadarMessage { .. })),
        );
        self.eva.append(&mut frame.eva_delivery.operations);
    }

    pub(super) fn attach(mut self, frame: &mut PresentationFrame) {
        if !self.events.is_empty() {
            self.events.append(&mut frame.events);
            frame.events = self.events;
        }
        if !self.eva.is_empty() {
            self.eva.append(&mut frame.eva_delivery.operations);
            frame.eva_delivery.operations = self.eva;
        }
    }
}

// The number of writable snapshots says nothing about the length of the
// event FIFO. Budget the queued storage instead. This is a high-water mark,
// not a hard allocation limit: a tick is always admitted in its entirety.
#[cfg(feature = "game_client")]
const BACKLOG_BYTES: usize = 8 * 1024 * 1024;

#[cfg(feature = "game_client")]
#[derive(Default)]
struct TickBacklog {
    effects: Vec<(RecordedEffectBatch, TickEventBatch)>,
    presentation: DeferredPresentation,
    bytes: usize,
}

#[cfg(feature = "game_client")]
impl TickBacklog {
    fn retain(
        &mut self,
        batch: RecordedEffectBatch,
        mut events: TickEventBatch,
        frame: &mut PresentationFrame,
    ) {
        use std::mem::{size_of, size_of_val};
        debug_assert_eq!(events.frame_number, frame.frame.0);
        // An empty audio packet never consults the object-owner table.
        if events.audio.events.is_empty() {
            events.audio.locality = Default::default();
        }
        let locality = &events.audio.locality;
        self.bytes += size_of::<(RecordedEffectBatch, TickEventBatch)>()
            + batch.queued_bytes()
            + size_of_val(events.audio.events.as_slice())
            + locality.object_owners.capacity() * size_of::<(u32, i32)>()
            + locality.players.capacity()
                * size_of::<(i32, crate::game_logic::audio_dispatch_impl::LiveAudioPlayer)>()
            + size_of_val(frame.events.as_slice())
            + size_of_val(frame.eva_delivery.operations.as_slice());
        self.presentation.take_from(frame);
        self.effects.push((batch, events));
    }

    fn can_advance(&self, frame: u32, observe: Option<u32>) -> bool {
        self.bytes < BACKLOG_BYTES && observe.is_none_or(|stop| frame < stop)
    }
}

#[cfg(feature = "game_client")]
impl SimTickAndPublishOutcome {
    fn deadline(&self) -> Option<Instant> {
        let SimTickStatus::Completed { published, .. } = &self.status else {
            return None;
        };
        // The client changes control-bar state at this exact tick. It
        // must observe the transition before another snapshot replaces it.
        if !published.meta.letterbox_visibility.is_empty()
            || published.meta.letterbox_delivered_synchronously
            || published.meta.time_frozen
            || published.presentation.match_over
            || published.presentation.visual_speed_multiplier != 1.
            || !self
                .job
                .deferred
                .can_advance(published.meta.frame, self.job.observe_frame)
        {
            return None;
        }
        self.job.next_tick.map(|at| at - PRESENT_LEAD)
    }

    fn resume(mut self) -> SimTickAndPublishJob {
        let SimTickStatus::Completed { mut published, .. } = self.status else {
            unreachable!("only completed ticks have a deadline")
        };
        let job = &mut self.job;
        // The first autonomous step uses the spare. On the second, the
        // immediately preceding tick replaces the prior interpolation source.
        if let Some(retired) = published.predecessor {
            job.storage[0] = SnapshotStorage::reclaim(retired);
        }
        // This completed result was claimed exclusively under the handoff
        // lock. No reader of the displayed or preceding pose is modified.
        job.deferred.retain(
            self.recorded_effects,
            published.events,
            Arc::make_mut(&mut published.presentation),
        );
        job.previous_frame = Some(published.presentation);
        job.cached_particle_grid = published.meta.particle_grid.clone();
        job.drawable_policy = super::native_view_effects::receiving_native_drawable_policy_for(
            &job.payload.game_logic,
        );
        // 30 fixed steps are exactly one second, even across long stalls.
        job.animation.advance(1);
        job.next_tick = job.next_tick.map(|t| t + job.wall_period);
        self.job
    }
}

impl SimWorker {
    /// Compile-time proof that `SimPublishPayload` (including `GameLogic`) and
    /// the scoped scene access in `SimTickAndPublishJob` can cross threads safely.
    #[cfg(not(target_arch = "wasm32"))]
    const fn _assert_send<T: Send>() {}

    pub(in crate::cnc_game_engine) fn spawn() -> Result<Self, String> {
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        {
            let () = Self::_assert_send::<SimTickAndPublishJob>();
            let () = Self::_assert_send::<SimTickAndPublishOutcome>();
        }
        // Notifications coalesce. Outcomes and tick effects live in the
        // ownership slot and FIFO, never in this wakeup channel.
        let (outcome_tx, rx) = mpsc::sync_channel::<()>(1);
        let ready = Arc::new(parking_lot::Mutex::new(
            Handoff::<Box<SimWorkerOutcome>>::new(),
        ));
        #[cfg(feature = "game_client")]
        let steps = Arc::new(parking_lot::Mutex::new(StepExchange::default()));
        #[cfg(not(target_arch = "wasm32"))]
        let (tx, handle) = Self::start_thread(
            Arc::clone(&ready),
            outcome_tx,
            #[cfg(feature = "game_client")]
            steps.clone(),
        )?;

        Ok(Self {
            #[cfg(not(target_arch = "wasm32"))]
            tx,
            #[cfg(target_arch = "wasm32")]
            done: outcome_tx,
            rx,
            ready,
            #[cfg(feature = "game_client")]
            spare_visuals: TickVisuals::default(),
            #[cfg(feature = "game_client")]
            pending_viewport_size: None,
            #[cfg(feature = "game_client")]
            catch_up_storage: SnapshotStorage::default(),
            in_flight: false,
            completed_ticks: 0,
            // A private stress run offers the same fixed-step workload faster
            // than real time to measure spare capacity. Never scale physics,
            // animation dt, render settings, or the measured surface clock.
            wall_period: if std::env::var_os("GENERALS_CROWD_PROBE").is_some()
                && std::env::var_os("GENERALS_PROBE_HEADROOM").is_some()
            {
                Duration::from_nanos(1_000_000_000 / 32)
            } else {
                STEP
            },
            #[cfg(feature = "game_client")]
            steps,
            rendered_steps: 0,
            surface_steps: 0,
            skipped_surface_steps: 0,
            surface_origin: None,
            surface_elapsed: Duration::ZERO,
            last_surface_step: None,
            retained_motion_steps: 0,
            retained_mesh_updates: 0,
            last_motion_step: None,
            last_rendered_step: None,
            #[cfg(not(target_arch = "wasm32"))]
            handle: Some(handle),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_thread(
        completed: Arc<parking_lot::Mutex<Handoff<Box<SimWorkerOutcome>>>>,
        outcome_tx: mpsc::SyncSender<()>,
        #[cfg(feature = "game_client")] producer: Arc<parking_lot::Mutex<StepExchange>>,
    ) -> Result<(Sender<WorkerMsg>, JoinHandle<()>), String> {
        let (tx, job_rx) = mpsc::channel::<WorkerMsg>();
        let worker_common = game_engine::common::common_services::try_common_services();
        let worker_main = crate::main_services::try_main_services();

        let handle = thread::Builder::new()
            .name("cnc-simulation".to_string())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                #[cfg(all(target_os = "macos", feature = "game_client"))]
                crate::platform::macos::configure_simulation_thread();
                let _common_scope = worker_common
                    .map(game_engine::common::common_services::CommonServicesScope::from_services);
                let run = || {
                    let mut deadline: Option<Instant> = None;
                    #[cfg(feature = "game_client")]
                    let mut displayed = None;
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
                                    let Some(done) = completed.lock().take_for_next_tick() else {
                                        continue;
                                    };
                                    let SimWorkerOutcome::TickAndPublish(tick) = *done;
                                    WorkerMsg::TickAndPublish(tick.resume())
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
                                // A resumed job can inherit a newer *unseen* publication.
                                // Keep anchoring the stream to the last real host collection.
                                if job.advanced == 0 {
                                    displayed = job.previous_frame.clone();
                                }
                                let tick = execute_tick_and_publish_job(
                                    job,
                                    &producer,
                                    displayed.as_deref(),
                                );
                                deadline = tick.deadline();
                                SimWorkerOutcome::TickAndPublish(tick)
                            }
                            WorkerMsg::Stop => break,
                        };
                        completed.lock().publish(Box::new(outcome));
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

        Ok((tx, handle))
    }

    pub(in crate::cnc_game_engine) fn is_in_flight(&self) -> bool {
        self.in_flight
    }

    /// Submit one full 30 Hz tick + publication job without blocking the main thread.
    #[cfg(feature = "game_client")]
    fn submit_tick_and_publish(
        &mut self,
        job: SimTickAndPublishJob,
    ) -> Result<(), Box<SimTickAndPublishJob>> {
        assert!(!self.in_flight, "only one job can own the match");
        self.steps.lock().reset();
        #[cfg(target_arch = "wasm32")]
        {
            let displayed = job.previous_frame.clone();
            let tick = execute_tick_and_publish_job(job, &self.steps, displayed.as_deref());
            self.ready
                .lock()
                .publish(Box::new(SimWorkerOutcome::TickAndPublish(tick)));
            let _ = self.done.try_send(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(mpsc::SendError(WorkerMsg::TickAndPublish(job))) =
            self.tx.send(WorkerMsg::TickAndPublish(job))
        {
            // A disconnected receiver never took ownership. Return all rights
            // to the caller, including drawable access and pending feedback.
            return Err(Box::new(job));
        }
        self.in_flight = true;
        Ok(())
    }

    #[cfg(feature = "game_client")]
    pub(super) fn next_world_step(
        &self,
    ) -> Option<crate::presentation_frame::render_worker::WorldStep> {
        let mut exchange = self.steps.lock();
        let step = exchange.pending.pop_front()?;
        // A new step can arrive before the next host poll. Once this draw
        // has consumed all predecessors, the next backlog needs its own
        // deadline. Otherwise an expired timer discards a fresh pose.
        if exchange.pending.len() < 2 {
            exchange.drain_until = None;
        }
        Some(step)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn recycle_step(&self, step: crate::presentation_frame::render_worker::WorldStep) {
        self.steps.lock().spare.push(step.changes);
    }

    pub(super) fn latest_sample(&self) -> StepSample {
        #[cfg(feature = "game_client")]
        { self.steps.lock().sample }
        #[cfg(not(feature = "game_client"))]
        { StepSample::default() }
    }

    pub(super) fn slowest_recent_step(&self) -> Option<StepSample> {
        #[cfg(feature = "game_client")]
        {
            let steps = self.steps.lock();
            steps
                .late
                .iter()
                .filter(|s| steps.sample.tick.wrapping_sub(s.tick) < 150)
                .max_by(|a, b| (a.logic_ms + a.pose_ms).total_cmp(&(b.logic_ms + b.pose_ms)))
                .copied()
        }
        #[cfg(not(feature = "game_client"))]
        {
            None
        }
    }

    pub(super) fn tick_histogram(&self) -> Vec<u64> {
        #[cfg(feature = "game_client")]
        { self.steps.lock().tick_ms.clone() }
        #[cfg(not(feature = "game_client"))]
        { Vec::new() }
    }

    pub(super) fn record_rendered_step(&mut self, epoch: u64, tick: u32, surface: bool) {
        if surface && self.last_surface_step.is_none_or(|(world, last)| world != epoch || tick > last) {
            // Timestamp the first visible draw of each new world. Repeated
            // draws and offscreen work cannot move the measurement endpoint.
            let now = Instant::now();
            self.surface_elapsed = now - *self.surface_origin.get_or_insert(now);
            if let Some((world, last)) = self.last_surface_step && world == epoch {
                self.skipped_surface_steps += u64::from(tick - last - 1);
            }
            self.last_surface_step = Some((epoch, tick));
            self.surface_steps += 1;
        }
        if self
            .last_rendered_step
            .is_none_or(|(world, last)| world != epoch || tick > last)
        {
            self.last_rendered_step = Some((epoch, tick));
            self.rendered_steps += 1;
        }
    }

    pub(super) fn record_motion_draw(&mut self, epoch: u64, tick: u32, moved: usize) {
        if moved > 0 && self.last_motion_step != Some((epoch, tick)) {
            self.last_motion_step = Some((epoch, tick));
            self.retained_motion_steps += 1;
            self.retained_mesh_updates += moved as u64;
        }
    }

    /// Poll without waiting. A stale wake reserves the next completed tick.
    pub(in crate::cnc_game_engine) fn try_collect_outcome(
        &mut self,
    ) -> Result<Option<SimWorkerOutcome>, String> {
        if !self.in_flight {
            return Ok(None);
        }
        // Atomically decide whether to take this publication. Polls while
        // the worker is still building it must not spend the drain budget.
        // The producer releases the step lock before publishing a result.
        let mut ready = self.ready.lock();
        #[cfg(feature = "game_client")]
        if !ready.requested && ready.completed.is_some()
            && self.steps.lock().draw_before_handoff(Instant::now())
        {
            return Ok(None);
        }
        loop {
            match self.rx.try_recv() {
                Ok(()) => {
                    if let Some(done) = ready.take_for_host() {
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
        if self.in_flight {
            self.ready.lock().reserve_for_host();
        }
        while self.in_flight {
            if self.rx.recv().is_err() {
                self.in_flight = false;
                return Err("SimWorker exited before returning GameLogic".into());
            }
            if let Some(done) = self.ready.lock().take_for_host() {
                self.in_flight = false;
                return Ok(Some(*done));
            }
        }
        Ok(None)
    }
}

#[cfg(feature = "game_client")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum TickReturn {
    Publish,
    Rejected,
    Shutdown,
}

impl super::CnCGameEngine {
    /// Reserve the next completed match for input without parking the UI thread.
    /// The worker and the host take the same lock before starting another tick.
    pub(super) fn request_input_turn(&self) {
        if let Some(worker) = self.sim_worker.as_ref().filter(|w| w.is_in_flight()) {
            worker.ready.lock().reserve_for_host();
        }
    }

    /// Restore exclusive access before any event can run. A rejected submit
    /// still owns its unsent messages and has produced no new presentation.
    #[cfg(feature = "game_client")]
    fn reclaim_tick(
        &mut self,
        job: SimTickAndPublishJob,
        action: TickReturn,
    ) -> Result<TickBacklog, String> {
        let SimPublishPayload { game_logic, mut visuals } = job.payload;
        if self.host_direct_visual_world_epoch != job.host_epoch {
            return Err("world replaced before the simulation handoff".into());
        }
        self.game_logic.finish_tick(job.host_epoch, game_logic)?;
        if let Some(access) = job.scene.trees {
            self.render_pipeline.native_terrain_mut()
                .expect("terrain replaced during tick").tree_buffer_mut().stand.finish_tick(access);
        }
        self.game_client.finish_drawable_tick(job.scene.drawables);
        self.render_pipeline.finish_draw_tick(job.scene.native_draw_world);
        self.pending_physical_gather_attempts = job.pending_gather_attempts;
        if action == TickReturn::Publish {
            // A pause or speed change can retire the clock while this job
            // is still in flight. Never restore debt from that old clock.
            self.next_sim_tick_at = self.next_sim_tick_at.and(job.next_tick);
            std::mem::swap(&mut self.collapse_dust, &mut visuals.collapse_dust);
            std::mem::swap(&mut self.crash_breakup, &mut visuals.crash_breakup);
            std::mem::swap(&mut self.gunfire, &mut visuals.gunfire);
            std::mem::swap(&mut self.world_environment.surfaces, &mut visuals.surfaces);
            self.graphics_system.publish_models(job.scene.graphics_system);
            self.render_pipeline.publish_model_misses(job.scene.failed_model_resolutions);
            self.game_client.set_client_frame_number(job.client_frame);
            self.physical_gather_carrier_ids = job.tracked_carriers;
            self.interactive_playability = job.playability;
            self.needs_scene_recollect = true;
            self.apply_deferred_camera_resize();
            self.game_logic.worker_pose_changes = None;
        } else if action == TickReturn::Rejected {
            for event in job.pending_feedback.into_iter().rev() {
                self.sim_feedback.push_front(event);
            }
        }
        if let Some(worker) = self.sim_worker.as_mut() {
            let [unused, _] = job.storage;
            worker.catch_up_storage = unused;
            worker.spare_visuals = visuals;
            worker.completed_ticks += u64::from(job.advanced);
        }
        Ok(job.deferred)
    }

    /// Join even on disconnect. Destruction must not resume a command, play
    /// audio or publish another frame as a side effect of returning the world.
    pub(super) fn recover_sim_worker_for_shutdown(&mut self) -> Result<(), String> {
        let result = self.sim_worker.as_mut().map(SimWorker::wait_collect_outcome);
        drop(self.sim_worker.take());
        #[cfg(feature = "game_client")]
        if let Some(SimWorkerOutcome::TickAndPublish(tick)) = result.transpose()?.flatten() {
            self.reclaim_tick(tick.job, TickReturn::Shutdown)?;
        }
        Ok(())
    }

    fn apply_worker_outcome(&mut self, outcome: SimWorkerOutcome) -> Result<(), String> {
        match outcome {
            #[cfg(feature = "game_client")]
            SimWorkerOutcome::TickAndPublish(outcome) => {
                let job = outcome.job;
                let epoch = job.host_epoch;
                let deferred = self.reclaim_tick(job, TickReturn::Publish)?;
                // Complete tick N, including its presentation audio, before
                // replaying any effects of N+1 or crossing a host command.
                for (batch, audio) in deferred.effects {
                    if audio.epoch == self.host_direct_visual_world_epoch {
                        self.replay_recorded_effects(batch);
                        self.dispatch_tick_audio(audio);
                    }
                }
                self.pending_recorded_effects = Some(outcome.recorded_effects);
                match outcome.status {
                    SimTickStatus::Failed(err) => Err(err),
                    SimTickStatus::CommandBoundary(cursor) => self
                        .handle_sim_worker_command_boundary(
                            cursor,
                            deferred.presentation,
                            epoch,
                        ),
                    SimTickStatus::Completed {
                        snapshot,
                        mut published,
                    } => {
                        if published.predecessor.is_some() {
                            deferred.presentation
                                .attach(Arc::make_mut(&mut published.presentation));
                        }
                        if !self.game_paused {
                            self.host_stamp_sim_timing_from_snapshot(snapshot);
                        }
                        self.pending_published_tick = Some(published);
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
        receipts: DeferredPresentation,
        epoch: u64,
    ) -> Result<(), String> {
        if let Some(batch) = self.pending_recorded_effects.take() {
            self.replay_recorded_effects(batch);
        }
        let dt = generals_sim::time::LOGIC_FRAME_TIMESTEP;
        let (snapshot, interrupted) = self.resume_native_command_phase_from_worker(dt, cursor)?;
        if !interrupted && epoch == self.host_direct_visual_world_epoch {
            self.dispatch_game_logic_audio_events();
        }
        if !self.game_paused {
            self.host_stamp_sim_timing_from_snapshot(snapshot);
        }
        if !interrupted {
            if epoch == self.host_direct_visual_world_epoch {
                self.host_finalize_with_receipts(receipts)?;
            } else {
                self.host_finalize_presentation_after_logic()?;
            }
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
    /// attach client state, dispatch this tick's audio after earlier deferred
    /// batches, and install the completed frame for rendering.
    pub(in crate::cnc_game_engine) fn apply_pending_sim_worker_tick(
        &mut self,
    ) -> Result<bool, String> {
        let Some(tick) = self.pending_published_tick.take() else {
            return Ok(false);
        };
        let PublishedTick {
            events,
            predecessor,
            mut presentation,
            meta,
            #[cfg(feature = "game_client")]
            material_observations,
        } = *tick;
        if events.epoch != self.host_direct_visual_world_epoch {
            return Ok(false);
        }
        debug_assert_eq!(
            (events.epoch, events.frame_number),
            (meta.epoch, meta.frame)
        );
        // No reader can observe the frame until the client has attached its
        // presentation state. Retain the same allocation on the render side.
        let pres = Arc::make_mut(&mut presentation);

        // Fence before attaching client/render-owned state or touching native terrain.
        #[cfg(target_os = "macos")]
        {
            let wait_start = self
                .runtime_host_update_timings
                .as_ref()
                .map(|_| crate::platform::MonotonicInstant::now());
            self.ww3d.lock().wait_for_window_submit();
            if let Some((timings, started)) =
                self.runtime_host_update_timings.as_mut().zip(wait_start)
            {
                timings.submit_wait = started.elapsed();
            }
        }
        self.host_attach_client_presentation_state(pres);
        self.clear_completed_builder_sites(pres);
        #[cfg(gpui_menu_native)]
        self.observe_modern_damage(pres);
        self.dispatch_tick_audio(events);

        #[cfg(feature = "game_client")]
        {
            self.pending_material_observations = Some(material_observations);
        }
        if let Some(previous) = predecessor {
            self.render_pipeline
                .install_interpolation_predecessor(&previous, pres);
            if let Some(worker) = &mut self.sim_worker {
                worker.catch_up_storage = SnapshotStorage::reclaim(previous);
            }
        }
        self.last_presentation_frame = Some(presentation);
        self.last_tick_meta = Some(meta);
        self.render_pipeline
            .set_presentation_frame(self.last_presentation_frame.clone());
        self.host_refresh_match_sim_from_logic();
        self.apply_ingame_script_fps_limit();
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

    pub(in crate::cnc_game_engine) fn sim_tick_due(&mut self, now: crate::platform::MonotonicInstant) -> bool {
        self.sim_tick_due_with_lead(now, std::time::Duration::ZERO)
    }

    pub(in crate::cnc_game_engine) fn sim_tick_due_with_lead(
        &mut self,
        now: crate::platform::MonotonicInstant,
        lead: std::time::Duration,
    ) -> bool {
        let period = self.sim_worker.as_ref().map_or(STEP, |worker| worker.wall_period);
        advance_sim_tick_deadline(&mut self.next_sim_tick_at, now, lead, period)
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
        self.finish_display_after_update()
    }

    /// Explicit command boundary. Keep the existing deadline so repeated
    /// input cannot speed up the simulation by resetting its clock.
    pub(in crate::cnc_game_engine) fn sync_sim_worker(&mut self) -> Result<bool, String> {
        #[cfg(feature = "game_client")]
        if self.game_logic.is_simulating() {
            if !self.recover_sim_worker_logic()? {
                return Err("simulation worker lost the active match".into());
            }
            self.finish_worker_frame(generals_sim::time::LOGIC_FRAME_TIMESTEP)?;
            return Ok(true);
        }
        let _ = self.recover_sim_worker_logic()?;
        if let Some(batch) = self.pending_recorded_effects.take() {
            self.replay_recorded_effects(batch);
        }
        self.apply_pending_sim_worker_tick()
    }

    /// Launch a full 30 Hz tick while Main displays the completed frame.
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
        #[cfg(gpui_menu_native)]
        self.freeze_build_plan_display();
        let runtime_heightmap = self.presentation_runtime_heightmap_for_frame();
        let storage = self.render_pipeline.vacant_snapshot_storage();
        let previous_frame = self.last_presentation_frame.clone();
        let audio_observer = self.receiving_audio_observer_target();
        let modern_health = self.modern_setting("ModernHealth", 0);
        let modern_contrast = self.modern_setting("ModernContrast", 0) != 0;
        let modern_motion = self.modern_setting("ModernMotion", 0) != 0;
        // Held camera commands are integrated by the client. An autonomous
        // catch-up batch would advance units for several ticks with one
        // stationary view, then jump on the next host handoff.
        let camera_needs_tick = self.camera_rotate_left_held != self.camera_rotate_right_held
            || self.camera_zoom_in_held != self.camera_zoom_out_held
            || self.look_at_modes.look_at_host_is_scrolling()
            || self.render_limit.wheel_pending();
        let pending_feedback: Vec<SimFeedback> = self.sim_feedback.drain(..).collect();
        let epoch = self.host_direct_visual_world_epoch;
        let local_player_id = self.current_player_id;
        let game_paused = self.game_paused;
        let drawable_policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        let animation = self.native_display.animation_clock();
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

        let power = self.receiving_power_observation();
        let status = self.runtime_host_active.then(|| self.capture_runtime_world_status());
        let worker = self.sim_worker.as_mut().expect("SimWorker initialized above");
        let storage = [storage, std::mem::take(&mut worker.catch_up_storage)];
        let mut visuals = std::mem::take(&mut worker.spare_visuals);
        // The displayed frame keeps its histories until the publication lands.
        visuals.collapse_dust.clone_from(&self.collapse_dust);
        visuals.crash_breakup.clone_from(&self.crash_breakup);
        visuals.surfaces.replaced_clouds
            .clone_from(&self.world_environment.surfaces.replaced_clouds);
        let payload = SimPublishPayload {
            game_logic: self.game_logic.start_tick(epoch, power, status),
            visuals,
        };
        let scene = SceneTick {
            trees: self.render_pipeline.native_terrain_mut()
                .map(|terrain| terrain.tree_buffer_mut().stand.begin_tick()),
            drawables: self.game_client.begin_drawable_tick(),
            native_draw_world: self.render_pipeline.begin_draw_tick(),
            graphics_system: self.graphics_system.retained_view(),
            failed_model_resolutions: self.render_pipeline.model_misses(),
        };
        let job = SimTickAndPublishJob {
            wall_period: worker.wall_period,
            next_tick: self
                .next_sim_tick_at
                .filter(|_| self.fixed_logic_step.is_none()),
            // Planned orders and repeat purchases are produced on the host,
            // immediately before each logic tick. Never skip their command phase.
            observe_frame: if camera_needs_tick
                || self.planned_orders.needs_tick()
                || self.production_loops.needs_tick()
            {
                Some(0)
            } else {
                self.observe_sim_frame
            },
            advanced: 0,
            deferred: TickBacklog::default(),
            payload,
            scene,
            animation,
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
        if let Err(job) = worker.submit_tick_and_publish(job) {
            self.reclaim_tick(*job, TickReturn::Rejected)?;
            drop(self.sim_worker.take());
            return Err("SimWorker disconnected before taking the match".into());
        }
        Ok(())
    }
}

const MAX_BATCH: u32 = 4;

/// Never borrow time from a future tick, bypass an observation, or
/// extend the host's command latency beyond one bounded batch.
fn another_step_due(
    now: Instant,
    next: Option<Instant>,
    completed: u32,
    frame: u32,
    observe: Option<u32>,
) -> bool {
    completed < MAX_BATCH
        && observe.is_none_or(|at| frame < at)
        && next.is_some_and(|deadline| deadline <= now)
}

fn advance_sim_tick_deadline(
    next: &mut Option<crate::platform::MonotonicInstant>,
    now: crate::platform::MonotonicInstant,
    lead: std::time::Duration,
    period: Duration,
) -> bool {
    match *next {
        None => {
            *next = Some(now + period);
            true
        }
        Some(deadline) if now + lead >= deadline => {
            // Fixed deadlines maintain the requested cadence without drift,
            // while lead-time pipelining overlaps SimWorker with the preceding
            // render frame and clamping prevents spiral-of-death bursts.
            *next =
                Some((deadline + period).max(now.checked_sub(period * MAX_BATCH).unwrap_or(now)));
            true
        }
        Some(_) => false,
    }
}

#[cfg(not(target_arch = "wasm32"))]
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

    #[cfg(feature = "game_client")]
    #[test]
    #[ignore = "native GPU and game services"]
    fn stalled_display_keeps_ticking_until_the_requested_observation() {
        stalled_display(false);
    }

    #[cfg(feature = "game_client")]
    #[test]
    #[ignore = "native GPU and game services"]
    fn skipped_snapshots_retain_coincident_surface_hits_once() {
        stalled_display(true);
    }

    #[cfg(feature = "game_client")]
    fn stalled_display(strike: bool) {
        let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
            width: 64,
            height: 64,
            ..Default::default()
        })
        .unwrap();
        let graphics = {
            let engine = engine.lock();
            GraphicsSystem::new(
                engine.device(),
                engine.queue(),
                engine.color_format(),
                engine.depth_format(),
            )
            .unwrap()
        };
        let mut owner = super::super::match_owner::MatchOwner::new(GameLogic::new());
        let original = std::ptr::from_ref(owner.host());
        let mut payload = SimPublishPayload {
            game_logic: owner.start_tick(17, None, None),
            visuals: TickVisuals::default(),
        };
        if strike {
            use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
            use crate::game_logic::{GameMode, Team};
            let world = &mut payload.game_logic;
            world.prepare_native_command_mode(GameMode::Shell);
            world.frame = 32;
            for id in 1..=2 {
                world.special_power_strikes.spawn_neutron_slow_death_field(
                    ObjectId(9000 + id), Team::China, glam::Vec3::new(64., 0., 64.), 0, id,
                );
            }
        }
        let mut order = crate::game_logic::AudioEventRequest::new("RangerVoiceMove");
        order.resolved_sound_event = true;
        order.unit_response = true;
        let mut stop = crate::game_logic::AudioEventRequest::new("TruckEngineLoop")
            .with_object(ObjectId(701));
        stop.resolved_sound_event = true;
        stop.stop = true;
        stop.object_loop_stop_only = true;
        payload.game_logic.queued_audio_events.push(order);
        payload.game_logic.queued_audio_events.push(stop);
        payload.game_logic.economy_events.record(0, 321, 7);
        payload.game_logic.economy_events.record_money_audio(
            0,
            crate::game_logic::host_economy_log::HostMoneyAudio::Deposit,
        );
        payload
            .game_logic
            .eva_announcements
            .request_named("LowPower");
        payload.game_logic.queue_radar_message("first tick");
        let start = payload.game_logic.get_frame();
        let policy = super::super::native_view_effects::receiving_native_drawable_policy_for(
            &payload.game_logic,
        );
        let target = start + 12;
        let job = SimTickAndPublishJob {
            wall_period: STEP,
            next_tick: Some(Instant::now() + STEP),
            observe_frame: Some(target),
            advanced: 0,
            deferred: Default::default(),
            payload,
            scene: SceneTick {
                trees: None,
                drawables: game_client::core::scene_access::SceneOwner::new(
                    game_client::core::game_client::NativeDrawableWorld::new()).begin_tick(),
                native_draw_world: game_client::core::scene_access::SceneOwner::<NativeDrawWorld>::default().begin_tick(),
                graphics_system: graphics.retained_view(),
                failed_model_resolutions: Default::default(),
            },
            animation: Default::default(),
            application_assets: Arc::new(Mutex::new(
                crate::assets::manager::AssetManager::new().unwrap(),
            )),
            pipeline_assets: None,
            audio_adapter: None,
            ui_recorder: RecordedUiEffects::new(Default::default(), false, None, Vec::new()),
            host_epoch: 17,
            local_player_id: 0,
            drawable_policy: policy,
            dt: generals_sim::time::LOGIC_FRAME_TIMESTEP,
            // This fixture checks each deferred publication individually.
            // A late OS wake may otherwise combine several ticks into one.
            budget: Some(1),
            client_frame: start,
            gather_eligible: false,
            pending_gather_attempts: Vec::new(),
            tracked_carriers: Default::default(),
            playability: Default::default(),
            with_victory: false,
            game_paused: false,
            modern_health: 0,
            modern_contrast: false,
            modern_motion: false,
            audio_observer: None,
            runtime_heightmap: None,
            cached_particle_grid: None,
            storage: Default::default(),
            previous_frame: None,
            pending_feedback: Vec::new(),
        };
        // A receiver that already shut down cannot consume the match, its
        // scene tokens, or any queued events. Retry exactly that job.
        let mut closed = SimWorker::spawn().unwrap();
        closed.tx.send(WorkerMsg::Stop).unwrap();
        closed.handle.take().unwrap().join().unwrap();
        let job = closed.submit_tick_and_publish(job).expect_err("receiver has exited");
        assert_eq!(original, std::ptr::from_ref(job.payload.game_logic.as_ref()));
        assert!(!closed.is_in_flight());
        let mut worker = SimWorker::spawn().unwrap();
        let started = Instant::now();
        assert!(worker.submit_tick_and_publish(*job).is_ok());
        // No host polls, draws or submissions for twelve logic periods.
        let timeout = started + Duration::from_secs(5);
        while Instant::now() < timeout {
            let stopped = worker
                .ready
                .lock()
                .completed
                .as_deref()
                .is_some_and(|outcome| {
                    let SimWorkerOutcome::TickAndPublish(tick) = outcome;
                    tick.deadline().is_none()
                });
            if stopped {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let SimWorkerOutcome::TickAndPublish(tick) =
            worker.wait_collect_outcome().unwrap().unwrap();
        let mut published = match tick.status {
            SimTickStatus::Completed { published, .. } => published,
            SimTickStatus::Failed(error) => panic!("{error}"),
            SimTickStatus::CommandBoundary(_) => panic!("unexpected command"),
        };
        owner.finish_tick(tick.job.host_epoch, tick.job.payload.game_logic).unwrap();
        assert_eq!(std::ptr::from_ref(owner.host()), original);
        assert_eq!(owner.host().get_frame(), target);
        assert_eq!(published.meta.frame, target);
        assert_eq!(published.predecessor.unwrap().frame.0, target - 1);
        let backlog = tick.job.deferred;
        assert_eq!(backlog.effects.len(), 11);
        for (offset, (_, batch)) in backlog.effects.iter().enumerate() {
            assert_eq!(
                (batch.epoch, batch.frame_number),
                (17, start + offset as u32 + 1)
            );
        }
        if strike {
            let mut hits = Vec::new();
            for (batch, event) in &backlog.effects {
                for hit in &batch.surface_impacts {
                    assert_eq!(hit.tick, event.frame_number);
                    hits.push(hit.tick);
                }
            }
            assert_eq!(hits.len(), 2);
            assert_eq!(hits[0], hits[1]);
            assert!(tick.recorded_effects.surface_impacts.is_empty());
        }
        assert!(!backlog.effects[0].1.audio.events.is_empty());
        let requests: Vec<_> = backlog.effects.iter()
            .flat_map(|(effects, _)| &effects.audio_queued_events)
            .chain(&tick.recorded_effects.audio_queued_events)
            .filter(|e| matches!(e.event_type.as_str(), "RangerVoiceMove" | "TruckEngineLoop"))
            .collect();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].unit_response);
        assert!(requests[1].stop && requests[1].object_loop_stop_only);
        assert_eq!(requests[1].object_id, Some(ObjectId(701)));
        assert!(owner.host().queued_audio_events.is_empty());
        assert_eq!(tick.job.animation.millis(), 366);
        backlog
            .presentation
            .attach(Arc::make_mut(&mut published.presentation));
        let frame = &published.presentation;
        assert_eq!(
            frame
                .events
                .iter()
                .filter(|e| matches!(e, PresentationEvent::EconomyChanged { supplies: 321, .. }))
                .count(),
            1
        );
        assert_eq!(
            frame
                .events
                .iter()
                .filter(|e| matches!(e,
            PresentationEvent::RadarMessage { text, .. } if text == "first tick"))
                .count(),
            1
        );
        assert!(
            frame
                .eva_delivery
                .operations
                .contains(&EvaOperation::RequestNamed("LowPower".into()))
        );
        assert!(started.elapsed() >= STEP * 11 - PRESENT_LEAD);
        assert!(!worker.is_in_flight());
    }

    #[test]
    fn command_reservation_wins_over_catch_up_then_releases_the_next_tick() {
        let mut handoff = Handoff::new();
        assert!(!handoff.reserve_for_host());
        // A stale notification must not clear the reservation.
        assert_eq!(handoff.take_for_host(), None);
        handoff.publish(10);
        assert_eq!(handoff.take_for_next_tick(), None);
        assert_eq!(handoff.take_for_host(), Some(10));
        assert!(handoff.completed.is_none());
        handoff.publish(11);
        assert_eq!(handoff.take_for_next_tick(), Some(11));
        handoff.publish(12);
        assert!(handoff.reserve_for_host());
        assert_eq!(handoff.take_for_next_tick(), None);
        assert_eq!(handoff.take_for_host(), Some(12));
    }

    #[test]
    fn overdue_worker_cannot_starve_a_poll_that_missed_its_notification() {
        let mut handoff = Handoff::new();
        handoff.publish(1);
        // Tick 1 was already taken for catch-up before its wake was polled.
        assert_eq!(handoff.take_for_next_tick(), Some(1));
        assert_eq!(handoff.take_for_host(), None);
        handoff.publish(2);
        assert_eq!(handoff.take_for_next_tick(), None);
        assert_eq!(handoff.take_for_host(), Some(2));
        handoff.publish(3);
        assert_eq!(handoff.take_for_next_tick(), Some(3));
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn fresh_steps_bound_backlog_and_never_count_interpolated_draws() {
        let mut worker = SimWorker::spawn().unwrap();
        let step = |frame| crate::presentation_frame::render_worker::WorldStep {
            effects: Default::default(),
            frame,
            epoch: 1,
            base: 0,
            completed: Instant::now(),
            changes: Vec::new(),
        };
        for frame in 1..=MAX_BATCH + 2 {
            worker.steps.lock().publish(step(frame));
        }
        // Extra polls between display deadlines cannot consume poses.
        let now = Instant::now();
        for frame in 3..MAX_BATCH + 2 {
            assert!(worker.steps.lock().draw_before_handoff(now));
            assert!(worker.steps.lock().draw_before_handoff(now + STEP / 2));
            assert_eq!(worker.next_world_step().unwrap().frame, frame);
        }
        assert!(!worker.steps.lock().draw_before_handoff(now + STEP));
        worker.steps.lock().publish(step(MAX_BATCH + 3));
        assert!(worker.steps.lock().draw_before_handoff(now + STEP));
        // Even without any draws the host can always recover the world.
        assert!(!worker.steps.lock().draw_before_handoff(now + STEP * MAX_BATCH));
        worker.steps.lock().reset();
        assert!(worker.next_world_step().is_none());
        worker.steps.lock().publish(step(5));
        worker.steps.lock().publish(step(6));
        assert!(worker.steps.lock().draw_before_handoff(now + STEP * MAX_BATCH));
        assert_eq!(worker.next_world_step().unwrap().frame, 5);
        // A two-step queue emptied down to one, then filled again without a
        // poll in between. It must not inherit the first queue's timeout.
        worker.steps.lock().publish(step(7));
        let later = now + STEP * (MAX_BATCH * 2);
        assert!(worker.steps.lock().draw_before_handoff(later));
        assert_eq!(worker.next_world_step().unwrap().frame, 6);
        assert!(!worker.steps.lock().draw_before_handoff(later));
        assert_eq!(worker.next_world_step().unwrap().frame, 7);
        for tick in [5, 5, 6, 6, 3, 6] {
            worker.record_rendered_step(1, tick, false);
        }
        assert_eq!(worker.rendered_steps, 2);
        assert_eq!(worker.surface_steps, 0);
        worker.record_rendered_step(1, 6, true);
        worker.record_rendered_step(1, 6, true);
        assert_eq!(worker.surface_steps, 1);
        worker.record_rendered_step(2, 1, true);
        assert_eq!(worker.surface_steps, 2);
        assert_eq!(worker.rendered_steps, 3);
        assert_eq!(worker.skipped_surface_steps, 0);
        worker.record_rendered_step(2, 4, true);
        let elapsed = worker.surface_elapsed;
        worker.record_rendered_step(2, 5, false);
        worker.record_rendered_step(2, 4, true);
        assert_eq!(worker.skipped_surface_steps, 2);
        assert_eq!(worker.surface_elapsed, elapsed);
    }

    #[test]
    fn sim_worker_spawns_and_stops_cleanly() {
        let worker = SimWorker::spawn().expect("SimWorker should spawn cleanly");
        assert!(!worker.is_in_flight());
        assert!(worker.ready.lock().completed.is_none());
        drop(worker);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn late_host_cannot_skip_checkpoints_orders_or_overflow_effect_queue() {
        let mut backlog = TickBacklog::default();
        assert!(backlog.can_advance(29, Some(30)));
        assert!(!backlog.can_advance(30, Some(30)));
        assert!(!backlog.can_advance(9, Some(0)));
        backlog.bytes = BACKLOG_BYTES - 1;
        assert!(backlog.can_advance(99, None));
        let mut logic = GameLogic::new();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let batch = TickEventBatch {
            epoch: 11,
            frame_number: frame.frame.0,
            audio: frame.resolve_audio_events_from_logic(&logic, None),
        };
        let mut effects = RecordedEffectBatch::default();
        effects.audio_receipts.push(123);
        backlog.retain(effects, batch, &mut frame);
        assert!(!backlog.can_advance(99, None));
        assert_eq!(backlog.effects[0].0.audio_receipts, [123]);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn missed_draws_retain_order_without_replaying_a_peer_or_resolving_old_audio() {
        let mut world = GameLogic::new();
        let mut peer = GameLogic::new();
        let mut receipts = DeferredPresentation::default();
        let mut shots = Vec::new();
        for n in 1..=40 {
            let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
            let shot = PresentationEvent::WeaponDischarged {
                source: ObjectId(7),
                weapon_slot: 0,
                fired_barrel: 0,
                sequence: n as u64,
                logic_frame: n,
                visual_plan: None,
            };
            shots.push(shot.clone());
            frame.events = vec![shot];
            receipts.take_from(&mut frame);
        }
        let peer_frame = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
        assert!(peer_frame.events.is_empty());
        let mut latest = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let end = PresentationEvent::WeaponFireLoopStopped {
            unit: ObjectId(7),
            sound: "last".into(),
        };
        latest.events = vec![end.clone()];
        shots.push(end);
        let audio = latest.resolve_audio_events_from_logic(&world, None);
        receipts.attach(&mut latest);
        assert_eq!(latest.events, shots);
        assert_eq!(audio.events.len(), 1);
    }

    #[test]
    fn late_frame_batches_only_elapsed_deadlines_and_stops_for_orders() {
        let at = Instant::now();
        assert!(!another_step_due(at, None, 1, 8, None));
        assert!(!another_step_due(at - PRESENT_LEAD, Some(at), 1, 8, None));
        assert!(another_step_due(at, Some(at), 1, 8, None));
        let late = at + STEP * 9;
        assert!(!another_step_due(late, Some(at), MAX_BATCH, 11, None));
        assert!(another_step_due(late, Some(at), 1, 8, Some(9)));
        assert!(!another_step_due(late, Some(at), 2, 9, Some(9)));
        assert!(!another_step_due(late, Some(at), 1, 8, Some(0)));
    }

    #[test]
    fn stalls_keep_bounded_debt_without_inflating_the_next_batch() {
        let now = Instant::now();
        let mut next = Some(now - STEP * 20);
        assert!(advance_sim_tick_deadline(&mut next, now, PRESENT_LEAD, STEP));
        assert_eq!(next, Some(now - STEP * MAX_BATCH));
        assert!(another_step_due(now, next, 1, 1, None));
        assert!(!another_step_due(now, next, MAX_BATCH, MAX_BATCH, None));
        let mut clock = crate::cnc_game_engine::display_clock::AnimationClock::default();
        for _ in 0..30 { clock.advance(1); }
        assert_eq!(clock.millis(), 1000);
    }

    #[test]
    fn skirmish_speed_selects_the_matching_simulation_clock() {
        use super::super::{fps_limiter::FpsLimiterState, render_limit::RenderLimit};
        let mut limiter = FpsLimiterState::new(30, true);
        let start = Instant::now();
        let mut host = RenderLimit::load(std::path::Path::new("."));
        let mut deadline = None;
        for rate in [30, 60, 45, 15, 1000, 120, 30] {
            limiter.apply_new_game(rate);
            let period = limiter.skirmish_interval();
            let cadence = period.map(|step| (7, step));
            assert!(host.begin_window(start, cadence, false, &mut deadline));
            assert_eq!(host.worker_matches_window(7, period), rate == 30);
            assert!(!host.worker_matches_window(8, period));
            // A command can arrive between the host wake and worker launch.
            assert!(!host.worker_matches_window(7, Some(STEP * 2)));
            if let Some(period) = period {
                assert!(!host.begin_window(start + period / 2, cadence, false, &mut deadline));
                assert!(host.begin_window(start + period, cadence, false, &mut deadline));
            }
        }
    }

    #[test]
    fn resume_and_world_changes_retire_debt_but_normal_draws_keep_the_deadline() {
        use super::super::render_limit::RenderLimit;
        let start = Instant::now();
        let normal = Some((7, STEP));
        // The opt-in headroom probe runs a faster worker on a normal window.
        for period in [STEP, Duration::from_nanos(1_000_000_000 / 32)] {
            for (transition, planning) in [
                (None, false),
                (Some((8, STEP)), false),
                (Some((7, STEP * 2)), false),
                (normal, true),
            ] {
                let mut host = RenderLimit::load(std::path::Path::new("."));
                let mut next = None;
                assert!(host.begin_window(start, normal, false, &mut next));
                assert!(advance_sim_tick_deadline(&mut next, start, PRESENT_LEAD, period));
                assert!(!host.begin_window(start + STEP / 2, normal, false, &mut next));
                assert_eq!(next, Some(start + period));
                host.begin_window(start + STEP, transition, planning, &mut next);
                assert!(next.is_none());
                let resumed = start + Duration::from_secs(10);
                assert!(host.begin_window(resumed, normal, false, &mut next));
                assert!(advance_sim_tick_deadline(&mut next, resumed, PRESENT_LEAD, period));
                assert_eq!(next, Some(resumed + period));
                assert!(!another_step_due(resumed, next, 1, 8, None));
                assert!(!advance_sim_tick_deadline(&mut next, resumed, PRESENT_LEAD, period));
            }
        }
    }

    #[test]
    fn lead_time_deadline_admits_thirty_ticks_per_second() {
        let start = crate::platform::MonotonicInstant::now();
        let frame_dt = std::time::Duration::from_micros(16_667);
        let lead = PRESENT_LEAD;
        let mut next = None;
        let mut admitted = 0usize;
        for i in 0..60 {
            if advance_sim_tick_deadline(&mut next, start + frame_dt * i, lead, STEP) {
                admitted += 1;
            }
        }
        assert_eq!(admitted, 30);
    }
}
