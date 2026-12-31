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
                    && !self.host.headless
                    && self.clock.fixed_logic_step.is_none()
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

#[cfg(feature = "game_client")]
impl TickVisuals {
    fn seed_from(&mut self, display: &super::ScreenEffects) {
        // The displayed frame keeps its histories until the publication lands.
        self.collapse_dust.clone_from(&display.collapse_dust);
        self.crash_breakup.clone_from(&display.crash_breakup);
        self.gunfire.seed_history_from(&display.gunfire);
        self.surfaces.replaced_clouds
            .clone_from(&display.world_environment.surfaces.replaced_clouds);
    }

    fn publish_to(&mut self, display: &mut super::ScreenEffects) {
        std::mem::swap(&mut display.collapse_dust, &mut self.collapse_dust);
        std::mem::swap(&mut display.crash_breakup, &mut self.crash_breakup);
        std::mem::swap(&mut display.gunfire, &mut self.gunfire);
        std::mem::swap(&mut display.world_environment.surfaces, &mut self.surfaces);
    }
}

/// Immutable snapshot published by `SimWorker` for consumption on the
/// main/render thread.
pub(in crate::cnc_game_engine) struct PublishedTick {
    events: TickEventBatch,
    /// Retain the adjacent pose only when the host missed a publication.
    predecessor: Option<Arc<PresentationFrame>>,
    pub presentation: Arc<PresentationFrame>,
    pub meta: Arc<PublishedTickMeta>,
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

/// Bucket n ends at n ms. The final bucket includes all samples over 100 ms.
const TICK_BUCKETS: usize = 102;
pub(super) type TickHistogram = [u64; TICK_BUCKETS];

/// Bounded presentation handoff. The expensive world walk and all mesh work
/// happen outside the lock. Only immutable step data and vacant buffers cross.
#[cfg(feature = "game_client")]
#[derive(Default)]
struct StepExchange {
    tick_ms: Option<TickHistogram>,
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
    fn record_step(&mut self, sample: StepSample, elapsed: Duration) {
        self.sample = sample;
        if elapsed > STEP {
            if self.late.len() == 16 {
                self.late.pop_front();
            }
            self.late.push_back(sample);
        }
        let buckets = self.tick_ms.get_or_insert([0; TICK_BUCKETS]);
        let ms = elapsed.as_nanos().div_ceil(1_000_000);
        buckets[ms.min((TICK_BUCKETS - 1) as u128) as usize] += 1;
    }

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

#[cfg(all(test, feature = "game_client"))]
#[test]
fn worker_histogram_rounds_up_and_caps_at_the_overflow_bucket() {
    let mut steps = StepExchange::default();
    assert!(steps.tick_ms.is_none());
    for micros in [0, 1, 1000, 1001, 100_000, 100_001, 300_000] {
        steps.record_step(StepSample::default(), Duration::from_micros(micros));
    }
    let counts = steps.tick_ms.unwrap();
    assert_eq!(&counts[..3], &[1, 2, 1]);
    assert_eq!(&counts[100..], &[1, 2]);
    assert_eq!(counts.iter().sum::<u64>(), 7);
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
    catch_up_storage: SnapshotStorage,
    in_flight: bool,
    pub(super) completed_ticks: u64,
    pub(super) wall_period: Duration,
    #[cfg(feature = "game_client")]
    steps: Arc<parking_lot::Mutex<StepExchange>>,
    pub(super) rendered_steps: u64,
    pub(super) skipped_rendered_steps: u64,
    pub(super) surface_steps: u64,
    pub(super) skipped_surface_steps: u64,
    surface_origin: Option<Instant>,
    pub(super) surface_elapsed: Duration,
    // Highest submitted surface tick in this epoch, for fresh/skip counts.
    pub(super) last_surface_step: Option<(u64, u32)>,
    // Adjacent surface submissions can reverse even below that high-water mark.
    previous_surface_tick: u32,
    pub(super) surface_rollbacks: u64,
    pub(super) retained_motion_steps: u64,
    pub(super) retained_mesh_updates: u64,
    last_motion_step: Option<(u64, u32)>,
    pub(super) last_rendered_step: Option<(u64, u32)>,
    #[cfg(not(target_arch = "wasm32"))]
    handle: Option<JoinHandle<()>>,
}

fn run_with_services<R>(
    main_services: &Arc<crate::main_services::MainServices>,
    world_services: &Arc<gamelogic::system::engine_stores::WorldServices>,
    f: impl FnOnce() -> R,
) -> R {
    // Legacy callbacks and INI reads must see the submitted world for exactly
    // one job. A long-lived worker can be started by an unrelated world.
    crate::main_services::with_main_services(main_services, || {
        gamelogic::system::engine_stores::with_world_services(world_services, f)
    })
}

#[cfg(feature = "game_client")]
fn execute_tick_and_publish_job(
    job: SimTickAndPublishJob,
    steps: &parking_lot::Mutex<StepExchange>,
    handoff: &parking_lot::Mutex<Handoff<Box<SimWorkerOutcome>>>,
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
        storage: [storage, spare],
        previous_frame,
        pending_feedback,
    } = job;

    let world_services = Arc::clone(&payload.game_logic.services.world_services);
    let main_services = Arc::clone(&payload.game_logic.services.main_services);
    let (recorded_effects, status) = run_with_services(&main_services, &world_services, || {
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
            view.set_motion_rules(payload.game_logic.rules.motion_rules);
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
                logic.work.snapshot_cache.worker_pose_changes = displayed.map(|_| Default::default());
            }
            let progress = loop {
                let started = Instant::now();
                let frame = logic.timing.frame;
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
                let completed = logic.timing.frame.wrapping_sub(frame);
                advanced += completed;
                if completed == 1
                    && matches!(result, NativeTickProgress::Complete(_))
                    && let Some(base) = displayed
                    && logic.host_visual_world_epoch() == base.poses.host_physics_visuals.world_epoch
                    && base.check_live_owner(logic).is_ok()
                {
                    let simulated = Instant::now();
                    let vacant = steps.lock().spare.pop().unwrap_or_default();
                    let step = crate::presentation_frame::render_worker::WorldStep::capture(
                        logic, base, vacant,
                    );
                    let (sight, cells) = logic.vision_work();
                    let sample = StepSample {
                        tick: logic.timing.frame,
                        work: logic.work.tick_work,
                        targets: logic.vision_targets_visited(),
                        logic_ms: (simulated - started).as_secs_f32() * 1000.,
                        pose_ms: simulated.elapsed().as_secs_f32() * 1000.,
                        changes: step.changes.len(),
                        population: logic.objects.registered_len(),
                        awake: logic.objects.awake_count(),
                        sight, cells,
                        paths: logic.pathfinding_system.pending_path_count(),
                        fields: logic.pathfinding_system.crowd_routes(),
                        fronts: logic.battle.environment.atmosphere.fronts().len(),
                        parcels: logic.battle.environment.atmosphere.parcels().len(),
                    };
                    let mut exchange = steps.lock();
                    exchange.record_step(sample, started.elapsed());
                    exchange.publish(step);
                }
                batch_steps += 1;
                if !can_batch
                    || completed != 1
                    || !another_step_due(
                        Instant::now(),
                        next_tick,
                        batch_steps,
                        logic.timing.frame,
                        observe_frame,
                    )
                    // Check a waiting input or command between fixed ticks too.
                    // The step lock is released above, before taking the same
                    // handoff lock used to reserve a completed publication.
                    || handoff.lock().requested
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
                            None,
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
                        let mut meta = super::tick_meta::capture_published_tick_meta_from_logic(
                            &mut payload.game_logic,
                            &frame,
                            host_epoch,
                            local_player_id,
                            game_paused,
                            true,
                        )?;
                        meta.materials = Some(super::presentation_materials::capture_from_logic(
                            &payload.game_logic,
                            &frame,
                        ));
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
                            meta: Arc::new(meta),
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
    script_messages: Vec<String>,
    new_beacons: Vec<glam::Vec3>,
}

impl DeferredPresentation {
    /// Move a skipped publication's one-shot receipts and charge their storage
    /// to the worker. The next snapshot owns only its own tick's notifications.
    #[cfg(feature = "game_client")]
    fn take_from(&mut self, frame: &mut PresentationFrame) -> usize {
        use generals_presentation::events::TextArg;
        use std::mem::size_of_val;

        fn argument_bytes(arg: &TextArg) -> usize {
            match arg {
                TextArg::Literal(s) | TextArg::Label(s) => s.capacity(),
                TextArg::Format(label, args) => {
                    label.capacity()
                        + args.capacity() * size_of::<TextArg>()
                        + args.iter().map(argument_bytes).sum::<usize>()
                }
            }
        }

        let mut bytes = size_of_val(frame.events.as_slice())
            + size_of_val(frame.eva.delivery.operations.as_slice())
            + size_of_val(frame.messages.new_beacons.as_slice())
            + size_of_val(frame.messages.new_script_messages.as_slice())
            + frame
                .messages
                .new_script_messages
                .iter()
                .map(String::capacity)
                .sum::<usize>();
        for event in &frame.events {
            if let PresentationEvent::RadarMessage { text, args, .. } = event {
                bytes += text.capacity()
                    + args.capacity() * size_of::<TextArg>()
                    + args.iter().map(argument_bytes).sum::<usize>();
            }
        }
        self.events.append(&mut frame.events);
        self.eva.append(&mut frame.eva.delivery.operations);
        // Active broadcasts and persistent map markers stay on the latest snapshot.
        self.script_messages
            .append(&mut frame.messages.new_script_messages);
        self.new_beacons.append(&mut frame.messages.new_beacons);
        bytes
    }

    pub(super) fn attach(self, frame: &mut PresentationFrame) {
        fn prepend<T>(mut earlier: Vec<T>, current: &mut Vec<T>) {
            if !earlier.is_empty() {
                earlier.append(current);
                *current = earlier;
            }
        }
        prepend(self.events, &mut frame.events);
        prepend(self.eva, &mut frame.eva.delivery.operations);
        prepend(self.script_messages, &mut frame.messages.new_script_messages);
        prepend(self.new_beacons, &mut frame.messages.new_beacons);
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
            + self.presentation.take_from(frame);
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
            || published.presentation.match_info.match_over
            || published.presentation.timing.visual_speed_multiplier != 1.
            || !self
                .job
                .deferred
                .can_advance(published.meta.frame, self.job.observe_frame)
        {
            return None;
        }
        self.job.next_tick.map(|at| at - PRESENT_LEAD)
    }

    fn resume(
        mut job: SimTickAndPublishJob,
        recorded_effects: RecordedEffectBatch,
        mut published: Box<PublishedTick>,
    ) -> SimTickAndPublishJob {
        // The first autonomous step uses the spare. On the second, the
        // immediately preceding tick replaces the prior interpolation source.
        if let Some(retired) = published.predecessor {
            job.storage[0] = SnapshotStorage::reclaim(retired);
        }
        // This completed result was claimed exclusively under the handoff
        // lock. No reader of the displayed or preceding pose is modified.
        job.deferred.retain(
            recorded_effects,
            published.events,
            Arc::make_mut(&mut published.presentation),
        );
        job.previous_frame = Some(published.presentation);
        job.drawable_policy = super::native_view_effects::receiving_native_drawable_policy_for(
            &job.payload.game_logic,
        );
        // 30 fixed steps are exactly one second, even across long stalls.
        job.animation.advance(1);
        job.next_tick = job.next_tick.map(|t| t + job.wall_period);
        job
    }
}

impl SimWorker {
    /// Compile-time proof that `SimPublishPayload` (including `GameLogic`) and
    /// the scoped scene access in `SimTickAndPublishJob` can cross threads safely.
    #[cfg(not(target_arch = "wasm32"))]
    const fn _assert_send<T: Send>() {}

    #[cfg(feature = "game_client")]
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
            skipped_rendered_steps: 0,
            surface_steps: 0,
            skipped_surface_steps: 0,
            surface_origin: None,
            surface_elapsed: Duration::ZERO,
            last_surface_step: None,
            previous_surface_tick: 0,
            surface_rollbacks: 0,
            retained_motion_steps: 0,
            retained_mesh_updates: 0,
            last_motion_step: None,
            last_rendered_step: None,
            #[cfg(not(target_arch = "wasm32"))]
            handle: Some(handle),
        })
    }

    #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
    fn start_thread(
        completed: Arc<parking_lot::Mutex<Handoff<Box<SimWorkerOutcome>>>>,
        outcome_tx: mpsc::SyncSender<()>,
        #[cfg(feature = "game_client")] producer: Arc<parking_lot::Mutex<StepExchange>>,
    ) -> Result<(Sender<WorkerMsg>, JoinHandle<()>), String> {
        let (tx, job_rx) = mpsc::channel::<WorkerMsg>();
        let handle = thread::Builder::new()
            .name("cnc-simulation".to_string())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                #[cfg(all(target_os = "macos", feature = "game_client"))]
                crate::platform::macos::configure_simulation_thread();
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
                                let mut handoff = completed.lock();
                                let Some(done) = handoff.take_for_next_tick() else {
                                    continue;
                                };
                                let SimWorkerOutcome::TickAndPublish(
                                    SimTickAndPublishOutcome {
                                        job,
                                        recorded_effects,
                                        status: SimTickStatus::Completed { published, .. },
                                    },
                                ) = *done
                                else {
                                    handoff.publish(done);
                                    continue;
                                };
                                drop(handoff);
                                WorkerMsg::TickAndPublish(SimTickAndPublishOutcome::resume(
                                    job,
                                    recorded_effects,
                                    published,
                                ))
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
                                &completed,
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
            let tick = execute_tick_and_publish_job(job, &self.steps, &self.ready, displayed.as_deref());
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

    #[cfg(all(feature = "game_client", target_os = "macos"))]
    pub(super) fn has_world_step(&self) -> bool {
        !self.steps.lock().pending.is_empty()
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

    /// A forced handoff or an expired drain deadline can skip the last
    /// corner of a turn. Keep the actual final segment of a batched job,
    /// even when no full scene was collected at the preceding tick.
    #[cfg(feature = "game_client")]
    fn take_predecessor(
        &self,
        base: &PresentationFrame,
        next: &PresentationFrame,
        shown: u32,
    ) -> Option<crate::presentation_frame::render_worker::WorldStep> {
        let previous = next.frame.0.checked_sub(1)?;
        let epoch = base.poses.host_physics_visuals.world_epoch;
        if previous <= shown
            || next.poses.host_physics_visuals.world_epoch != epoch
            || base.local.player_id != next.local.player_id
            || !Arc::ptr_eq(&base.publication.radar_owner, &next.publication.radar_owner)
        {
            return None;
        }
        let mut steps = self.steps.lock();
        let index = steps.pending.iter().position(|step| {
            step.frame == previous && step.base == base.frame.0 && step.epoch == epoch
                && Arc::ptr_eq(&step.anchor, &base.publication)
        })?;
        steps.pending.remove(index)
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

    /// Take both diagnostics from the same completed step.
    pub(super) fn step_statistics(&self) -> (StepSample, Option<TickHistogram>) {
        #[cfg(feature = "game_client")]
        {
            let steps = self.steps.lock();
            (steps.sample, steps.tick_ms)
        }
        #[cfg(not(feature = "game_client"))]
        {
            Default::default()
        }
    }

    /// Count submissions to a real drawable, independently of offscreen work.
    /// This observes the host handoff, before the compositor displays the frame.
    fn record_surface_step(&mut self, epoch: u64, tick: u32) {
        let previous = std::mem::replace(&mut self.previous_surface_tick, tick);
        if let Some((world, highest)) = self.last_surface_step
            && world == epoch
        {
            self.surface_rollbacks += u64::from(tick < previous);
            if tick <= highest {
                return;
            }
            self.skipped_surface_steps += u64::from(tick - highest - 1);
        } else {
            self.surface_rollbacks = 0;
        }
        let now = Instant::now();
        self.surface_elapsed = now - *self.surface_origin.get_or_insert(now);
        self.last_surface_step = Some((epoch, tick));
        self.surface_steps += 1;
    }

    pub(super) fn record_rendered_step(&mut self, epoch: u64, tick: u32, surface: bool) {
        if surface {
            self.record_surface_step(epoch, tick);
        }
        if self
            .last_rendered_step
            .is_none_or(|(world, last)| world != epoch || tick > last)
        {
            if let Some((world, last)) = self.last_rendered_step && world == epoch {
                self.skipped_rendered_steps += u64::from(tick - last - 1);
            }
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
        if let Some(worker) = self.simulation.sim_worker.as_ref().filter(|w| w.is_in_flight()) {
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
        if self.render.host_direct_visual_world_epoch != job.host_epoch {
            return Err("world replaced before the simulation handoff".into());
        }
        self.game_logic.finish_tick(job.host_epoch, game_logic)?;
        // Return the other scene loans even when the old terrain disappeared.
        let terrain_result = job.scene.trees.map(|access| {
            self.render.render_pipeline.native_terrain_mut()
                .ok_or("Terrain replaced during simulation tick")
                .map(|terrain| terrain.tree_buffer_mut().stand.finish_tick(access))
        });
        self.control.game_client.finish_drawable_tick(job.scene.drawables);
        self.render.render_pipeline.finish_draw_tick(job.scene.native_draw_world);
        self.orders.pending_physical_gather_attempts = job.pending_gather_attempts;
        terrain_result.transpose()?;
        if action == TickReturn::Publish {
            // A pause or speed change can retire the clock while this job
            // is still in flight. Never restore debt from that old clock.
            self.simulation.next_sim_tick_at = self.simulation.next_sim_tick_at.and(job.next_tick);
            visuals.publish_to(&mut self.effects);
            self.render.graphics_system.publish_models(job.scene.graphics_system);
            self.render.render_pipeline.publish_model_misses(job.scene.failed_model_resolutions);
            self.control.game_client.set_client_frame_number(job.client_frame);
            self.orders.physical_gather_carrier_ids = job.tracked_carriers;
            self.host.interactive_playability = job.playability;
            self.apply_deferred_camera_resize();
            self.game_logic.work.snapshot_cache.worker_pose_changes = None;
        } else if action == TickReturn::Rejected {
            for event in job.pending_feedback.into_iter().rev() {
                self.simulation.sim_feedback.push_front(event);
            }
        }
        if let Some(worker) = self.simulation.sim_worker.as_mut() {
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
        let result = self.simulation.sim_worker.as_mut().map(SimWorker::wait_collect_outcome);
        drop(self.simulation.sim_worker.take());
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
                    if audio.epoch == self.render.host_direct_visual_world_epoch {
                        self.replay_recorded_effects(batch);
                        self.dispatch_presentation_audio(audio.audio)?;
                    }
                }
                self.simulation.pending_recorded_effects = Some(outcome.recorded_effects);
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
                        if !self.pause.game_paused {
                            self.host_stamp_sim_timing_from_snapshot(snapshot);
                        }
                        self.simulation.pending_published_tick = Some(published);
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
        if let Some(batch) = self.simulation.pending_recorded_effects.take() {
            self.replay_recorded_effects(batch);
        }
        let (snapshot, interrupted) = self.resume_native_command_phase_from_worker(cursor)?;
        if !interrupted && epoch == self.render.host_direct_visual_world_epoch {
            self.dispatch_game_logic_audio_events();
        }
        if !self.pause.game_paused {
            self.host_stamp_sim_timing_from_snapshot(snapshot);
        }
        if !interrupted {
            if epoch == self.render.host_direct_visual_world_epoch {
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
            .simulation.sim_worker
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
            .simulation.sim_worker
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
        let Some(tick) = self.simulation.pending_published_tick.take() else {
            return Ok(false);
        };
        let PublishedTick {
            events,
            predecessor,
            mut presentation,
            meta,
        } = *tick;
        if events.epoch != self.render.host_direct_visual_world_epoch {
            return Ok(false);
        }
        if events.frame_number != meta.frame || !meta.matches(&presentation, events.epoch) {
            return Err("Simulation worker completed a mismatched scene publication".into());
        }
        // No reader can observe the frame until the client has attached its
        // presentation state. Retain the same allocation on the render side.
        let pres = Arc::make_mut(&mut presentation);

        // Fence before attaching client/render-owned state or touching native terrain.
        #[cfg(target_os = "macos")]
        {
            let wait_start = self
                .host.update_timings
                .as_ref()
                .map(|_| crate::platform::MonotonicInstant::now());
            self.render.ww3d.lock().wait_for_window_submit();
            if let Some((timings, started)) =
                self.host.update_timings.as_mut().zip(wait_start)
            {
                timings.submit_wait = started.elapsed();
            }
        }
        self.host_attach_client_presentation_state(pres);
        self.clear_completed_builder_sites(pres);
        #[cfg(gpui_menu_native)]
        self.observe_modern_damage(pres);
        if events.epoch == self.render.host_direct_visual_world_epoch {
            self.dispatch_presentation_audio(events.audio)?;
        }

        // Advance only the pose history. The full publication below still
        // owns this draw and its one-shot effects.
        #[cfg(feature = "game_client")]
        if let Some(worker) = self.simulation.sim_worker.as_ref()
            && let Some(base) = self.last_presentation_frame.as_deref()
        {
            let pipeline = &mut self.render.render_pipeline;
            let shown = pipeline.retained_step(base.frame.0).map_or(base.frame.0, |s| s.0);
            if let Some(step) = worker.take_predecessor(base, pres, shown) {
                pipeline.advance_world_step(&step);
                worker.recycle_step(step);
            }
        }
        if let Some(previous) = predecessor {
            self.render.render_pipeline
                .install_interpolation_predecessor(&previous, pres);
            #[cfg(feature = "game_client")]
            if let Some(worker) = &mut self.simulation.sim_worker {
                worker.catch_up_storage = SnapshotStorage::reclaim(previous);
            }
        }
        self.last_presentation_frame = Some(presentation);
        self.simulation.last_tick_meta = Some(meta);
        self.render.render_pipeline
            .set_presentation_frame(self.last_presentation_frame.clone());
        self.host_refresh_match_sim_from_logic();
        self.apply_ingame_script_fps_limit();
        Ok(true)
    }

    pub(super) fn dispatch_presentation_audio(
        &mut self,
        packet: PreResolvedPresentationAudio,
    ) -> Result<usize, String> {
        let audio = self
            .application
            .subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
            .ok_or("Cannot dispatch presentation audio without the engine audio subsystem")?;
        Ok(PresentationFrame::dispatch_pre_resolved_audio_events(
            audio, packet,
        ))
    }

    pub(in crate::cnc_game_engine) fn sim_tick_due(&mut self, now: crate::platform::MonotonicInstant) -> bool {
        self.sim_tick_due_with_lead(now, std::time::Duration::ZERO)
    }

    pub(in crate::cnc_game_engine) fn sim_tick_due_with_lead(
        &mut self,
        now: crate::platform::MonotonicInstant,
        lead: std::time::Duration,
    ) -> bool {
        let period = self.simulation.sim_worker.as_ref().map_or(STEP, |worker| worker.wall_period);
        advance_sim_tick_deadline(&mut self.simulation.next_sim_tick_at, now, lead, period)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn start_worker_frame(&mut self, dt: f32) -> Result<(), String> {
        let timing = {
            let mut ww3d = self.render.ww3d.lock();
            ww3d.update()
                .map(|()| ww3d.timing())
                .map_err(|err| err.to_string())?
        };
        // This executor has a fixed deadline already. Running the legacy
        // script limiter here would sleep on the presentation thread.
        self.record_frame_timing(timing);
        self.sync_radar_quiet_state()?;
        self.host_update_the_radar();
        self.host_update_the_audio();
        if self.prepare_game_tick(dt)?.is_none()
            || !self.async_full_tick_eligible()
            || !self.can_retain_scene()
        {
            self.simulation.next_sim_tick_at = None;
            return self.complete_native_display_step();
        }
        self.issue_tick_orders();
        self.submit_sim_worker_tick_and_publish(dt, None, true)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn finish_worker_frame(&mut self, visual_dt: f32) -> Result<(), String> {
        if let Some(batch) = self.simulation.pending_recorded_effects.take() {
            self.replay_recorded_effects(batch);
        }
        self.apply_pending_sim_worker_tick()?;
        self.clock.render_limit
            .begin_camera_tick(self.game_logic.view.session_view.camera.camera_position);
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
        if let Some(batch) = self.simulation.pending_recorded_effects.take() {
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
        #[cfg(gpui_menu_native)]
        self.freeze_build_plan_display();
        let storage = self.render.render_pipeline.vacant_snapshot_storage();
        let previous_frame = self.last_presentation_frame.clone();
        let audio_observer = self.receiving_audio_observer_target();
        let modern_health = self.displayed_health_bar_mode();
        let modern_contrast = self.modern_setting("ModernContrast", 0) != 0;
        let modern_motion = self.modern_setting("ModernMotion", 0) != 0;
        // Held camera commands are integrated by the client. An autonomous
        // catch-up batch would advance units for several ticks with one
        // stationary view, then jump on the next host handoff.
        let camera_needs_tick = self.camera.rotate_left_held != self.camera.rotate_right_held
            || self.camera.zoom_in_held != self.camera.zoom_out_held
            || self.camera.look_at_modes.scroll_needs_tick(self.can_batch_pan())
            || self.clock.render_limit.wheel_pending();
        let epoch = self.render.host_direct_visual_world_epoch;
        let local_player_id = self.current_player_id;
        let game_paused = self.pause.game_paused;
        let drawable_policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        let animation = self.application.native_display.animation_clock();
        let pipeline_assets = self.render.render_pipeline.application_assets_handle();
        let application_assets = Arc::clone(&self.application.application_assets);
        let gather_eligible = self.host_physical_gather_evidence_eligible();
        let client_frame = self.control.game_client.get_frame();
        let tracked_carriers = self.orders.physical_gather_carrier_ids.clone();
        let playability = self.host.interactive_playability;

        let audio_adapter = self
            .application.subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
            .and_then(|audio| {
                let (device, instance, existing, _) = audio.receiving_audio_parts()?;
                Some(SimAudioAdapter::new(
                    Arc::clone(device),
                    instance.clone(),
                    existing.clone(),
                ))
            });
        let (menu_audio_device, menu_audio_receipts) = self.sound.menu_audio.snapshot_receipts();
        let ui_recorder = RecordedUiEffects::new(
            self.control.game_client.game_text_arc(),
            self.control.game_client.placement_preview_pending(),
            menu_audio_device,
            menu_audio_receipts,
        );

        let power = self.receiving_power_observation();
        let status = self.host.active.then(|| self.capture_runtime_world_status());
        // These orders are produced on the host immediately before a tick.
        // An autonomous catch-up batch must not skip their command phase.
        let orders_need_tick = self.orders.planned_orders.needs_tick()
            || self.orders.production_loops.needs_tick()
            || self.orders.squad_care.needs_tick()
            || self.showing_rewind();
        let worker = match &mut self.simulation.sim_worker {
            Some(worker) => worker,
            slot @ None => slot.insert(SimWorker::spawn()?),
        };
        let pending_feedback = self.simulation.sim_feedback.drain(..).collect();
        let pending_gather_attempts =
            std::mem::take(&mut self.orders.pending_physical_gather_attempts);
        let storage = [storage, std::mem::take(&mut worker.catch_up_storage)];
        let mut visuals = std::mem::take(&mut worker.spare_visuals);
        visuals.seed_from(&self.effects);
        let payload = SimPublishPayload {
            game_logic: self.game_logic.start_tick(epoch, power, status),
            visuals,
        };
        let scene = SceneTick {
            trees: self.render.render_pipeline.native_terrain_mut()
                .map(|terrain| terrain.tree_buffer_mut().stand.begin_tick()),
            drawables: self.control.game_client.begin_drawable_tick(),
            native_draw_world: self.render.render_pipeline.begin_draw_tick(),
            graphics_system: self.render.graphics_system.retained_view(),
            failed_model_resolutions: self.render.render_pipeline.model_misses(),
        };
        let job = SimTickAndPublishJob {
            wall_period: worker.wall_period,
            next_tick: self
                .simulation.next_sim_tick_at
                .filter(|_| self.clock.fixed_logic_step.is_none()),
            observe_frame: if camera_needs_tick || orders_need_tick {
                Some(0)
            } else {
                self.simulation.observe_sim_frame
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
            storage,
            previous_frame,
            pending_feedback,
        };
        if let Err(job) = worker.submit_tick_and_publish(job) {
            self.reclaim_tick(*job, TickReturn::Rejected)?;
            drop(self.simulation.sim_worker.take());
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
mod tests;
