//! The interpreter borrowed by one synchronous session walk and its callbacks.

use super::GameLogic;
use game_engine::common::game_common::MAX_PLAYER_COUNT;
use gamelogic::scripting::engine::ScriptEngine;
use gamelogic::system::engine_stores::WorldServices;
use generals_sim::scripting::interpreter::ScriptInterpreter;

pub(super) enum SessionScripts {
    Receiving(ScriptInterpreter),
    Legacy(ScriptEngine),
}

impl SessionScripts {
    pub(super) fn new(world: &WorldServices) -> Self {
        let mut names = world
            .common()
            .name_key_namespace
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        Self::Receiving(ScriptInterpreter::new(MAX_PLAYER_COUNT, &mut names))
    }

    pub(super) fn interpreter(&self) -> &ScriptInterpreter {
        match self {
            Self::Receiving(interpreter) => interpreter,
            Self::Legacy(engine) => engine.interpreter(),
        }
    }

    pub(super) fn interpreter_mut(&mut self) -> &mut ScriptInterpreter {
        match self {
            Self::Receiving(interpreter) => interpreter,
            Self::Legacy(engine) => engine.interpreter_mut(),
        }
    }
}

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
        if self.uses_legacy_script_bindings() {
            return self.with_owned_script_engine(|engine, world| {
                operation(ScriptExecution::Legacy(engine), world)
            });
        }
        let scripts = self.session_scripts.take()?;
        let owner = ScriptLoan {
            world: self,
            scripts: Some(scripts),
            detach_legacy: false,
        };
        let interpreter = owner
            .scripts
            .as_ref()
            .expect("receiving script loan")
            .interpreter();
        Some(operation(
            ScriptExecution::Receiving(interpreter),
            owner.world,
        ))
    }

    pub(crate) fn script_interpreter(&self) -> Option<&ScriptInterpreter> {
        self.session_scripts
            .as_deref()
            .map(SessionScripts::interpreter)
    }

    pub(super) fn script_interpreter_mut(&mut self) -> Option<&mut ScriptInterpreter> {
        self.session_scripts
            .as_deref_mut()
            .map(SessionScripts::interpreter_mut)
    }

    pub(crate) fn install_owned_script_engine(&mut self, engine: ScriptEngine) {
        self.named_script_cache.clear();
        self.session_scripts = Some(Box::new(SessionScripts::Legacy(engine)));
    }

    #[cfg(test)]
    pub(crate) fn take_legacy_script_engine_for_test(&mut self) -> Option<ScriptEngine> {
        Some(match *self.session_scripts.take()? {
            SessionScripts::Receiving(interpreter) => {
                ScriptEngine::from_interpreter(&self.world_services, interpreter)
            }
            SessionScripts::Legacy(engine) => engine,
        })
    }

    /// Lend the old dispatcher at a compatibility boundary.
    pub(crate) fn with_owned_script_engine<R>(
        &mut self,
        operation: impl FnOnce(&ScriptEngine, &mut Self) -> R,
    ) -> Option<R> {
        let (engine, detach_legacy) = match *self.session_scripts.take()? {
            SessionScripts::Receiving(interpreter) => (
                ScriptEngine::from_interpreter(&self.world_services, interpreter),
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
    detach_legacy: bool,
}

impl Drop for ScriptLoan<'_> {
    fn drop(&mut self) {
        self.world.session_scripts = match self.scripts.take() {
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
    use std::sync::Arc;

    #[test]
    fn offline_script_owner_survives_a_legacy_loan_and_unwind() {
        let mut world = GameLogic::new();
        let peer = GameLogic::new();
        assert!(matches!(
            world.session_scripts.as_deref(),
            Some(SessionScripts::Receiving(_))
        ));
        world
            .with_script_execution(|execution, world| {
                let ScriptExecution::Receiving(interpreter) = execution else {
                    panic!("offline world must lend its interpreter directly");
                };
                assert!(world.script_interpreter().is_none());
                interpreter
                    .frame_mut()
                    .variables
                    .set_counter("Loan", 41)
                    .unwrap();
            })
            .unwrap();

        world.prepare_native_command_mode(GameMode::Replay);
        let result = catch_unwind(AssertUnwindSafe(|| {
            world.with_script_execution(|execution, world| {
                let ScriptExecution::Legacy(engine) = execution else {
                    panic!("replay must use the legacy dispatcher");
                };
                assert!(Arc::ptr_eq(
                    &engine.owning_world_services().unwrap(),
                    &world.world_services
                ));
                assert!(world.script_interpreter().is_none());
                assert_eq!(engine.get_counter("Loan").unwrap().value, 41);
                engine.set_counter("Loan", 42).unwrap();
                panic!("test interpreter return on unwind");
            });
        }));
        assert!(result.is_err());
        world.prepare_native_command_mode(GameMode::Skirmish);
        assert!(matches!(
            world.session_scripts.as_deref(),
            Some(SessionScripts::Receiving(_))
        ));
        assert_eq!(
            world
                .script_interpreter()
                .unwrap()
                .frame()
                .variables
                .counter("Loan")
                .unwrap()
                .value,
            42
        );
        assert!(
            peer.script_interpreter()
                .unwrap()
                .frame()
                .variables
                .counter("Loan")
                .is_none()
        );
    }
}
