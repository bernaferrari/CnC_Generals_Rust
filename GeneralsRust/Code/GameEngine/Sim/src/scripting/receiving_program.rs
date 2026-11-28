//! Bind one interpreter operation to the match receiving its script effects.

use super::driver::ScriptExecutionDriver;
use super::frame::ScriptFrameDriver;
use super::interpreter::ScriptInterpreter;
use super::object_actions::ObjectAction;
use super::player_actions::PlayerAction;
use super::program::{Condition, ScriptAction};
use super::program_execution::{
    ScriptConditionQueries, ScriptDifficulty, ScriptProgramDriver, execute_action_chain,
};
pub use super::receiving_queries::{ScriptConditionFallback, ScriptDriverQueries};
use super::sequential_scripts::{SequentialProgramDriver, StandaloneSequentialActors};
use super::world::ScriptOwnerQuery;
use super::{ScriptActionResult, ScriptError};
use crate::{GameLogicError, GameLogicResult};
use game_engine::common::system::kind_of::KindOfMask;

/// Operations that still require the standalone engine after the receiving
/// world declines them. The program calls these at the original callback slot.
pub trait ScriptProgramFallback {
    type SequentialActors: StandaloneSequentialActors;

    fn condition_fallback(&self) -> &dyn ScriptConditionFallback;
    fn evaluate_world_condition(
        &self,
        condition: &mut Condition,
        world: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<bool>;
    fn execute_world_action(
        &self,
        action: &ScriptAction,
        world: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<ScriptActionResult>;
    fn execute_player_action(
        &self,
        action: PlayerAction<'_>,
        world: &mut dyn ScriptExecutionDriver,
    ) -> Result<ScriptActionResult, ScriptError>;
    fn execute_object_action(&self, action: ObjectAction<'_>) -> ScriptActionResult;
    fn player_difficulty(&self, name: &str) -> Option<ScriptDifficulty>;
    fn team_player(&self, team: u32) -> Option<String>;
    fn condition_team_after(&self, name: &str, after: Option<u32>) -> Option<u32>;
    fn resolve_sequence_actors(
        &self,
        object: Option<u32>,
        team: Option<u32>,
    ) -> Self::SequentialActors;
    fn random_int(&self, low: i32, high: i32) -> i32;
    fn random_real(&self, low: f32, high: f32) -> f32;
    fn priority_template_name(&self, name: &str) -> Option<String>;
    fn priority_templates_with_kind(&self, kind: KindOfMask) -> Option<Vec<String>>;
    fn create_named_cache(&self);
    fn destroy_win_lose_window(&self) -> GameLogicResult<()>;
    fn queue_clear_game_data(&self);
    fn side_player(&mut self, side: usize) -> Option<String>;
    fn update_teams(&self) -> GameLogicResult<()>;
    fn frame_completed(&self) {}
}

pub struct ReceivingScriptProgram<'a, F> {
    interpreter: &'a ScriptInterpreter,
    world: &'a mut dyn ScriptExecutionDriver,
    fallback: F,
}

impl<'a, F> ReceivingScriptProgram<'a, F> {
    pub fn new(
        interpreter: &'a ScriptInterpreter,
        world: &'a mut dyn ScriptExecutionDriver,
        fallback: F,
    ) -> Self {
        Self {
            interpreter,
            world,
            fallback,
        }
    }
}

impl<F: ScriptProgramFallback> ReceivingScriptProgram<'_, F> {
    /// C++ ScriptEngine::friend_executeAction. Resolve the controller at the
    /// action boundary, since the condition can change it before this call.
    pub fn execute_team_actions(
        &mut self,
        action: &ScriptAction,
        team: Option<u32>,
        frame: u32,
    ) -> GameLogicResult<()> {
        let interpreter = self.interpreter;
        interpreter.observe_object_count_changed_frame(self.world);
        let player = team.and_then(|id| match self.world.team_current_player(id) {
            ScriptOwnerQuery::Present(player) => player,
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => self.fallback.team_player(id),
        });
        let _restore = interpreter.enter_team_call(team, player);
        execute_action_chain(interpreter, Some(action), frame, self).map(|_| ())
    }
}

impl<F: ScriptProgramFallback> ScriptProgramDriver for ReceivingScriptProgram<'_, F> {
    fn difficulty(&self) -> ScriptDifficulty {
        self.interpreter
            .current_player()
            .as_deref()
            .and_then(|name| match self.world.current_player_ai_difficulty(name) {
                ScriptOwnerQuery::Present(difficulty) => Some(difficulty),
                ScriptOwnerQuery::Missing => None,
                ScriptOwnerQuery::Unavailable => self.fallback.player_difficulty(name),
            })
            .unwrap_or_else(|| self.interpreter.frame().difficulty.into())
    }

    fn condition_team_after(&self, name: &str, after: Option<u32>) -> Option<u32> {
        match self.world.condition_team_after(name, after) {
            ScriptOwnerQuery::Present(id) => id,
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => self.fallback.condition_team_after(name, after),
        }
    }

    fn condition_queries(&mut self) -> impl ScriptConditionQueries + '_ {
        let fallback = self
            .world
            .allows_legacy_condition_fallback()
            .then(|| self.fallback.condition_fallback());
        ScriptDriverQueries::new(self.world, fallback)
    }

    fn evaluate_world_condition(&mut self, condition: &mut Condition) -> GameLogicResult<bool> {
        if self.world.allows_legacy_condition_fallback() {
            self.fallback
                .evaluate_world_condition(condition, self.world)
        } else {
            Err(GameLogicError::Configuration(format!(
                "Receiving match did not supply a result for {:?}",
                condition.get_condition_type(),
            )))
        }
    }

    fn execute_world_action(
        &mut self,
        action: &ScriptAction,
    ) -> GameLogicResult<ScriptActionResult> {
        self.fallback.execute_world_action(action, self.world)
    }

    fn receiving_world(&mut self) -> &mut dyn ScriptExecutionDriver {
        self.world
    }

    fn execute_standalone_player_action(
        &mut self,
        action: PlayerAction<'_>,
    ) -> Result<ScriptActionResult, ScriptError> {
        self.fallback.execute_player_action(action, self.world)
    }

    fn execute_standalone_object_action(&mut self, action: ObjectAction<'_>) -> ScriptActionResult {
        self.fallback.execute_object_action(action)
    }

    fn timer_random_int(&self, low: i32, high: i32) -> i32 {
        self.world.logic_random().map_or_else(
            || self.fallback.random_int(low, high),
            |random| random.next_int(low, high),
        )
    }

    fn timer_random_real(&self, low: f32, high: f32) -> f32 {
        self.world.logic_random().map_or_else(
            || self.fallback.random_real(low, high),
            |random| random.next_real(low, high),
        )
    }

    fn script_activation_changed(&self, name: &str, active: bool) {
        self.interpreter
            .presentation()
            .notify_script_activation(name, active);
    }

    fn priority_template_name(&self, name: &str) -> Option<String> {
        match self.world.literal_template_exists(name) {
            ScriptOwnerQuery::Present(true) => Some(name.to_owned()),
            ScriptOwnerQuery::Present(false) | ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => self.fallback.priority_template_name(name),
        }
    }

    fn priority_templates_with_kind(&self, kind: KindOfMask) -> Option<Vec<String>> {
        match self.world.priority_templates_with_kind(kind) {
            ScriptOwnerQuery::Present(names) => Some(names),
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => self.fallback.priority_templates_with_kind(kind),
        }
    }

    fn after_action(&mut self) -> GameLogicResult<()> {
        self.world.after_action()
    }
}

impl<F: ScriptProgramFallback> SequentialProgramDriver for ReceivingScriptProgram<'_, F> {
    type StandaloneActors = F::SequentialActors;

    fn resolve_standalone_sequence_actors(
        &self,
        object: Option<u32>,
        team: Option<u32>,
    ) -> Self::StandaloneActors {
        self.fallback.resolve_sequence_actors(object, team)
    }
}

impl<F: ScriptProgramFallback> ScriptFrameDriver for ReceivingScriptProgram<'_, F> {
    fn create_named_cache(&mut self) {
        initialize_named_cache(self.world, || self.fallback.create_named_cache());
    }

    fn destroy_win_lose_window(&mut self) -> GameLogicResult<()> {
        self.world
            .destroy_win_lose_window()
            .unwrap_or_else(|| self.fallback.destroy_win_lose_window())?;
        self.world.after_action()
    }

    fn queue_clear_game_data(&mut self) {
        log::info!("End game timer expired, appending MSG_CLEAR_GAME_DATA");
        if self.world.enqueue_clear_game_data().is_none() {
            self.fallback.queue_clear_game_data();
        }
    }

    fn side_player(&mut self, side: usize) -> Option<String> {
        match self.world.side_script_current_player(side) {
            ScriptOwnerQuery::Present(player) => player,
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => self.fallback.side_player(side),
        }
    }

    fn update_teams(&mut self, interpreter: &ScriptInterpreter) -> GameLogicResult<()> {
        self.world
            .update_team_states(interpreter)
            .unwrap_or_else(|| self.fallback.update_teams())
    }

    fn frame_completed(&mut self) {
        self.fallback.frame_completed();
    }
}

pub fn initialize_named_cache(world: &mut dyn ScriptExecutionDriver, fallback: impl FnOnce()) {
    if world.initialize_named_cache().is_none() {
        fallback();
    }
    log::info!("ScriptEngine first update: named cache populated");
}
