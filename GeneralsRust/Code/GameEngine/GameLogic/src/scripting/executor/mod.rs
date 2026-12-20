//! Script action and condition executor compatibility stub.
//!
//! Legacy standalone executor implementations have been removed; receiving-match
//! execution lives in `generals_sim::scripting`.

use std::cell::RefCell;

use super::core::{Condition, OrCondition, ScriptAction};
use super::engine::{
    CanonicalScriptExecutionDriver, ScriptEngine, ScriptExecutionDriver,
};
use generals_sim::scripting::context::ScriptContext;
use generals_sim::scripting::object_actions::ObjectAction;
use generals_sim::scripting::player_actions::PlayerAction;

pub use generals_sim::scripting::world::{
    HostScriptMoneyRequest, HostScriptObjectSoundRequest,
};
pub use generals_sim::scripting::{ScriptActionResult, ScriptError};

/// Script condition evaluation result.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptConditionResult {
    /// Condition is true.
    True,
    /// Condition is false.
    False,
    /// Condition evaluation error.
    Error(String),
}

fn bool_result(value: bool) -> ScriptConditionResult {
    if value {
        ScriptConditionResult::True
    } else {
        ScriptConditionResult::False
    }
}

fn condition_truth(result: ScriptConditionResult) -> Result<bool, ScriptError> {
    match result {
        ScriptConditionResult::True => Ok(true),
        ScriptConditionResult::False => Ok(false),
        ScriptConditionResult::Error(message) => Err(ScriptError::EvaluationFailed(message)),
    }
}

/// Script action dispatcher compatibility stub.
///
/// C++ Reference: `ScriptActions::executeAction()`.
pub struct ScriptActionDispatcher<'engine> {
    engine: &'engine ScriptEngine,
    #[allow(dead_code)]
    state: &'engine RefCell<ScriptContext>,
}

impl<'engine> ScriptActionDispatcher<'engine> {
    /// Dispatch synchronously on this engine using caller-owned operation state.
    pub fn new(engine: &'engine ScriptEngine, state: &'engine RefCell<ScriptContext>) -> Self {
        Self { engine, state }
    }

    /// Script command-bar override on the dispatching engine's own world.
    pub(crate) fn set_owning_command_set_slot_override(
        &self,
        command_set_name: &str,
        slot: usize,
        button_name: Option<&str>,
    ) -> Result<(), String> {
        let bridge_slot = self
            .engine
            .with_execution_read(|engine| engine.control_bar_bridge_slot())
            .ok_or_else(|| "script command-bar override has no dispatching engine".to_string())?;
        crate::control_bar::set_command_set_slot_override_in(
            &bridge_slot,
            command_set_name,
            slot,
            button_name,
        )
    }

    /// Execute a script action.
    pub fn execute_action(
        &mut self,
        action: &ScriptAction,
    ) -> Result<ScriptActionResult, ScriptError> {
        let engine = self.engine;
        engine.with_active(|| {
            self.execute_action_with_driver(action, &mut CanonicalScriptExecutionDriver)
        })
    }

    pub(crate) fn execute_action_with_driver(
        &mut self,
        action: &ScriptAction,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> Result<ScriptActionResult, ScriptError> {
        if let Some(request) = PlayerAction::decode(action)? {
            let current = self.engine.get_current_player_name();
            return request
                .apply_to(driver, current.as_deref())
                .unwrap_or_else(|| self.execute_standalone_player_action(request, driver));
        }
        if let Some(request) = ObjectAction::decode(action)? {
            return request
                .apply_to(driver, self.engine.interpreter())
                .unwrap_or_else(|| Ok(self.execute_standalone_object_action(request)));
        }
        self.execute_legacy_action_with_driver(action, driver)
    }

    pub(crate) fn execute_legacy_action_with_driver(
        &mut self,
        action: &ScriptAction,
        _driver: &mut dyn ScriptExecutionDriver,
    ) -> Result<ScriptActionResult, ScriptError> {
        Err(ScriptError::ExecutionFailed(format!(
            "legacy script action executor removed: {:?}",
            action.action_type
        )))
    }

    pub(crate) fn execute_standalone_player_action(
        &mut self,
        _action: PlayerAction<'_>,
        _driver: &mut dyn ScriptExecutionDriver,
    ) -> Result<ScriptActionResult, ScriptError> {
        Err(ScriptError::ExecutionFailed(
            "standalone script player action executor removed".to_string(),
        ))
    }

    pub(crate) fn execute_standalone_object_action(
        &self,
        _action: ObjectAction<'_>,
    ) -> ScriptActionResult {
        ScriptActionResult::Failed(
            "standalone script object action executor removed".to_string(),
        )
    }
}

/// Script condition evaluator compatibility stub.
///
/// C++ Reference: `ScriptConditions::evaluateCondition()`.
pub struct ScriptConditionEvaluator<'engine> {
    engine: &'engine ScriptEngine,
    state: &'engine RefCell<ScriptContext>,
}

impl<'engine> ScriptConditionEvaluator<'engine> {
    /// Dispatch synchronously on this engine using caller-owned operation state.
    pub fn new(engine: &'engine ScriptEngine, state: &'engine RefCell<ScriptContext>) -> Self {
        Self { engine, state }
    }

    pub(crate) fn with_host_trigger_world<R>(
        &self,
        f: impl FnOnce(&crate::scripting::HostTriggerWorld, u32) -> R,
    ) -> R {
        let context = self.state.borrow();
        context.with_trigger_world(|world| f(world, context.current_frame))
    }

    /// Evaluate a script condition.
    pub fn evaluate_condition(
        &mut self,
        condition: &mut Condition,
    ) -> Result<ScriptConditionResult, ScriptError> {
        let engine = self.engine;
        engine.with_active(|| {
            self.evaluate_condition_with_driver(condition, &mut CanonicalScriptExecutionDriver)
        })
    }

    pub(crate) fn evaluate_condition_with_driver(
        &mut self,
        condition: &mut Condition,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> Result<ScriptConditionResult, ScriptError> {
        let engine = self.engine;
        let frame = self.state.borrow().current_frame;
        if let Some(value) = engine.interpreter().try_evaluate_receiving_condition(
            condition,
            frame,
            &mut engine.condition_queries(driver),
        )? {
            return Ok(bool_result(value));
        }
        Err(ScriptError::EvaluationFailed(format!(
            "legacy script condition executor removed: {:?}",
            condition.get_condition_type()
        )))
    }

    /// Evaluate an OR condition (disjunction of AND conditions).
    pub fn evaluate_or_condition(
        &mut self,
        or_condition: &mut OrCondition,
    ) -> Result<bool, ScriptError> {
        let engine = self.engine;
        engine.with_active(|| {
            self.evaluate_or_condition_with_driver(
                or_condition,
                &mut CanonicalScriptExecutionDriver,
            )
        })
    }

    pub(crate) fn evaluate_or_condition_with_driver(
        &mut self,
        or_condition: &mut OrCondition,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> Result<bool, ScriptError> {
        generals_sim::scripting::program_execution::evaluate_conditions(
            Some(or_condition),
            |condition| self.evaluate_condition_truth_with_driver(condition, driver),
        )
    }

    pub(crate) fn evaluate_condition_truth_with_driver(
        &mut self,
        condition: &mut Condition,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> Result<bool, ScriptError> {
        self.evaluate_condition_with_driver(condition, driver)
            .and_then(condition_truth)
    }

    /// The program walk already ran the simulation predicates for this condition.
    pub(crate) fn evaluate_world_condition_truth_with_driver(
        &mut self,
        condition: &mut Condition,
        _driver: &mut dyn ScriptExecutionDriver,
    ) -> Result<bool, ScriptError> {
        Err(ScriptError::EvaluationFailed(format!(
            "legacy script world condition executor removed: {:?}",
            condition.get_condition_type()
        )))
    }
}
