//! Bind the simulation's Team phases to the legacy team data.

use super::*;

impl Team {
    /// Team.cpp::updateState dispatches OnCreate after activation. Until then
    /// the team's members can be idle even though their first order is due.
    pub fn has_pending_create_script(&self) -> bool {
        self.is_active()
            && self.is_created()
            && !matches!(self.script_on_create.as_str(), "" | "<none>")
    }

    pub fn needs_enemy_sighting_observation(&self, step: &TeamStateStep) -> bool {
        self.script_state.needs_enemy_sighting_observation(step)
    }

    /// Step the original update and return an owned name for synchronous dispatch
    /// after the world driver releases its team and factory guards.
    pub fn advance_owned_state(
        &mut self,
        step: &mut TeamStateStep,
        observation: TeamStateObservation,
    ) -> Option<String> {
        let hooks = TeamScriptHooks {
            on_create: self.script_on_create.as_str(),
            on_enemy_sighted: self.script_on_enemy_sighted.as_str(),
            on_all_clear: self.script_on_all_clear.as_str(),
            on_destroyed: self.script_on_destroyed.as_str(),
            on_idle: self.script_on_idle.as_str(),
        };
        self.script_state
            .advance(step, observation, hooks)
            .map(str::to_owned)
    }
}
