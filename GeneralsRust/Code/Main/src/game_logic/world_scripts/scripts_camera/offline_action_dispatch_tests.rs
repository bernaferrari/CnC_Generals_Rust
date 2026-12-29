use super::script_execution_driver::HostScriptExecutionDriver;
use crate::game_logic::{GameLogic, GameMode, ScriptExecution};
use game_engine::common::game_common::MAX_PLAYER_COUNT;
use game_engine::common::name_key_generator::NameKeyNamespace;
use game_engine::common::script_templates::ScriptTemplateCatalog;
use generals_sim::scripting::interpreter::ScriptInterpreter;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};
use generals_sim::scripting::program_execution::dispatch_action;

#[test]
fn every_action_uses_the_receiving_dispatcher_with_missing_subjects() {
    let catalog = ScriptTemplateCatalog::new(&mut NameKeyNamespace::new());
    for mode in [GameMode::SinglePlayer, GameMode::Skirmish, GameMode::Shell, GameMode::Replay, GameMode::Lan] {
        let mut rejected = Vec::new();
        for (ordinal, definition) in catalog.actions().iter().enumerate() {
            let kind = ScriptActionType::from_u32(ordinal as u32).unwrap();
            let mut world = GameLogic::new();
            world.rules.match_rules.game_mode = mode;
            world.scenario.scripting.session_scripts = None;
            let mut action = ScriptAction::new(kind);
            let parameters: &[ParameterType] = match kind {
                // The original dispatcher keeps the retired upgrade opcode
                // and reads the target omitted from the all-abilities editor count.
                ScriptActionType::NamedReceiveUpgrade => {
                    &[ParameterType::Unit, ParameterType::Upgrade]
                }
                ScriptActionType::TeamAllUseCommandbuttonOnNamed => &[
                    ParameterType::Team,
                    ParameterType::CommandbuttonAllAbilities,
                    ParameterType::Unit,
                ],
                _ => definition.base.parameters.as_slice(),
            };
            for &parameter in parameters {
                action
                    .add_parameter(Parameter::with_string(parameter, "MissingSubject".into()))
                    .unwrap();
            }
            let interpreter =
                ScriptInterpreter::new(MAX_PLAYER_COUNT, &mut NameKeyNamespace::default());
            let mut driver = HostScriptExecutionDriver::with_execution(
                &mut world,
                ScriptExecution(&interpreter),
            );
            driver.with_script_program(|runtime, frame, program| {
                // Dispatch directly so sequential actions can check their absent actor.
                if let Err(error) = dispatch_action(runtime, &action, frame, program) {
                    rejected.push((kind, error.to_string()));
                }
                Ok(())
            }).unwrap();
        }
        assert!(
            rejected.is_empty(),
            "{mode:?} rejected authored actions: {rejected:#?}"
        );
    }
}
