//! Borrowed source command cursor and reset-aware fixed-step continuation.
use super::*;
use crate::command_system::{AdmittedCommand, AdmittedCommandBatch};
use game_engine::common::message_stream::{GameMessage, GameMessageType};
use generals_sim::step::CommandStepOutcome;

impl GameLogic {
    pub(crate) fn prepare_native_command_difficulty(&mut self, code: i32) {
        self.admit_session_difficulty(code);
        let difficulty = self
            .scenario.scripting.session_difficulty
            .unwrap_or(generals_game_domain::AIDifficulty::Medium);
        self.script_interpreter()
            .expect("receiving interpreter before source admission")
            .frame_mut()
            .difficulty = difficulty;
    }

    pub(crate) fn prepare_native_command_mode(&mut self, mode: GameMode) {
        self.rules.match_rules.game_mode = mode;
    }

    /// GameLogic.cpp2119–2139: actual map is installed before Human skill
    /// points are admitted; computer/civilian rows do not receive this grant.
    pub(crate) fn admit_native_initial_rank_points(&mut self, points: i32) {
        self.set_rank_points_to_add_at_game_start(points);
        if self.rules.match_rules.game_mode == GameMode::SinglePlayer {
            let limit = self.rank_level_limit();
            let ranks = self.authored_ranks();
            for player in self
                .roster
                .players
                .values_mut()
                .filter(|player| player.is_human)
            {
                player.add_skill_points(points, &ranks, limit);
            }
        }
    }

    pub(super) fn admit_native_command_batch(&mut self) -> Option<AdmittedCommandBatch> {
        let crc = self.recorder_crc();
        let local = self.local_player_id().map_or(-1, |id| id as i32);
        self.timing.replay_pending.admit_command_batch_owned(
            self.timing.frame,
            &mut self.command_queue,
            crc,
            local,
            None,
        )
    }

    pub(super) fn process_queued_commands_without_recorder(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        while let Some(command) = self.command_queue.pop_front() {
            self.execute_command_with_effects(command, ui.reborrow());
        }
    }

    /// Standalone worlds have no engine to suspend. Leave lifecycle messages
    /// for their owner and execute all other commands at the same cursor as a
    /// native tick, including control groups and selection-dependent orders.
    pub(crate) fn process_commands_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(mut batch) = self.admit_native_command_batch() {
            while let Some(message) = self.dispatch_until_lifecycle(&mut batch, ui) {
                self.timing.replay_pending.defer_lifecycle_message(message);
            }
        }
        self.process_queued_commands_without_recorder(ui);
    }

    pub(super) fn dispatch_native_command_batch(
        &mut self,
        mut batch: AdmittedCommandBatch,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        frame: LogicFrame,
        roster: FrameObjectRoster,
    ) -> Result<FrameObjectRoster, CommandPhaseYield> {
        let Some(message) = self.dispatch_until_lifecycle(&mut batch, ui) else {
            return Ok(roster);
        };
        let (action, kind) = if matches!(message.get_type(), GameMessageType::ClearGameData) {
            (NativeCommandAction::ClearGameData, CommandActionKind::Clear)
        } else {
            (
                NativeCommandAction::PrepareNewGame(message),
                CommandActionKind::NewGame,
            )
        };
        Err(CommandPhaseYield {
            action: Some(action),
            kind,
            remaining: batch,
            roster,
            frame,
        })
    }

    /// GameLogic.cpp:2516-2529 dispatches each message to completion before
    /// reading the next. A later order can use a selection made in this batch.
    fn dispatch_until_lifecycle(
        &mut self,
        batch: &mut AdmittedCommandBatch,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<GameMessage> {
        while let Some(command) = batch.pop_front() {
            let message = match command {
                AdmittedCommand::Queued(command) => {
                    self.execute_command_with_effects(command, ui.reborrow());
                    continue;
                }
                AdmittedCommand::Message(message) => message,
            };
            let player = message.get_player_index();
            let player_id = player as u32;
            match message.get_type() {
                GameMessageType::ClearGameData | GameMessageType::NewGame => return Some(message),
                GameMessageType::CreateTeamSlot(slot) => {
                    self.process_player_create_team(
                        player_id,
                        *slot,
                        &crate::command_system::object_ids_from_message(&message),
                    );
                }
                GameMessageType::SelectTeamSlot(slot) => {
                    self.process_player_select_team(player_id, *slot);
                }
                GameMessageType::AddTeamSlot(slot) => {
                    self.process_player_add_team(player_id, *slot);
                }
                _ => {
                    for command in self.dispatch_admitted_message_owned(&message) {
                        self.execute_command_with_effects(command, ui.reborrow());
                    }
                    continue;
                }
            }
            self.timing.replay_pending.queue_selection_remirror(player);
        }
        None
    }

    pub(crate) fn begin_native_logic_tick(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        budget: Option<usize>,
        mut ui: crate::game_logic::ScriptPresentationEffects<'_>,
        mut before: impl FnMut(u32) -> Option<u32>,
        after: impl FnMut(&mut Self),
    ) -> NativeTickProgress {
        if let Err(error) =
            ui.validate_projected_radius_recipient(self.requires_native_drawable_owner())
        {
            return NativeTickProgress::Failed(error);
        }
        let delta = timing.map_or(dt, FrameTiming::delta_seconds);
        let pending = self.step_simulation_with_callbacks(
            FixedStepBatch::new(delta, budget.map(|n| n.max(1))),
            |world, fixed| {
                let client_frame = before(world.timing.frame);
                if let Some(ui) = ui.ui.as_deref_mut() {
                    ui.admit_command_hint_client_frame(client_frame);
                }
                world.update_simulation_with_command_phase(fixed, ui.reborrow(), CommandPhase::Native)
            },
            after,
        );
        match pending {
            Ok(Some(pending)) => NativeTickProgress::CommandBoundary(pending),
            Ok(None) => NativeTickProgress::Complete(self.sim_timing_snapshot()),
            Err(error) => NativeTickProgress::Failed(error),
        }
    }

    pub(crate) fn resume_native_logic_tick(
        &mut self,
        mut pending: NativeTickContinuation,
        completion: NativeCommandCompletion,
        mut ui: crate::game_logic::ScriptPresentationEffects<'_>,
        mut before: impl FnMut(u32) -> Option<u32>,
        mut after: impl FnMut(&mut Self),
    ) -> NativeTickProgress {
        if let Err(error) =
            ui.validate_projected_radius_recipient(self.requires_native_drawable_owner())
        {
            return NativeTickProgress::Failed(error);
        }
        if let Some(error) = self.object_retirement_error() {
            return NativeTickProgress::Failed(error);
        }
        if let Some(error) = self.team_creation_error() {
            return NativeTickProgress::Failed(error);
        }
        let reject = |reason: &str| {
            NativeTickProgress::Failed(generals_sim::GameLogicError::Configuration(reason.into()))
        };
        if !std::sync::Weak::ptr_eq(
            &pending.receiving_services,
            &std::sync::Arc::downgrade(&self.services.world_services),
        ) {
            return reject("source cursor resumed on a different receiving world");
        }
        if pending.phase.action.is_some() {
            return reject("consume source action before resuming");
        }
        match (pending.phase.kind, completion) {
            (CommandActionKind::Clear, NativeCommandCompletion::Cleared { reset_performed }) => {
                if reset_performed {
                    pending.lifecycle.record_reset();
                    pending.phase.roster = FrameObjectRoster::AfterReset;
                }
            }
            (CommandActionKind::NewGame, NativeCommandCompletion::NewGamePrepared { prepared }) => {
                if prepared {
                    pending.lifecycle.record_prepared_start();
                }
            }
            _ => return reject("source command completion does not match its continuation"),
        }
        let CommandPhaseYield {
            remaining,
            roster,
            frame,
            ..
        } = pending.phase;
        let random = self.timing.logic_random.clone();
        let outcome = game_engine::common::random_value::with_session_random(&random, || {
            self.run_owned_logic_phase(|world| {
                    match world.dispatch_native_command_batch(remaining, &mut ui, frame, roster) {
                        Err(phase) => SimulationStepOutcome::CommandBoundary(phase),
                        Ok(roster) => frame.run_after_commands(
                            &mut LiveFrame {
                                travel: Default::default(),
                                logic: world,
                                effects: ui.reborrow(),
                            },
                            roster,
                        ),
                    }
            })
        });
        if let Some(error) = self.team_creation_error() {
            return NativeTickProgress::Failed(error);
        }
        match outcome {
            SimulationStepOutcome::Failed(error) => return NativeTickProgress::Failed(error),
            SimulationStepOutcome::CommandBoundary(phase) => {
                pending.phase = phase;
                return NativeTickProgress::CommandBoundary(pending);
            }
            SimulationStepOutcome::Frozen => {
                return reject("post-command tail cannot freeze again");
            }
            SimulationStepOutcome::Advanced => {}
        }
        let diagnostics =
            match pending
                .step
                .complete_command(self, frame.step_seconds, pending.lifecycle)
            {
                CommandStepOutcome::Complete(diagnostics) => diagnostics,
                CommandStepOutcome::Resume(batch) => {
                    // Finish the already-executed tail in the original batch.
                    // It consumes time once and does not trigger a second ingress.
                    let mut completed = Some(SimulationStepOutcome::Advanced);
                    let next = self.step_simulation_with_callbacks(
                        batch,
                        |world, fixed| {
                            if let Some(outcome) = completed.take() {
                                return outcome;
                            }
                            let client_frame = before(world.timing.frame);
                            if let Some(ui) = ui.ui.as_deref_mut() {
                                ui.admit_command_hint_client_frame(client_frame);
                            }
                            world.update_simulation_with_command_phase(fixed, ui.reborrow(), CommandPhase::Native)
                        },
                        &mut after,
                    );
                    return match next {
                        Ok(Some(next)) => NativeTickProgress::CommandBoundary(next),
                        Ok(None) => NativeTickProgress::Complete(self.sim_timing_snapshot()),
                        Err(error) => NativeTickProgress::Failed(error),
                    };
                }
            };
        self.work.last_fixed_step_diagnostics = diagnostics;
        // The normal central loop scopes the receiving stream through its
        // completed-frame callback. Reset/start termination must do so too.
        let random = self.timing.logic_random.clone();
        game_engine::common::random_value::with_session_random(&random, || after(self));
        if let Some(error) = self.team_creation_error() {
            return NativeTickProgress::Failed(error);
        }
        NativeTickProgress::Complete(self.sim_timing_snapshot())
    }
}

#[cfg(test)]
#[path = "command_phase_tests.rs"]
mod tests;
