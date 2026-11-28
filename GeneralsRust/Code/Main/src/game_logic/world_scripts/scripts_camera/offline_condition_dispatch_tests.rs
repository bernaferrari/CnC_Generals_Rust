use super::script_execution_driver::HostScriptExecutionDriver;
use crate::game_logic::GameMode;
use generals_sim::scripting::driver::ScriptExecutionDriver;
use generals_sim::scripting::program::{
    Condition, ConditionType, MAX_PARMS, OrCondition, Parameter, ParameterType, Script,
};

#[test]
fn every_offline_script_condition_can_evaluate_with_missing_subjects() {
    let (mut world, _, _) = super::named_command_test_support::world();
    for mode in [GameMode::SinglePlayer, GameMode::Skirmish, GameMode::Shell] {
        world.game_mode = mode;
        world
            .with_owned_script_engine(|engine, world| {
                let mut driver = HostScriptExecutionDriver::with_interpreter(world, engine);
                assert!(driver.uses_receiving_script_bindings());
                driver.with_script_program(engine, |runtime, frame, program| {
                    for value in 0..=ConditionType::NumItems as u32 {
                        let kind = ConditionType::from_u32(value).unwrap();
                        let mut condition = Condition::new(kind);
                        // A missing name exercises each condition's absent-subject
                        // result. Numeric fields default to zero, as in Parameter.
                        for _ in 0..MAX_PARMS {
                            condition
                                .add_parameter(Parameter::with_string(
                                    ParameterType::Unit,
                                    "MissingSubject".into(),
                                ))
                                .unwrap();
                        }
                        let mut branch = OrCondition::new();
                        branch.set_first_and_condition(Some(Box::new(condition)));
                        let mut script = Script::new();
                        script.condition = Some(Box::new(branch));
                        runtime.evaluate_call_conditions(
                                &mut script,
                                None,
                                Some("NamedOwner"),
                                frame,
                                program,
                            )
                            .unwrap_or_else(|error| panic!("{mode:?} {kind:?}: {error}"));
                    }
                });
            })
            .unwrap();
    }
}
