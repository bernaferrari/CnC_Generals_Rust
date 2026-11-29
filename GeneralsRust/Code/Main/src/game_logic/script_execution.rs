//! The interpreter borrowed by one synchronous session walk and its callbacks.

use super::GameLogic;
use gamelogic::scripting::engine::ScriptEngine;
use generals_sim::scripting::interpreter::ScriptInterpreter;

#[derive(Clone, Copy)]
pub(crate) enum ScriptExecution<'a> {
    Receiving(&'a ScriptInterpreter),
    Legacy(&'a ScriptEngine),
}

impl<'a> ScriptExecution<'a> {
    pub(crate) fn interpreter(self) -> &'a ScriptInterpreter {
        match self {
            Self::Receiving(interpreter) => interpreter,
            Self::Legacy(engine) => engine.interpreter(),
        }
    }

    pub(crate) fn is_game_ending(self) -> bool {
        self.interpreter().frame().mission_timers.end_game_active()
    }
}

impl GameLogic {
    /// Only the deferred legacy modes need the compatibility dispatcher.
    pub(crate) fn script_execution_for<'a>(&self, engine: &'a ScriptEngine) -> ScriptExecution<'a> {
        if self.uses_legacy_script_bindings() {
            ScriptExecution::Legacy(engine)
        } else {
            ScriptExecution::Receiving(engine.interpreter())
        }
    }

    pub(crate) fn with_script_execution<R>(
        &mut self,
        operation: impl FnOnce(ScriptExecution<'_>, &mut Self) -> R,
    ) -> Option<R> {
        self.with_owned_script_engine(|engine, world| {
            operation(world.script_execution_for(engine), world)
        })
    }
}
