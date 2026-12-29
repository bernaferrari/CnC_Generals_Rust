//! `GameLogic` entry points that run scripts through `HostScriptExecutionDriver`.
use super::*;

#[cfg(any(test, feature = "internal", feature = "game_client"))]
impl GameLogic {
    /// Execute an acceptance interpreter through the actual borrowed Main driver.
    /// No driver or engine is installed into process state.
    pub fn update_local_script_engine_with_owner(
        &mut self,
        engine: &gamelogic::scripting::engine::ScriptEngine,
    ) -> generals_sim::GameLogicResult<()> {
        self.with_own_services_mut(|world| {
            let execution = crate::game_logic::script_execution::ScriptExecution(engine.interpreter());
            HostScriptExecutionDriver::with_execution(world, execution).advance_frame()
        })
    }

    #[cfg(test)]
    pub(crate) fn update_local_script_engine_with_effects(
        &mut self,
        engine: &gamelogic::scripting::engine::ScriptEngine,
        mut effects: crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.with_own_services_mut(|world| {
            let execution = crate::game_logic::script_execution::ScriptExecution(engine.interpreter());
            HostScriptExecutionDriver::with_effects(world, execution, effects.reborrow())
                .advance_frame()
        })
    }
}

impl GameLogic {
    /// Observe only this session's interpreter at an input boundary.
    pub(crate) fn owned_script_game_ending(&self) -> bool {
        self.script_interpreter()
            .is_some_and(|runtime| runtime.frame().mission_timers.end_game_active())
    }

    /// ScriptEngine.cpp:7785 stamps the current logic frame at each lifecycle callback.
    pub(in crate::game_logic) fn notify_script_object_count_changed(
        &self,
        interpreter: Option<&ScriptInterpreter>,
    ) -> generals_sim::GameLogicResult<()> {
        let interpreter = interpreter
            .or_else(|| self.script_interpreter())
            .ok_or_else(|| {
                generals_sim::GameLogicError::Configuration(
                    "object count notification requires the receiving script interpreter".into(),
                )
            })?;
        interpreter.set_object_count_changed_frame(self.timing.frame);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn run_object_script_with_interpreter(
        &mut self,
        engine: &gamelogic::scripting::engine::ScriptEngine,
        name: &str,
        object: ObjectId,
    ) {
        self.run_object_script_with_effects(
            self.script_execution_for(engine), name, object, &mut Default::default(),
        );
    }

    pub(crate) fn run_object_script_with_effects(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        name: &str,
        object: ObjectId,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let mut driver = HostScriptExecutionDriver::with_effects(self, engine, ui.reborrow());
        let result = driver.with_script_program(|runtime, frame, program| {
            runtime.run_object_subroutine(name, object.0, frame, program)
        });
        if let Err(error) = result {
            log::error!("attached object script failed: {error}");
        }
    }
    // Explicit UI-only adapter for standalone callers.
    #[cfg(test)]
    pub(crate) fn run_object_script_with_ui(
        &mut self,
        engine: &gamelogic::scripting::engine::ScriptEngine,
        name: &str,
        object: ObjectId,
        ui: &mut Option<&mut dyn crate::game_logic::ScriptUiEffects>,
    ) {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui
                .as_mut()
                .map(|ui| &mut **ui as &mut dyn crate::game_logic::ScriptUiEffects),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        self.run_object_script_with_effects(
            self.script_execution_for(engine), name, object, &mut effects,
        )
    }

    pub(crate) fn run_owned_object_script_with_effects(
        &mut self,
        name: &str,
        object: ObjectId,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if name.is_empty() || name == "<none>" {
            return;
        }
        assert!(
            self.scenario.scripting.session_scripts.is_some(),
            "a borrowed interpreter must be supplied explicitly for attached callbacks"
        );
        self.with_script_execution(|engine, world| {
            world.run_object_script_with_effects(engine, name, object, ui)
        });
    }
}

impl GameLogic {
    #[cfg(test)]
    pub(in crate::game_logic) fn script_context(&self) -> ScriptContext {
        ScriptContext::at_frame(self.timing.frame)
    }

    pub(crate) fn evaluate_owned_script_conditions(
        &mut self,
        engine: crate::game_logic::ScriptExecution<'_>,
        script: &mut generals_sim::scripting::program::Script,
        player_name: Option<&str>,
    ) -> bool {
        let mut driver = HostScriptExecutionDriver::with_execution(self, engine);
        driver.with_script_program(|runtime, frame, program| {
            runtime.evaluate_call_conditions(script, None, player_name, frame, program)
        }).unwrap_or_else(|error| {
            log::error!("Script condition evaluation failed: {error}");
            false
        })
    }
}

#[cfg(test)]
impl crate::game_logic::GameLogic {
    pub(in crate::game_logic) fn execute_owned_script_action_for_test(
        &mut self,
        action: &generals_sim::scripting::program::ScriptAction,
    ) {
        self.with_script_execution(|engine, world| {
            let mut driver = HostScriptExecutionDriver::with_execution(world, engine);
            driver
                .with_script_program(|_, frame, program| {
                    program.execute_team_actions(action, None, frame)
                })
                .unwrap();
        })
        .unwrap();
    }
}

#[cfg(test)]
impl GameLogic {
    /// Component fixtures enter the original initial cache phase explicitly;
    /// no timer/team progression or ambient publication is added to setup.
    pub(crate) fn initialize_receiving_named_cache_for_fixture(&mut self) {
        self.with_script_execution(|engine, world| {
            let mut driver = HostScriptExecutionDriver::with_execution(world, engine);
            driver
                .with_script_program(|runtime, _, program| {
                    runtime.initialize_named_cache_on_first_update(program)
                })
                .expect("fixture supplies its named-object cache");
        })
        .expect("fixture owns its real interpreter");
    }
}
