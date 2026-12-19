//! Player::update and Team::updateGenericScripts (Player.cpp:679, Team.cpp:2506).

use super::interpreter::ScriptInterpreter;
use super::program::Script;
use super::receiving_program::ReceivingScriptProgram;
use crate::GameLogicResult;
use crate::team::MAX_GENERIC_SCRIPTS;
use std::ops::DerefMut;

type LivePrototypesBatch<P> = (u64, Vec<(usize, P)>);

/// Exact identities and runtime loans supplied by the receiving team factory.
/// The interpreter runs callbacks only after the factory and team guards end.
pub trait GenericTeamScripts {
    type Prototype;
    type Team;

    fn prototypes(&self, controller: u32) -> Vec<Self::Prototype>;
    /// Optional single-lock fast path: returns `(admission_epoch, [(ordinal, prototype)])`
    /// containing only prototypes strictly after `after_ordinal` that currently have at
    /// least one live team instance. If `admission_epoch` changes during callbacks, the
    /// runner refreshes the remaining tail automatically.
    fn live_prototypes_after(
        &self,
        _controller: u32,
        _after_ordinal: Option<usize>,
    ) -> Option<LivePrototypesBatch<Self::Prototype>> {
        None
    }
    fn admission_epoch(&self) -> Option<u64> {
        None
    }
    fn teams(&self, controller: u32, prototype: &Self::Prototype) -> Vec<Self::Team>;
    fn owns_team(&self, prototype: &Self::Prototype, team: &Self::Team) -> bool;
    fn team_id(&self, team: &Self::Team) -> u32;
    fn should_attempt(&self, team: &Self::Team, slot: usize) -> bool;
    /// Bitmask of slots `0..MAX_GENERIC_SCRIPTS` currently eligible for attempt.
    /// Implementors with a locked team handle can read all 16 flags under one lock.
    fn attempt_mask(&self, team: &Self::Team) -> u32 {
        let mut mask = 0u32;
        for slot in 0..MAX_GENERIC_SCRIPTS {
            if self.should_attempt(team, slot) {
                mask |= 1u32 << slot;
            }
        }
        mask
    }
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
        program: &mut ReceivingScriptProgram<'_>,
    ) -> GameLogicResult<()> {
        if let Some((mut epoch, mut live)) = factory.live_prototypes_after(controller, None) {
            let mut idx = 0usize;
            while idx < live.len() {
                let (ordinal, ref prototype) = live[idx];
                idx += 1;
                self.run_generic_team_scripts_for_prototype(
                    controller,
                    frame,
                    factory,
                    prototype,
                    program,
                )?;
                if factory.admission_epoch() != Some(epoch)
                    && let Some((next_epoch, tail)) =
                        factory.live_prototypes_after(controller, Some(ordinal))
                {
                    epoch = next_epoch;
                    live = tail;
                    idx = 0;
                }
            }
            return Ok(());
        }
        for prototype in factory.prototypes(controller) {
            self.run_generic_team_scripts_for_prototype(
                controller,
                frame,
                factory,
                &prototype,
                program,
            )?;
        }
        Ok(())
    }

    fn run_generic_team_scripts_for_prototype<F: GenericTeamScripts>(
        &self,
        controller: u32,
        frame: u32,
        factory: &F,
        prototype: &F::Prototype,
        program: &mut ReceivingScriptProgram<'_>,
    ) -> GameLogicResult<()> {
        // Open the instance list when this prototype is reached. An earlier
        // callback can admit an instance for a later prototype in this pass.
        for team in factory.teams(controller, prototype) {
            let mut mask = factory.attempt_mask(&team);
            if mask == 0 {
                continue;
            }
            if !factory.owns_team(prototype, &team) {
                continue;
            }
            let team_id = Some(factory.team_id(&team));
            let mut mutated_world = false;
            for slot in 0..MAX_GENERIC_SCRIPTS {
                if (mask & (1u32 << slot)) == 0 {
                    continue;
                }
                if mutated_world {
                    if !factory.owns_team(prototype, &team) {
                        break;
                    }
                    if !factory.should_attempt(&team, slot) {
                        continue;
                    }
                }
                let Some(name) = factory
                    .script_name(prototype, slot)
                    .filter(|name| !name.is_empty())
                else {
                    factory.disable_attempt(&team, slot);
                    continue;
                };
                let Some(mut script) = factory.take_runtime(prototype, slot, || {
                    self.sides().find_definition(name)
                })?
                else {
                    factory.disable_attempt(&team, slot);
                    continue;
                };
                mutated_world = true;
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
                            factory.prototype_name(prototype),
                            error,
                        );
                        continue;
                    }
                };
                let still_eligible = factory.should_attempt(&team, slot);
                if condition && still_eligible && factory.owns_team(prototype, &team) {
                    if script.is_one_shot() {
                        factory.disable_attempt(&team, slot);
                    }
                    if let Some(action) = script.get_action() {
                        program.execute_team_actions(action, team_id, frame)?;
                    }
                }
                // Refresh bitmask after a script ran in case an action re-enabled slots.
                mask = factory.attempt_mask(&team);
            }
        }
        Ok(())
    }
}
