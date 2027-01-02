//! The interpreter borrowed by one synchronous session walk and its callbacks.

use super::GameLogic;
use game_engine::common::common_services::{CommonServices, try_common_services};
use game_engine::common::game_common::MAX_PLAYER_COUNT;
use game_engine::common::name_key_generator::NameKeyNamespace;
pub use generals_sim::scripting::interpreter::ScriptInterpreter;

/// An interpreter whose names come from `common`.
pub fn new_script_interpreter(common: &CommonServices) -> ScriptInterpreter {
    let mut names = crate::lock_or_recover(&common.name_key_namespace);
    ScriptInterpreter::new(MAX_PLAYER_COUNT, &mut names)
}

/// A detached interpreter for acceptance checks that bring their own scripts.
pub fn detached_script_interpreter() -> ScriptInterpreter {
    match try_common_services() {
        Some(common) => new_script_interpreter(&common),
        None => ScriptInterpreter::new(MAX_PLAYER_COUNT, &mut NameKeyNamespace::default()),
    }
}

impl GameLogic {
    /// Lend the session's interpreter to `operation`, and take it back even
    /// when the operation unwinds.
    pub(crate) fn with_script_execution<R>(
        &mut self,
        operation: impl FnOnce(&ScriptInterpreter, &mut Self) -> R,
    ) -> Option<R> {
        let loan = ScriptLoan {
            scripts: Some(self.scenario.scripting.session_scripts.take()?),
            world: self,
        };
        let interpreter = loan.scripts.as_deref().expect("lent interpreter");
        Some(operation(interpreter, loan.world))
    }

    pub(crate) fn script_interpreter(&self) -> Option<&ScriptInterpreter> {
        self.scenario.scripting.session_scripts.as_deref()
    }

    pub(super) fn script_interpreter_mut(&mut self) -> Option<&mut ScriptInterpreter> {
        self.scenario.scripting.session_scripts.as_deref_mut()
    }

    #[cfg(test)]
    pub(crate) fn install_script_interpreter(&mut self, interpreter: ScriptInterpreter) {
        self.scenario.scripting.named_script_cache.clear();
        self.scenario.scripting.session_scripts = Some(Box::new(interpreter));
    }

    #[cfg(test)]
    pub(crate) fn take_script_interpreter(&mut self) -> Option<ScriptInterpreter> {
        self.scenario.scripting.session_scripts.take().map(|scripts| *scripts)
    }
}

/// Returns the interpreter to its session when dropped.
struct ScriptLoan<'a> {
    world: &'a mut GameLogic,
    scripts: Option<Box<ScriptInterpreter>>,
}

impl Drop for ScriptLoan<'_> {
    fn drop(&mut self) {
        self.world.scenario.scripting.session_scripts = self.scripts.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::GameMode;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn every_mode_runs_scripts_on_the_worlds_own_interpreter() {
        let counter = |world: &GameLogic| {
            world.script_interpreter().unwrap().frame().variables.counter("Loan").map(|c| c.value)
        };
        let mut world = GameLogic::new();
        let peer = GameLogic::new();
        for (step, mode) in [GameMode::Skirmish, GameMode::Replay, GameMode::Lan, GameMode::Internet]
            .into_iter()
            .enumerate()
        {
            world.prepare_native_command_mode(mode);
            // The interpreter comes back even when the borrowed walk unwinds.
            let result = catch_unwind(AssertUnwindSafe(|| {
                world.with_script_execution(|interpreter, world| {
                    assert!(world.script_interpreter().is_none());
                    interpreter.frame_mut().variables.set_counter("Loan", 41 + step as i32).unwrap();
                    panic!("test interpreter return on unwind");
                });
            }));
            assert!(result.is_err());
            assert_eq!(counter(&world), Some(41 + step as i32));
        }
        assert_eq!(counter(&peer), None);
    }
}
