//! Script action and condition executor compatibility stub.
//!
//! Legacy standalone executor implementations have been removed; receiving-match
//! execution lives in `generals_sim::scripting`.

use std::cell::RefCell;

use super::core::{Condition, OrCondition, ScriptAction};
use super::engine::{
    ScriptEngine, ScriptExecutionDriver,
};
use generals_sim::scripting::context::ScriptContext;
use generals_sim::scripting::object_actions::ObjectAction;
use generals_sim::scripting::player_actions::PlayerAction;

pub(crate) use generals_sim::scripting::ScriptActionResult;
pub(crate) use generals_sim::scripting::ScriptError;

/// Script condition evaluation result.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ScriptConditionResult {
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
pub(crate) struct ScriptActionDispatcher<'engine> {
    engine: &'engine ScriptEngine,
}

impl<'engine> ScriptActionDispatcher<'engine> {
    /// Dispatch synchronously on this engine using caller-owned operation state.
    pub(crate) fn new(engine: &'engine ScriptEngine, _state: &'engine RefCell<ScriptContext>) -> Self {
        Self { engine }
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
pub(crate) struct ScriptConditionEvaluator<'engine> {
    engine: &'engine ScriptEngine,
    state: &'engine RefCell<ScriptContext>,
}

impl<'engine> ScriptConditionEvaluator<'engine> {
    /// Dispatch synchronously on this engine using caller-owned operation state.
    pub(crate) fn new(engine: &'engine ScriptEngine, state: &'engine RefCell<ScriptContext>) -> Self {
        Self { engine, state }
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
