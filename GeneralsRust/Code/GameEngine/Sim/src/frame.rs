//! The ordered work inside an admitted simulation step (C++ GameLogic::update).

use generals_game_domain::ObjectId;

use crate::GameLogicResult;
use crate::recurring::{RecurringUpdate, RecurringUpdates, UPDATE_SLEEP_NONE};
use crate::step::FixedStepOutcome;

/// The source frame and timestep captured before scripts or commands run.
/// A native command cursor carries these values even across a world reset.
#[derive(Debug, Clone, Copy)]
pub struct LogicFrame {
    pub number: u32,
    pub step_seconds: f32,
}

/// Whether lifecycle commands can yield to the application during this step.
#[derive(Clone, Copy)]
pub enum CommandPhase {
    Standalone,
    Native,
}

/// The object order captured before command dispatch, unless a clear replaced it.
#[derive(Debug)]
pub enum FrameObjectRoster {
    BeforeCommands(Vec<ObjectId>),
    AfterReset,
}

/// Operations on the receiving match and its synchronous effect recipients.
/// The simulation controls the order and the points where a step may stop.
pub trait FrameWorld {
    type CommandBoundary;

    fn run_early_scripts(&mut self, frame: LogicFrame) -> GameLogicResult<()>;
    fn time_is_frozen(&self) -> GameLogicResult<bool>;
    fn has_admitted_clear(&mut self) -> bool;
    fn continue_from_debug_freeze(&mut self) -> GameLogicResult<()>;
    fn update_terrain(&mut self) -> GameLogicResult<()>;
    fn collect_object_ids(&mut self) -> Vec<ObjectId>;
    fn recycle_object_ids(&mut self, ids: Vec<ObjectId>);
    fn dispatch_commands(
        &mut self,
        mode: CommandPhase,
        frame: LogicFrame,
        roster: FrameObjectRoster,
    ) -> Result<FrameObjectRoster, Self::CommandBoundary>;

    /// Decides whether the step goes on after a phase has failed.
    fn carry_on(&mut self, _phase: &'static str, result: GameLogicResult<()>) -> GameLogicResult<()> {
        result
    }

    fn recurring_updates(&mut self) -> &mut RecurringUpdates;
    fn run_recurring_update(
        &mut self,
        update: RecurringUpdate,
        object_ids: &[ObjectId],
        step_seconds: f32,
    ) -> GameLogicResult<()>;
    fn update_objects(&mut self, object_ids: &[ObjectId], step_seconds: f32)
    -> GameLogicResult<()>;
    fn update_match_ai(&mut self) -> GameLogicResult<()>;
    /// Drain commands generated internally during this frame's AI update.
    ///
    /// This is NOT a second user-command drain — C++ executes user commands
    /// exactly once per frame in `processCommandList` (GameLogic.cpp:3669)
    /// and resets the list at frame end (GameLogic.cpp:3765). The only
    /// commands present in the queue at this point are internally generated
    /// by the match AI itself (special-power casts and bridge-repair dozer
    /// orders), whose C++ equivalents execute synchronously inside the AI
    /// update (`AIGroup.cpp` `doSpecialPowerAtLocation`, `AIPlayer.cpp`
    /// `aiRepair(..., CMD_FROM_AI)`); user input is only admitted between
    /// frames, so it can never enter the queue mid-frame.
    fn dispatch_internal_ai_commands(&mut self, after_reset: bool);
    fn update_production(&mut self, step_seconds: f32) -> GameLogicResult<()>;
    /// C++ `TheBuildAssistant->UPDATE()` (GameLogic.cpp:3746-3751): sale
    /// completion runs after the object/production updates and after
    /// `TheAI->UPDATE()`, never in the pre-object recurring phase.
    fn update_sale_completion(&mut self) -> GameLogicResult<()>;
    fn update_economy(&mut self, step_seconds: f32) -> GameLogicResult<()>;
    fn update_partition(&mut self) -> GameLogicResult<()>;
    fn retire_objects(&mut self) -> GameLogicResult<()>;
    fn update_weapons(&mut self) -> GameLogicResult<()>;
    fn evaluate_victory(&mut self) -> GameLogicResult<()>;
    fn expire_disabled_statuses(&mut self);
    fn update_visibility(&mut self);
}

impl LogicFrame {
    /// Run the ordinary source update, or yield a native lifecycle command.
    pub fn run<W: FrameWorld>(
        self,
        world: &mut W,
        mode: CommandPhase,
    ) -> FixedStepOutcome<W::CommandBoundary, crate::GameLogicError> {
        let roster = match self.prepare_commands(world) {
            Ok(Some(roster)) => roster,
            Ok(None) => return FixedStepOutcome::Frozen,
            Err(error) => return FixedStepOutcome::Failed(error),
        };
        match world.dispatch_commands(mode, self, roster) {
            Ok(roster) => self.run_after_commands(world, roster),
            Err(boundary) => FixedStepOutcome::CommandBoundary(boundary),
        }
    }

    fn prepare_commands(
        self,
        world: &mut impl FrameWorld,
    ) -> GameLogicResult<Option<FrameObjectRoster>> {
        let scripts = world.run_early_scripts(self);
        world.carry_on("run_early_scripts", scripts)?;
        // GameLogic.cpp:3603–3616 checks the admitted CommandList. A clear
        // resumes the same frame without checking the freeze state twice.
        if world.time_is_frozen()? {
            if !world.has_admitted_clear() {
                return Ok(None);
            }
            world.continue_from_debug_freeze()?;
        }
        // Terrain observes early script changes before commands and objects.
        let terrain = world.update_terrain();
        world.carry_on("update_terrain", terrain)?;
        Ok(Some(FrameObjectRoster::BeforeCommands(
            world.collect_object_ids(),
        )))
    }

    /// Finish the same update after its command list drains. A reset abandons
    /// the original roster, so the replacement match supplies its own IDs.
    pub fn run_after_commands<W: FrameWorld>(
        self,
        world: &mut W,
        roster: FrameObjectRoster,
    ) -> FixedStepOutcome<W::CommandBoundary, crate::GameLogicError> {
        let (object_ids, after_reset) = match roster {
            FrameObjectRoster::BeforeCommands(object_ids) => (object_ids, false),
            FrameObjectRoster::AfterReset => (world.collect_object_ids(), true),
        };
        let outcome = self.finish(world, &object_ids, after_reset);
        world.recycle_object_ids(object_ids);
        match outcome {
            Ok(()) => FixedStepOutcome::Advanced,
            Err(error) => FixedStepOutcome::Failed(error),
        }
    }

    fn finish(
        self,
        world: &mut impl FrameWorld,
        object_ids: &[ObjectId],
        after_reset: bool,
    ) -> GameLogicResult<()> {
        // The entry remains installed while its callback mutates the match.
        // On error, preserve the existing unfinished-update state.
        while let Some(token) = world.recurring_updates().next_due(self.number) {
            let done = world.run_recurring_update(token.kind, object_ids, self.step_seconds);
            world.carry_on("run_recurring_update", done)?;
            world
                .recurring_updates()
                .finish(token, self.number, UPDATE_SLEEP_NONE);
        }
        let done = world.update_objects(object_ids, self.step_seconds);
        world.carry_on("update_objects", done)?;
        // C++ GameLogic.cpp:3698-3743 — ProductionUpdate is an object update
        // module, so queue advancement and completion sample Energy before
        // TheAI->UPDATE() (GameLogic.cpp:3744) runs Player::update, whose
        // power-sabotage expiry (Player.cpp:698-701) must not be visible to
        // production until the next frame.
        let done = world.update_production(self.step_seconds);
        world.carry_on("update_production", done)?;
        let done = world.update_match_ai();
        world.carry_on("update_match_ai", done)?;
        world.dispatch_internal_ai_commands(after_reset);
        // C++ GameLogic.cpp:3746-3751 — TheBuildAssistant->UPDATE() completes
        // sales after production and AI, so a sold power plant's bonus removal
        // becomes visible at the same frame point as C++ (before partition).
        let done = world.update_sale_completion();
        world.carry_on("update_sale_completion", done)?;
        let done = world.update_economy(self.step_seconds);
        world.carry_on("update_economy", done)?;
        let done = world.update_partition();
        world.carry_on("update_partition", done)?;
        let done = world.retire_objects();
        world.carry_on("retire_objects", done)?;
        let done = world.update_weapons();
        world.carry_on("update_weapons", done)?;
        let done = world.evaluate_victory();
        world.carry_on("evaluate_victory", done)?;
        world.expire_disabled_statuses();
        world.update_visibility();
        Ok(())
    }
}
