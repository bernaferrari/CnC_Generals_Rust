//! Behavior suite extracted from `superweapons_and_plans`.
use super::*;

mod attack_orders;
mod can_make_unit;
mod carbomb_and_neutron;
mod delivery_and_sneak_attack;
mod production_and_queue_timing;
mod script_actions;

// Exercise the receiving script interpreter and TeamFactory, rather than a
// process-local request queue or an object name that only resembles a roster.
pub(super) fn execute_owned_fixture_action(
    world: &mut GameLogic,
    kind: generals_sim::scripting::program::ScriptActionType,
    parameters: Vec<generals_sim::scripting::program::Parameter>,
) {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Script, ScriptAction, ScriptList,
    };
    let mut action = ScriptAction::new(kind);
    for parameter in parameters {
        action.add_parameter(parameter).unwrap();
    }
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "OwnedTeamAction".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    world
        .update_local_script_engine_with_owner(&engine)
        .unwrap();
}

fn register_owned_fixture_team(world: &mut GameLogic, name: &str, members: &[ObjectId]) {
    let team = {
        let mut factory = world.team_factory.lock().unwrap();
        factory
            .init_team_owned(name.into(), "TestPlayer".into(), false, None, Some(0))
            .unwrap();
        factory.create_team(name).unwrap()
    };
    for id in members {
        world.host_object_mut(*id).unwrap().identity.team_instance_name = name.into();
        team.write().unwrap().add_member(id.0);
    }
    team.write().unwrap().set_active();
}

include!("authored_anthrax_flight.rs");
