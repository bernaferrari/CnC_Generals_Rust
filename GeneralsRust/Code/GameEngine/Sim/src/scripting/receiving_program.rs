//! Bind one interpreter operation to the match receiving its script effects.

use super::driver::ScriptExecutionDriver;
use super::frame::ScriptFrameDriver;
use super::interpreter::ScriptInterpreter;
use super::program::{Condition, ScriptAction};
use super::program_execution::{
    ScriptConditionQueries, ScriptDifficulty, ScriptProgramDriver, execute_action_chain,
};
pub use super::receiving_queries::ScriptDriverQueries;
use super::world::ScriptOwnerQuery;
use super::{ScriptActionResult, ScriptError};
use crate::{GameLogicError, GameLogicResult};
use game_engine::common::system::kind_of::KindOfMask;

pub struct ReceivingScriptProgram<'a> {
    interpreter: &'a ScriptInterpreter,
    world: &'a mut dyn ScriptExecutionDriver,
}

impl<'a> ReceivingScriptProgram<'a> {
    /// Bind execution to a world that supplies all authored observations and effects.
    pub fn new(
        interpreter: &'a ScriptInterpreter,
        world: &'a mut dyn ScriptExecutionDriver,
    ) -> Self {
        Self { interpreter, world }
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
            ScriptOwnerQuery::Missing | ScriptOwnerQuery::Unavailable => None,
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
                    ScriptOwnerQuery::Missing | ScriptOwnerQuery::Unavailable => None,
                })
            })
            .unwrap_or_else(|| self.interpreter.frame().difficulty.into())
    }

    fn condition_team_after(&self, name: &str, after: Option<u32>) -> Option<u32> {
        match self.world.condition_team_after(name, after) {
            ScriptOwnerQuery::Present(id) => id,
            ScriptOwnerQuery::Missing | ScriptOwnerQuery::Unavailable => None,
        }
    }

    fn condition_queries(&mut self) -> impl ScriptConditionQueries + '_ {
        ScriptDriverQueries::new(self.world)
    }

    fn evaluate_world_condition(&mut self, condition: &mut Condition) -> GameLogicResult<bool> {
        Err(GameLogicError::Configuration(format!(
            "Receiving match did not supply a result for {:?}",
            condition.get_condition_type(),
        )))
    }

    fn execute_world_action(
        &mut self,
        action: &ScriptAction,
    ) -> GameLogicResult<ScriptActionResult> {
        Err(GameLogicError::Configuration(format!(
            "Script action error: {}",
            ScriptError::MissingReceivingEffect(action.action_type),
        )))
    }

    fn receiving_world(&mut self) -> &mut dyn ScriptExecutionDriver {
        self.world
    }

    fn timer_random_int(&self, low: i32, high: i32) -> Result<i32, ScriptError> {
        self.world
            .logic_random()
            .map(|random| random.next_int(low, high))
            .ok_or(ScriptError::MissingReceivingRandom)
    }

    fn timer_random_real(&self, low: f32, high: f32) -> Result<f32, ScriptError> {
        self.world
            .logic_random()
            .map(|random| random.next_real(low, high))
            .ok_or(ScriptError::MissingReceivingRandom)
    }

    fn priority_template_name(&self, name: &str) -> Option<String> {
        match self.world.literal_template_exists(name) {
            ScriptOwnerQuery::Present(true) => Some(name.to_owned()),
            ScriptOwnerQuery::Present(false)
            | ScriptOwnerQuery::Missing
            | ScriptOwnerQuery::Unavailable => None,
        }
    }

    fn priority_templates_with_kind(&self, kind: KindOfMask) -> Option<Vec<String>> {
        match self.world.priority_templates_with_kind(kind) {
            ScriptOwnerQuery::Present(names) => Some(names),
            ScriptOwnerQuery::Missing | ScriptOwnerQuery::Unavailable => None,
        }
    }

    fn after_action(&mut self) -> GameLogicResult<()> {
        self.world.after_action()
    }
}

impl ScriptFrameDriver for ReceivingScriptProgram<'_> {
    fn create_named_cache(&mut self) -> GameLogicResult<()> {
        self.world
            .initialize_named_cache()
            .ok_or_else(|| missing_frame_owner("named cache"))?;
        log::info!("ScriptEngine first update: named cache populated");
        Ok(())
    }

    fn destroy_win_lose_window(&mut self) -> GameLogicResult<()> {
        self.world
            .destroy_win_lose_window()
            .ok_or_else(|| missing_frame_owner("window close"))??;
        self.world.after_action()
    }

    fn queue_clear_game_data(&mut self) -> GameLogicResult<()> {
        log::info!("End game timer expired, appending MSG_CLEAR_GAME_DATA");
        self.world
            .enqueue_clear_game_data()
            .ok_or_else(|| missing_frame_owner("game end"))
    }

    fn side_player(&mut self, side: usize) -> Option<String> {
        match self.world.side_script_current_player(side) {
            ScriptOwnerQuery::Present(player) => player,
            ScriptOwnerQuery::Missing | ScriptOwnerQuery::Unavailable => None,
        }
    }

    fn update_teams(&mut self, interpreter: &ScriptInterpreter) -> GameLogicResult<()> {
        self.world
            .update_team_states(interpreter)
            .ok_or_else(|| missing_frame_owner("team states"))?
    }
}

fn missing_frame_owner(operation: &str) -> GameLogicError {
    GameLogicError::Configuration(format!(
        "Receiving match did not supply its script {operation} owner"
    ))
}
