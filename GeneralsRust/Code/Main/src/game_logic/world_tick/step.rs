//! Host tick `impl GameLogic` — `step`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use generals_sim::frame::{CommandPhase, FrameObjectRoster, LogicFrame};
use generals_sim::step::{
    CommandLifecycle, FixedStepBatch, FixedStepBatchOutcome, FixedStepOutcome, FixedStepWorld,
    SuspendedFixedStep,
};
use generals_sim::time::{SimulationClock, SimulationClockSnapshot};
#[cfg(test)]
#[path = "ai_phase_tests.rs"]
mod ai_phase_tests;
#[path = "command_phase.rs"]
mod command_phase;
#[path = "post_command_update.rs"]
mod post_command_update;
use post_command_update::LiveFrame;
#[cfg(all(test, feature = "game_client"))]
#[path = "recorder_owner_tests.rs"]
mod recorder_owner_tests;
/// A bounded loan of this instance across its synchronous logic phases.
/// Drop releases the reentry guard on freeze and unwinding.
struct HostLogicStep<'a> {
    logic: &'a mut GameLogic,
}

impl std::ops::Deref for HostLogicStep<'_> {
    type Target = GameLogic;
    fn deref(&self) -> &GameLogic {
        self.logic
    }
}
impl std::ops::DerefMut for HostLogicStep<'_> {
    fn deref_mut(&mut self) -> &mut GameLogic {
        self.logic
    }
}
impl Drop for HostLogicStep<'_> {
    fn drop(&mut self) {
        self.logic.work.host_logic_step_active = false;
    }
}

pub(in super::super) type SimulationStepOutcome =
    FixedStepOutcome<CommandPhaseYield, generals_sim::GameLogicError>;

/// Source command operations are completed synchronously by their driving Engine.
#[derive(Debug)]
pub(crate) enum NativeCommandAction {
    ClearGameData,
    PrepareNewGame(game_engine::common::message_stream::GameMessage),
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum NativeCommandCompletion {
    Cleared { reset_performed: bool },
    NewGamePrepared { prepared: bool },
}
#[derive(Clone, Copy, Debug)]
enum CommandActionKind {
    Clear,
    NewGame,
}

/// Private, non-Clone source cursor; no world, UI, renderer or Recorder loan.
#[derive(Debug)]
pub(in super::super) struct CommandPhaseYield {
    action: Option<NativeCommandAction>,
    kind: CommandActionKind,
    remaining: crate::command_system::AdmittedCommandBatch,
    roster: FrameObjectRoster,
    frame: LogicFrame,
}

pub(crate) enum NativeTickProgress {
    Complete(SimTimingSnapshot),
    CommandBoundary(NativeTickContinuation),
    Failed(generals_sim::GameLogicError),
}

/// An in-flight fixed step; constructors and fields stay inside this kernel.
/// The driving caller must consume the action before resuming this owner once.
pub(crate) struct NativeTickContinuation {
    receiving_services: std::sync::Weak<gamelogic::system::engine_stores::WorldServices>,
    phase: CommandPhaseYield,
    step: SuspendedFixedStep,
    lifecycle: CommandLifecycle,
}
impl NativeTickContinuation {
    pub(crate) fn take_action(&mut self) -> generals_sim::GameLogicResult<NativeCommandAction> {
        self.phase.action.take().ok_or_else(|| {
            generals_sim::GameLogicError::Configuration(
                "source command action already consumed".into(),
            )
        })
    }
}

impl FixedStepWorld for GameLogic {
    type Error = generals_sim::GameLogicError;

    fn simulation_time(&mut self) -> (&mut SimulationClock, &mut u32) {
        (&mut self.timing.simulation_clock, &mut self.timing.frame)
    }

    fn frame_advanced(&mut self, frame: u32) {
        if self.rules.motion_rules.enhanced() {
            self.expire_combat_effects(frame);
            self.trace_motors();
            let sky = self.sky_at(frame);
            self.strike_lightning(frame, &sky);
            let rain = sky.rain;
            let scene = self.advance_landscape(frame, rain);
            self.exchange_atmosphere(frame, rain, scene);
            self.pathfinding_system
                .grid
                .refresh_landscape(&mut self.battle.environment.landscape.ground);
            if let Some(surface) = &mut self.battle.environment.ground_surface {
                surface.moisture.advance_tick(rain);
            }
        }
        crate::lock_or_recover(&self.host_trigger_world)
            .set_current_frame(frame);
        // Sample every fixed step, including those sharing a presentation or
        // resuming on the host. The checksum walks the world only when tracing.
        if log::log_enabled!(target: "match_handoff", log::Level::Trace) {
            log::trace!(
                target: "match_handoff",
                "handoff tick={frame} crc={:08x} rng={:08x?}",
                self.logic_crc(),
                self.timing.logic_random.seed_words(),
            );
        }
    }

    fn pending_step_error(&self) -> Option<Self::Error> {
        self.team_creation_error()
    }
}

impl GameLogic {
    pub(crate) fn snapshot_session_clock(&self) -> SimulationClockSnapshot {
        self.timing.simulation_clock.snapshot()
    }

    pub(crate) fn restore_session_clock(&mut self, time: f32, accumulated: f32) {
        self.timing.simulation_clock = SimulationClock::from_snapshot(time, accumulated);
    }

    pub(crate) fn reset_recurring_updates(&mut self) {
        self.work.recurring_updates = generals_sim::recurring::RecurringUpdates::new();
    }

    /// Main update loop with delta time
    pub fn update_with_dt(&mut self, dt: f32) -> SimTimingSnapshot {
        self.step_simulation(dt);
        self.sim_timing_snapshot()
    }

    pub fn update_with_timing(&mut self, timing: &FrameTiming) -> SimTimingSnapshot {
        self.step_simulation(timing.delta_seconds());
        self.sim_timing_snapshot()
    }

    /// Headless/host residual: bound fixed-step catch-up so a stalled GPU present
    /// cannot dump dozens of logic frames into one drive_frame (UI freeze residual).
    pub fn update_with_dt_budget(&mut self, dt: f32, max_fixed_steps: usize) -> SimTimingSnapshot {
        self.step_simulation_with_budget(dt, Some(max_fixed_steps.max(1)));
        self.sim_timing_snapshot()
    }

    pub fn update_with_timing_budget(
        &mut self,
        timing: &FrameTiming,
        max_fixed_steps: usize,
    ) -> SimTimingSnapshot {
        self.step_simulation_with_budget(timing.delta_seconds(), Some(max_fixed_steps.max(1)));
        self.sim_timing_snapshot()
    }

    /// Drive the same logic tick from host timing or an explicit elapsed time.
    #[inline]
    pub fn tick_logic_frame(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        budget: Option<usize>,
    ) -> SimTimingSnapshot {
        match (budget, timing) {
            (Some(b), Some(t)) => self.update_with_timing_budget(t, b),
            (Some(b), None) => self.update_with_dt_budget(dt, b),
            (None, Some(t)) => self.update_with_timing(t),
            (None, None) => self.update_with_dt(dt),
        }
    }

    #[cfg(test)]
    /// Deliver each completed frame before admitting the next step.
    pub(crate) fn tick_logic_frame_with_boundary(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        budget: Option<usize>,
        after_step: impl FnMut(&mut Self),
    ) -> SimTimingSnapshot {
        // Standalone/headless callers have no client owner to advance.
        self.tick_logic_frame_with_client_frame(dt, timing, budget, |_| {}, after_step)
    }

    #[cfg(test)]
    pub(crate) fn tick_logic_frame_with_client_frame(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        budget: Option<usize>,
        mut before_step: impl FnMut(u32),
        after_step: impl FnMut(&mut Self),
    ) -> SimTimingSnapshot {
        self.tick_logic_frame_with_script_effects(
            dt,
            timing,
            budget,
            Default::default(),
            before_step,
            after_step,
        )
    }

    // Called by cnc_game_engine/host_authority/residuals.rs (outside game_logic) and tests.
    #[allow(dead_code)]
    pub(crate) fn tick_logic_frame_with_script_effects(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        budget: Option<usize>,
        ui: crate::game_logic::ScriptPresentationEffects<'_>,
        before_step: impl FnMut(u32),
        after_step: impl FnMut(&mut Self),
    ) -> SimTimingSnapshot {
        let delta_time = timing.map_or(dt, FrameTiming::delta_seconds);
        self.drive_standalone_batch(
            FixedStepBatch::new(delta_time, budget.map(|budget| budget.max(1))),
            ui,
            before_step,
            after_step,
        )
        .unwrap_or_else(|error| panic!("simulation step failed: {error}"));
        self.sim_timing_snapshot()
    }
    // Explicit UI-only adapter for standalone callers; native roots lend both domains.
    #[cfg(test)]
    pub(crate) fn tick_logic_frame_with_script_ui(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        budget: Option<usize>,
        mut ui: Option<&mut dyn crate::game_logic::ScriptUiEffects>,
        mut before_step: impl FnMut(u32),
        after_step: impl FnMut(&mut Self),
    ) -> SimTimingSnapshot {
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui,
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        self.tick_logic_frame_with_script_effects(
            dt,
            timing,
            budget,
            effects,
            before_step,
            after_step,
        )
    }

    /// Menu/shell update path that bounds fixed-step catch-up work per frame.
    /// This prevents multi-second UI stalls after startup while still advancing shell scripts.
    pub fn update_shell_with_budget(
        &mut self,
        dt: f32,
        max_fixed_steps: usize,
    ) -> SimTimingSnapshot {
        self.step_simulation_with_budget(dt, Some(max_fixed_steps.max(1)));
        self.sim_timing_snapshot()
    }

    pub(in super::super) fn step_simulation(&mut self, delta_time: f32) {
        self.step_simulation_with_budget(delta_time, None);
    }

    /// Advance the standalone world using its receiving CPU effects.
    pub(crate) fn update_with_script_effects(
        &mut self,
        effects: crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.refresh_owned_bridge_pathfinder_states();
        self.drive_standalone_batch(
            FixedStepBatch::new(LOGIC_FRAME_TIMESTEP, None),
            effects,
            |_| {},
            |_| {},
        )
    }

    /// Admit a seed at this match/replay setup boundary, without broadcasting.
    pub(crate) fn set_logic_random_seed(&mut self, seed: u32) {
        self.timing.logic_base_seed = seed;
        self.timing.logic_random.seed_random(seed);
    }

    /// Recorder.cpp initializes the receiving streams when playback is admitted,
    /// not when the subsequently queued NewGame message is dispatched.
    pub(crate) fn admit_replay_random_seed(&mut self) -> Option<u32> {
        let seed = self
            .timing.replay_pending
            .take_recorder_effects_owned()
            .admitted_seed?;
        use generals_sim::world_rules::MotionRules;
        let info = self.timing.replay_pending.recorder_owned().get_game_info();
        self.apply_motion_rules(if info.enhanced_rules() {
            MotionRules::Enhanced
        } else {
            MotionRules::Classic
        });
        #[cfg(feature = "game_client")]
        {
            self.view.session_view.audio_random.seed_random(seed);
            self.view.session_view.client_random.seed_random(seed);
        }
        self.set_logic_random_seed(seed);
        Some(seed)
    }

    pub(in super::super) fn step_simulation_with_budget(
        &mut self,
        delta_time: f32,
        max_fixed_steps: Option<usize>,
    ) {
        self.drive_standalone_batch(
            FixedStepBatch::new(delta_time, max_fixed_steps),
            Default::default(),
            |_| {},
            |_| {},
        )
        .unwrap_or_else(|error| panic!("simulation step failed: {error}"));
    }

    fn drive_standalone_batch(
        &mut self,
        batch: FixedStepBatch,
        effects: crate::game_logic::ScriptPresentationEffects<'_>,
        mut before: impl FnMut(u32),
        after: impl FnMut(&mut Self),
    ) -> generals_sim::GameLogicResult<()> {
        let pending = self.drive_logic_batch(
            batch,
            CommandPhase::Standalone,
            effects,
            |frame| {
                before(frame);
                None
            },
            after,
        )?;
        if pending.is_some() {
            return Err(generals_sim::GameLogicError::Configuration(
                "standalone update reached a native command boundary".into(),
            ));
        }
        Ok(())
    }

    /// Only fresh frames admit commands. Sim accounts for a resumed tail
    /// before requesting another frame (GameLogic.cpp:3669–3799).
    fn drive_logic_batch(
        &mut self,
        batch: FixedStepBatch,
        phase: CommandPhase,
        mut effects: crate::game_logic::ScriptPresentationEffects<'_>,
        mut before: impl FnMut(u32) -> Option<u32>,
        after: impl FnMut(&mut Self),
    ) -> generals_sim::GameLogicResult<Option<NativeTickContinuation>> {
        self.step_simulation_with_callbacks(
            batch,
            |logic, fixed| {
                let client_frame = before(logic.timing.frame);
                if matches!(phase, CommandPhase::Native)
                    && let Some(ui) = effects.ui.as_deref_mut()
                {
                    ui.admit_command_hint_client_frame(client_frame);
                }
                logic.update_simulation_with_command_phase(fixed, effects.reborrow(), phase)
            },
            after,
        )
    }

    fn step_simulation_with_callbacks(
        &mut self,
        batch: FixedStepBatch,
        run_step: impl FnMut(&mut Self, f32) -> SimulationStepOutcome,
        after_step: impl FnMut(&mut Self),
    ) -> generals_sim::GameLogicResult<Option<NativeTickContinuation>> {
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        if let Some(error) = self.team_creation_error() {
            return Err(error);
        }
        if self.timing.is_paused && !batch.is_resuming() {
            return Ok(None);
        }

        // Keep the receiving RNG installed through world and completed-frame
        // callbacks. Nested world steps restore the preceding scoped owner.
        let logic_rng = self.timing.logic_random.clone();
        let result = game_engine::common::random_value::with_session_random(&logic_rng, || {
            batch.run(self, run_step, after_step)
        })?;
        match result {
            FixedStepBatchOutcome::Complete(diagnostics) => {
                self.work.last_fixed_step_diagnostics = diagnostics;
                Ok(None)
            }
            FixedStepBatchOutcome::Suspended(phase, step) => Ok(Some(NativeTickContinuation {
                receiving_services: std::sync::Arc::downgrade(&self.services.world_services),
                phase,
                step,
                lifecycle: CommandLifecycle::default(),
            })),
        }
    }

    #[cfg(test)]
    pub(in super::super) fn update_simulation(&mut self, dt: f32) -> SimulationStepOutcome {
        self.update_simulation_with_command_phase(dt, Default::default(), CommandPhase::Standalone)
    }

    fn update_simulation_with_command_phase(
        &mut self,
        dt: f32,
        ui: crate::game_logic::ScriptPresentationEffects<'_>,
        command_phase: CommandPhase,
    ) -> SimulationStepOutcome {
        let mut ui = ui;
        if let Err(error) =
            ui.validate_projected_radius_recipient(self.requires_native_drawable_owner())
        {
            return SimulationStepOutcome::Failed(error);
        }
        if let Some(error) = self.object_retirement_error() {
            return SimulationStepOutcome::Failed(error);
        }
        self.run_owned_logic_phase(|logic| {
            // Clear frame-local events only on fresh entry, never on a resume
            // or a rejected nested update.
            logic.weapons.combat_particles.clear_frame_events();
            #[cfg(feature = "game_client")]
            logic.work.frame_scratch.surface_impacts.clear();
            logic.update_simulation_in_step(dt, ui, command_phase)
        })
    }

    /// Initial entry and command resumption must acquire the same world guard.
    fn run_owned_logic_phase(
        &mut self,
        run: impl FnOnce(&mut Self) -> SimulationStepOutcome,
    ) -> SimulationStepOutcome {
        self.with_own_services_mut(|world| world.with_host_logic_step(run))
            .unwrap_or_else(|| {
                SimulationStepOutcome::Failed(generals_sim::GameLogicError::Configuration(
                    "nested update on the same GameLogic".into(),
                ))
            })
    }

    /// Enter this instance's synchronous logic step. A second world has its
    /// own reentry guard; a nested step on this one is rejected.
    /// This guard never changes where Object reads obtain their values.
    pub(crate) fn with_host_logic_step<R>(
        &mut self,
        run: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        if self.work.host_logic_step_active {
            return None;
        }
        self.work.host_logic_step_active = true;
        let mut owner = HostLogicStep { logic: self };
        Some(run(&mut owner))
    }

    fn update_simulation_in_step(
        &mut self,
        dt: f32,
        effects: crate::game_logic::ScriptPresentationEffects<'_>,
        command_phase: CommandPhase,
    ) -> SimulationStepOutcome {
        debug_assert!(
            std::sync::Arc::ptr_eq(
                &gamelogic::system::engine_stores::active_services(),
                &self.services.world_services
            ),
            "logic step must publish its own world_services (explicit owner)"
        );
        let frame = LogicFrame {
            number: self.timing.frame,
            step_seconds: dt,
        };
        frame.run(
            &mut LiveFrame {
                travel: Default::default(),
                logic: self,
                effects,
            },
            command_phase,
        )
    }
}

#[cfg(test)]
#[path = "step_tests.rs"]
mod tests;

#[cfg(test)]
mod failed_step_owner_tests {
    use super::*;
    #[test]
    fn failed_step_retains_frame_time_and_never_delivers_completed_callback() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "failed_step_retains_frame_time_and_never_delivers_completed_callback",
            || {
                let mut world = GameLogic::new();
                world.timing.frame = 19;
                world.restore_session_clock(
                    19.0 * LOGIC_FRAME_TIMESTEP,
                    world.timing.simulation_clock.carried_seconds(),
                );
                let old_time = world.get_total_play_time();
                let mut after_calls = 0;
                let result = world.step_simulation_with_callbacks(
                    FixedStepBatch::new(LOGIC_FRAME_TIMESTEP, Some(3)),
                    |_, _| {
                        SimulationStepOutcome::Failed(generals_sim::GameLogicError::Configuration(
                            "birth rejected".into(),
                        ))
                    },
                    |_| after_calls += 1,
                );
                assert!(
                    matches!(result, Err(generals_sim::GameLogicError::Configuration(message)) if message == "birth rejected")
                );
                assert_eq!(world.timing.frame, 19);
                assert_eq!(world.get_total_play_time(), old_time);
                assert_eq!(after_calls, 0);
            },
        );
    }
}
