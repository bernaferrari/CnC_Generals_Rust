//! Bind one interpreter operation to the match receiving its script effects.

use super::driver::ScriptExecutionDriver;
use super::frame::ScriptFrameDriver;
use super::interpreter::ScriptInterpreter;
use super::object_actions::ObjectAction;
use super::player_actions::PlayerAction;
use super::program::{Condition, ScriptAction, ScriptActionType};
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
pub trait ScriptProgramFallback<'session> {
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
    ) -> Box<dyn StandaloneSequentialActors + 'session>;
    fn random_int(&self, low: i32, high: i32) -> i32;
    fn random_real(&self, low: f32, high: f32) -> f32;
    fn priority_template_name(&self, name: &str) -> Option<String>;
    fn priority_templates_with_kind(&self, kind: KindOfMask) -> Option<Vec<String>>;
    fn create_named_cache(&self);
    fn destroy_win_lose_window(&self) -> GameLogicResult<()>;
    fn queue_clear_game_data(&self);
    fn side_player(&mut self, side: usize) -> Option<String>;
    fn update_teams(&self) -> GameLogicResult<()>;
}

pub struct ReceivingScriptProgram<'a> {
    interpreter: &'a ScriptInterpreter,
    world: &'a mut dyn ScriptExecutionDriver,
    fallback: Option<&'a mut dyn ScriptProgramFallback<'a>>,
}

impl<'a> ReceivingScriptProgram<'a> {
    /// Bind execution to a world that supplies all authored observations and effects.
    pub fn new(
        interpreter: &'a ScriptInterpreter,
        world: &'a mut dyn ScriptExecutionDriver,
    ) -> Self {
        Self {
            interpreter,
            world,
            fallback: None,
        }
    }

    pub fn with_fallback(
        interpreter: &'a ScriptInterpreter,
        world: &'a mut dyn ScriptExecutionDriver,
        fallback: &'a mut dyn ScriptProgramFallback<'a>,
    ) -> Self {
        Self {
            interpreter,
            world,
            fallback: Some(fallback),
        }
    }

    /// C++ ScriptEngine::friend_executeAction. Resolve the controller at the
    /// action boundary, since the condition can change it before this call.
    pub fn execute_team_actions(
        &mut self,
        action: &ScriptAction,
        team: Option<u32>,
        frame: u32,
    ) -> GameLogicResult<()> {
        let interpreter = self.interpreter;
        let player = team.and_then(|id| match self.world.team_current_player(id) {
            ScriptOwnerQuery::Present(player) => player,
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => self.fallback.as_ref()?.team_player(id),
        });
        let _restore = interpreter.enter_team_call(team, player);
        execute_action_chain(interpreter, Some(action), frame, self).map(|_| ())
    }
}

impl ScriptProgramDriver for ReceivingScriptProgram<'_> {
    #[inline]
    fn difficulty(&self) -> ScriptDifficulty {
        self.interpreter
            .with_current_player(|player| {
                player.and_then(|name| match self.world.current_player_ai_difficulty(name) {
                    ScriptOwnerQuery::Present(difficulty) => Some(difficulty),
                    ScriptOwnerQuery::Missing => None,
                    ScriptOwnerQuery::Unavailable => {
                        self.fallback.as_ref()?.player_difficulty(name)
                    }
                })
            })
            .unwrap_or_else(|| self.interpreter.frame().difficulty.into())
    }

    fn condition_team_after(&self, name: &str, after: Option<u32>) -> Option<u32> {
        match self.world.condition_team_after(name, after) {
            ScriptOwnerQuery::Present(id) => id,
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => {
                self.fallback.as_ref()?.condition_team_after(name, after)
            }
        }
    }

    fn condition_queries(&mut self) -> impl ScriptConditionQueries + '_ {
        let fallback = self
            .fallback
            .as_deref()
            .map(|fallback| fallback.condition_fallback());
        ScriptDriverQueries::new(self.world, fallback)
    }

    fn evaluate_world_condition(&mut self, condition: &mut Condition) -> GameLogicResult<bool> {
        if let Some(fallback) = &self.fallback {
            fallback.evaluate_world_condition(condition, self.world)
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
        let fallback = self.fallback.as_ref().ok_or_else(|| {
            GameLogicError::Configuration(format!(
                "Script action error: {}",
                ScriptError::MissingReceivingEffect(action.action_type),
            ))
        })?;
        fallback.execute_world_action(action, self.world)
    }

    fn receiving_world(&mut self) -> &mut dyn ScriptExecutionDriver {
        self.world
    }

    fn execute_standalone_player_action(
        &mut self,
        opcode: ScriptActionType,
        action: PlayerAction<'_>,
    ) -> Result<ScriptActionResult, ScriptError> {
        self.fallback
            .as_ref()
            .ok_or(ScriptError::MissingReceivingEffect(opcode))?
            .execute_player_action(action, self.world)
    }

    fn execute_standalone_object_action(
        &mut self,
        opcode: ScriptActionType,
        action: ObjectAction<'_>,
    ) -> Result<ScriptActionResult, ScriptError> {
        Ok(self
            .fallback
            .as_ref()
            .ok_or(ScriptError::MissingReceivingEffect(opcode))?
            .execute_object_action(action))
    }

    fn timer_random_int(&self, low: i32, high: i32) -> Result<i32, ScriptError> {
        self.world
            .logic_random()
            .map(|random| random.next_int(low, high))
            .or_else(|| {
                self.fallback
                    .as_ref()
                    .map(|fallback| fallback.random_int(low, high))
            })
            .ok_or(ScriptError::MissingReceivingRandom)
    }

    fn timer_random_real(&self, low: f32, high: f32) -> Result<f32, ScriptError> {
        self.world
            .logic_random()
            .map(|random| random.next_real(low, high))
            .or_else(|| {
                self.fallback
                    .as_ref()
                    .map(|fallback| fallback.random_real(low, high))
            })
            .ok_or(ScriptError::MissingReceivingRandom)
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
            ScriptOwnerQuery::Unavailable => self.fallback.as_ref()?.priority_template_name(name),
        }
    }

    fn priority_templates_with_kind(&self, kind: KindOfMask) -> Option<Vec<String>> {
        match self.world.priority_templates_with_kind(kind) {
            ScriptOwnerQuery::Present(names) => Some(names),
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => {
                self.fallback.as_ref()?.priority_templates_with_kind(kind)
            }
        }
    }

    fn after_action(&mut self) -> GameLogicResult<()> {
        self.world.after_action()
    }
}

impl<'a> SequentialProgramDriver for ReceivingScriptProgram<'a> {
    type StandaloneActors = Box<dyn StandaloneSequentialActors + 'a>;

    fn resolve_standalone_sequence_actors(
        &self,
        object: Option<u32>,
        team: Option<u32>,
    ) -> Option<Self::StandaloneActors> {
        self.fallback
            .as_ref()
            .map(|fallback| fallback.resolve_sequence_actors(object, team))
    }
}

impl ScriptFrameDriver for ReceivingScriptProgram<'_> {
    fn create_named_cache(&mut self) -> GameLogicResult<()> {
        if self.world.initialize_named_cache().is_none() {
            self.fallback
                .as_ref()
                .ok_or_else(|| missing_frame_owner("named cache"))?
                .create_named_cache();
        }
        log::info!("ScriptEngine first update: named cache populated");
        Ok(())
    }

    fn destroy_win_lose_window(&mut self) -> GameLogicResult<()> {
        self.world.destroy_win_lose_window().unwrap_or_else(|| {
            self.fallback
                .as_ref()
                .ok_or_else(|| missing_frame_owner("window close"))?
                .destroy_win_lose_window()
        })?;
        self.world.after_action()
    }

    fn queue_clear_game_data(&mut self) -> GameLogicResult<()> {
        log::info!("End game timer expired, appending MSG_CLEAR_GAME_DATA");
        if self.world.enqueue_clear_game_data().is_none() {
            self.fallback
                .as_ref()
                .ok_or_else(|| missing_frame_owner("game end"))?
                .queue_clear_game_data();
        }
        Ok(())
    }

    fn side_player(&mut self, side: usize) -> Option<String> {
        match self.world.side_script_current_player(side) {
            ScriptOwnerQuery::Present(player) => player,
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => self.fallback.as_mut()?.side_player(side),
        }
    }

    fn update_teams(&mut self, interpreter: &ScriptInterpreter) -> GameLogicResult<()> {
        self.world
            .update_team_states(interpreter)
            .unwrap_or_else(|| {
                self.fallback
                    .as_ref()
                    .ok_or_else(|| missing_frame_owner("team states"))?
                    .update_teams()
            })
    }
}

fn missing_frame_owner(operation: &str) -> GameLogicError {
    GameLogicError::Configuration(format!(
        "Receiving match did not supply its script {operation} owner"
    ))
}
