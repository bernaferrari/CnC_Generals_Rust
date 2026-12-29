use super::*;
use generals_sim::scripting::interpreter::ScriptInterpreter;
use generals_sim::scripting::world::TeamPolicyChange;
use generals_sim::{GameLogicError, GameLogicResult};

impl GameLogic {
    pub(super) fn apply_owned_script_team_policy(
        &mut self,
        name: &str,
        change: TeamPolicyChange<'_>,
        interpreter: &ScriptInterpreter,
    ) -> GameLogicResult<()> {
        let Some((id, members)) = self.resolve_owned_script_team(
            name,
            interpreter.calling_team(),
            interpreter.condition_team(),
        )?
        else {
            return Ok(());
        };
        let mut factory = self.team_factory.lock().map_err(threading)?;
        let Some(team) = factory.instances().find_by_id(id) else {
            return Ok(());
        };

        match change {
            TeamPolicyChange::Recruitable(recruitable) => {
                drop(factory);
                team.write()
                    .map_err(threading)?
                    .set_recruitable(recruitable);
            }
            TeamPolicyChange::ProductionPriority { success } => {
                let name = team.read().map_err(threading)?.get_name().to_string();
                if success {
                    factory.increase_team_prototype_priority_for_success(&name);
                } else {
                    factory.decrease_team_prototype_priority_for_failure(&name);
                }
            }
            TeamPolicyChange::AttackPriority(set) => {
                let info = interpreter.attack_priorities().get(set).cloned();
                let set = info.as_ref().map_or("", |info| info.get_name());
                let prototype_name = team.read().map_err(threading)?.get_name().to_string();
                let mut siblings = Vec::new();
                if !set.is_empty()
                    && let Some(prototype) = factory.find_team_prototype(&prototype_name)
                    && prototype.get_attack_priority_name().as_str() != set
                {
                    for instance in factory.instances().snapshot_for_prototype(&prototype_name) {
                        let instance = instance.read().map_err(threading)?;
                        if instance.get_id() != id {
                            siblings.extend_from_slice(instance.get_members());
                        }
                    }
                    factory.set_team_prototype_attack_priority_name(&prototype_name, set);
                }
                drop(factory);

                let mut priorities = interpreter.attack_priorities_mut();
                // ScriptActions.cpp:1234–1244 changes the prototype used by
                // future joins. Existing sibling members retain their own AI
                // priority across the post-command import and save/load.
                for object in siblings {
                    if priorities.assigned_set(object).is_none()
                        && let Some(member) = self.host_object(ObjectId(object))
                        && member.has_ai_update_interface()
                    {
                        priorities.assign_effective(
                            object,
                            member.orders.attack_priority_set.as_deref().unwrap_or_default(),
                        );
                    }
                }
                for object in members {
                    let member = ObjectId(object);
                    if self
                        .host_object(member)
                        .is_some_and(|unit| unit.has_ai_update_interface())
                    {
                        priorities.assign_effective(object, set);
                        self.set_unit_attack_priority_set(member, (!set.is_empty()).then_some(set));
                    }
                }
                drop(priorities);
                if let Some(info) = info.filter(|row| !row.get_name().is_empty()) {
                    self.publish_attack_priority(info);
                }
            }
        }
        Ok(())
    }
}

fn threading(error: impl std::fmt::Display) -> GameLogicError {
    GameLogicError::Threading(error.to_string())
}
