//! The interpreter borrowed by one synchronous session walk and its callbacks.

use super::GameLogic;
use game_engine::common::game_common::MAX_PLAYER_COUNT;
#[cfg(any(test, feature = "internal"))]
use gamelogic::scripting::engine::ScriptEngine;
use gamelogic::system::engine_stores::WorldServices;
use generals_sim::scripting::interpreter::ScriptInterpreter;

pub(super) enum SessionScripts {
    Receiving(ScriptInterpreter),
    #[cfg(any(test, feature = "internal"))]
    Legacy(ScriptEngine),
}

impl SessionScripts {
    pub(super) fn new(world: &WorldServices) -> Self {
        let mut names = crate::lock_or_recover(&world.common().name_key_namespace);
        Self::Receiving(ScriptInterpreter::new(MAX_PLAYER_COUNT, &mut names))
    }

    pub(super) fn interpreter(&self) -> &ScriptInterpreter {
        match self {
            Self::Receiving(interpreter) => interpreter,
            #[cfg(any(test, feature = "internal"))]
            Self::Legacy(engine) => engine.interpreter(),
        }
    }

    pub(super) fn interpreter_mut(&mut self) -> &mut ScriptInterpreter {
        match self {
            Self::Receiving(interpreter) => interpreter,
            #[cfg(any(test, feature = "internal"))]
            Self::Legacy(engine) => engine.interpreter_mut(),
        }
    }
}

/// The interpreter a script walk borrows, whatever the game mode.
#[derive(Clone, Copy)]
pub(crate) struct ScriptExecution<'a>(pub(crate) &'a ScriptInterpreter);

impl<'a> ScriptExecution<'a> {
    pub(crate) fn interpreter(self) -> &'a ScriptInterpreter {
        self.0
    }

    pub(crate) fn is_game_ending(self) -> bool {
        self.interpreter().frame().mission_timers.end_game_active()
    }
}

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn script_execution_for<'a>(&self, engine: &'a ScriptEngine) -> ScriptExecution<'a> {
        ScriptExecution(engine.interpreter())
    }

    pub(crate) fn with_script_execution<R>(
        &mut self,
        operation: impl FnOnce(ScriptExecution<'_>, &mut Self) -> R,
    ) -> Option<R> {
        let scripts = self.scenario.scripting.session_scripts.take()?;
        let owner = ScriptLoan {
            world: self,
            scripts: Some(scripts),
            #[cfg(test)]
            detach_legacy: false,
        };
        let interpreter = owner
            .scripts
            .as_ref()
            .expect("receiving script loan")
            .interpreter();
        Some(operation(
            ScriptExecution(interpreter),
            owner.world,
        ))
    }

    pub(crate) fn script_interpreter(&self) -> Option<&ScriptInterpreter> {
        self.scenario.scripting.session_scripts
            .as_deref()
            .map(SessionScripts::interpreter)
    }

    pub(super) fn script_interpreter_mut(&mut self) -> Option<&mut ScriptInterpreter> {
        self.scenario.scripting.session_scripts
            .as_deref_mut()
            .map(SessionScripts::interpreter_mut)
    }

    #[cfg(any(test, feature = "internal"))]
    pub(crate) fn install_owned_script_engine(&mut self, engine: ScriptEngine) {
        self.scenario.scripting.named_script_cache.clear();
        self.scenario.scripting.session_scripts = Some(Box::new(SessionScripts::Legacy(engine)));
    }

    #[cfg(test)]
    pub(crate) fn take_legacy_script_engine_for_test(&mut self) -> Option<ScriptEngine> {
        Some(match *self.scenario.scripting.session_scripts.take()? {
            SessionScripts::Receiving(interpreter) => {
                ScriptEngine::from_interpreter(&self.services.world_services, interpreter)
            }
            SessionScripts::Legacy(engine) => engine,
        })
    }

    /// Lend the interpreter inside a script engine of its own.
    #[cfg(test)]
    pub(crate) fn with_owned_script_engine<R>(
        &mut self,
        operation: impl FnOnce(&ScriptEngine, &mut Self) -> R,
    ) -> Option<R> {
        let (engine, detach_legacy) = match *self.scenario.scripting.session_scripts.take()? {
            SessionScripts::Receiving(interpreter) => (
                ScriptEngine::from_interpreter(&self.services.world_services, interpreter),
                true,
            ),
            SessionScripts::Legacy(engine) => (engine, false),
        };
        let owner = ScriptLoan {
            world: self,
            scripts: Some(Box::new(SessionScripts::Legacy(engine))),
            detach_legacy,
        };
        let Some(SessionScripts::Legacy(engine)) = owner.scripts.as_deref() else {
            unreachable!("legacy interpreter loan");
        };
        Some(operation(engine, owner.world))
    }
}

/// Restore the same script state when a borrowed world operation returns or unwinds.
struct ScriptLoan<'a> {
    world: &'a mut GameLogic,
    scripts: Option<Box<SessionScripts>>,
    #[cfg(test)]
    detach_legacy: bool,
}

impl Drop for ScriptLoan<'_> {
    fn drop(&mut self) {
        self.world.scenario.scripting.session_scripts = match self.scripts.take() {
            #[cfg(test)]
            Some(boxed) if self.detach_legacy => match *boxed {
                SessionScripts::Legacy(engine) => {
                    Some(Box::new(SessionScripts::Receiving(engine.into_interpreter())))
                }
                other => Some(Box::new(other)),
            },
            scripts => scripts,
        };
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
                world.with_script_execution(|execution, world| {
                    assert!(world.script_interpreter().is_none());
                    execution.interpreter().frame_mut().variables.set_counter("Loan", 41 + step as i32).unwrap();
                    panic!("test interpreter return on unwind");
                });
            }));
            assert!(result.is_err());
            assert_eq!(counter(&world), Some(41 + step as i32));
        }
        assert_eq!(counter(&peer), None);
    }
}
