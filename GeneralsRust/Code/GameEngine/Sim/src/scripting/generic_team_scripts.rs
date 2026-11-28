//! Player::update and Team::updateGenericScripts (Player.cpp:679, Team.cpp:2506).

use super::interpreter::ScriptInterpreter;
use super::program::Script;
use super::receiving_program::{ReceivingScriptProgram, ScriptProgramFallback};
use crate::GameLogicResult;
use game_engine::common::rts::team::MAX_GENERIC_SCRIPTS;
use std::ops::DerefMut;

/// Exact identities and runtime loans supplied by the receiving team factory.
/// The interpreter runs callbacks only after the factory and team guards end.
pub trait GenericTeamScripts {
    type Prototype;
    type Team;

    fn prototypes(&self, controller: u32) -> Vec<Self::Prototype>;
    fn teams(&self, controller: u32, prototype: &Self::Prototype) -> Vec<Self::Team>;
    fn owns_team(&self, prototype: &Self::Prototype, team: &Self::Team) -> bool;
    fn team_id(&self, team: &Self::Team) -> u32;
    fn should_attempt(&self, team: &Self::Team, slot: usize) -> bool;
    fn disable_attempt(&self, team: &Self::Team, slot: usize);
    fn prototype_name<'a>(&self, prototype: &'a Self::Prototype) -> &'a str;
    fn script_name<'a>(&self, prototype: &'a Self::Prototype, slot: usize) -> Option<&'a str>;
    fn take_runtime(
        &self,
        prototype: &Self::Prototype,
        slot: usize,
        load: impl FnOnce() -> Option<Script>,
    ) -> GameLogicResult<Option<impl DerefMut<Target = Script>>>;
}

impl ScriptInterpreter {
    pub fn run_generic_team_scripts(
        &self,
        controller: u32,
        frame: u32,
        factory: &impl GenericTeamScripts,
        program: &mut ReceivingScriptProgram<'_, impl ScriptProgramFallback>,
    ) -> GameLogicResult<()> {
        for prototype in factory.prototypes(controller) {
            // Open the instance list when this prototype is reached. An earlier
            // callback can admit an instance for a later prototype in this pass.
            for team in factory.teams(controller, &prototype) {
                let team_id = Some(factory.team_id(&team));
                for slot in 0..MAX_GENERIC_SCRIPTS {
                    if !factory.owns_team(&prototype, &team) {
                        break;
                    }
                    if !factory.should_attempt(&team, slot) {
                        continue;
                    }
                    let Some(name) = factory
                        .script_name(&prototype, slot)
                        .filter(|name| !name.is_empty())
                    else {
                        factory.disable_attempt(&team, slot);
                        continue;
                    };
                    let Some(mut script) = factory.take_runtime(&prototype, slot, || {
                        self.sides()
                            .find_script(name, false, Script::duplicate_definition)
                    })?
                    else {
                        factory.disable_attempt(&team, slot);
                        continue;
                    };
                    let condition = match self.evaluate_call_conditions(
                        &mut script,
                        team_id,
                        None,
                        frame,
                        program,
                    ) {
                        Ok(value) => value,
                        Err(error) => {
                            log::warn!(
                                "Team generic script '{}' evaluation failed for team '{}': {}",
                                name,
                                factory.prototype_name(&prototype),
                                error,
                            );
                            continue;
                        }
                    };
                    let still_eligible = factory.should_attempt(&team, slot);
                    if condition && still_eligible && factory.owns_team(&prototype, &team) {
                        if script.is_one_shot() {
                            factory.disable_attempt(&team, slot);
                        }
                        if let Some(action) = script.get_action() {
                            program.execute_team_actions(action, team_id, frame)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
