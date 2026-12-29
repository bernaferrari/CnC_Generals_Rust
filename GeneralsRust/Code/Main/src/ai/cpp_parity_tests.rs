use super::*;

fn install_player_team_prototype(
    logic: &mut crate::game_logic::GameLogic,
    leftover_index: i32,
    team_name: &str,
    units: &[(i32, i32, &'static str)],
    priority: i32,
) {
    use std::sync::{Arc, RwLock};
    // Player::initFromDict copies the side script list into the receiving
    // world's ScriptEngine. Seeding the process compatibility engine cannot
    // satisfy this world's production-condition evaluation.
    let engine = gamelogic::scripting::engine::ScriptEngine::new_with_services(
        &logic.services.world_services,
    )
    .expect("receiving script engine");
    let mut or_c = generals_sim::scripting::program::OrCondition::new();
    or_c.set_first_and_condition(Some(Box::new(generals_sim::scripting::program::Condition::new(
        generals_sim::scripting::program::ConditionType::ConditionTrue,
    ))));
    let mut script = generals_sim::scripting::program::Script::new();
    script.set_name("AlwaysBuild".into());
    script.condition = Some(Box::new(or_c));
    let mut list = generals_sim::scripting::program::ScriptList::new();
    list.append_script(Box::new(script));
    engine
        .set_script_list_for_player(leftover_index as usize, Some(Box::new(list)))
        .expect("install AlwaysBuild on receiving side");
    logic.install_owned_script_engine(engine);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut proto = generals_sim::team::TeamPrototype::new(team_name.into());
        proto.set_production_priority(priority);
        proto.set_production_condition("AlwaysBuild".into());
        proto.set_max_instances(8);
        for (i, (min_u, max_u, thing)) in units.iter().enumerate() {
            proto.set_units_info(
                i,
                generals_sim::team::CreateUnitsInfo {
                    min_units: *min_u,
                    max_units: *max_u,
                    unit_thing_name: thing.to_string(),
                },
            );
        }
        tf.init_team_owned(
            team_name.into(),
            "FixtureOwner".into(),
            false,
            None,
            Some(leftover_index as u32),
        );
        tf.replace_team_prototype(proto);
        assert!(tf.find_team_prototype(team_name).is_some());
    }
}

fn ai_for_world(
    logic: &crate::game_logic::GameLogic,
    player_id: u32,
    team: Team,
    difficulty: AIDifficulty,
) -> AIPlayer {
    AIPlayer::new_with_team_factory(player_id, team, difficulty, logic.team_factory.clone())
}

/// Seed the actual factory and roster a delivered work order would have
/// populated. Readiness itself only consults these live identities.
fn install_ready_roster(world: &mut GameLogic, player: u32, node: &mut AITeamQueue) {
    let mut factory = world.team_factory.lock().unwrap();
    if factory.find_team_prototype(&node.name).is_none() {
        factory.init_team_owned(node.name.clone().into(), "FixtureOwner".into(), false, None, Some(player)).unwrap();
    }
    let mut prototype = (*factory.find_team_prototype(&node.name).unwrap()).clone();
    prototype.set_execute_actions_on_create(node.execute_actions);
    factory.replace_team_prototype(prototype);
    let team = factory.create_inactive_team_with_owned_effects(&node.name).unwrap().0;
    drop(factory);
    let mut team = team.write().unwrap();
    node.team_id = Some(team.get_id());
    for member in node.work_orders.iter().flat_map(|order| &order.observed_unit_ids) {
        team.add_member(member.0);
        let unit = world.host_object_mut(*member).unwrap();
        unit.identity.team_instance_id = node.team_id;
        unit.identity.team_instance_name = node.name.clone();
    }
}

fn clear_player_team_prototypes(world: &GameLogic) {
    world.with_own_services(|| {
        let __arc_bind = gamelogic::player::player_list();
        if let Ok(mut list) = __arc_bind.write() {
            list.clear();
        }
    });
}

fn admit_receiving_computer_class(world: &mut GameLogic, player_id: u32, skirmish: bool) {
    use game_engine::common::{dict::Dict, well_known_keys::*};
    world.with_own_services_mut(|world| {
        let faction = match world.get_player(player_id).unwrap().team {
            Team::China => "FactionChina",
            Team::GLA => "FactionGLA",
            _ => "FactionAmerica",
        };
        let name = format!("OwnedPlayer{player_id}");
        world
            .get_player_mut(player_id)
            .unwrap()
            .map_side
            .map_player_name = name.clone();
        world.prepare_native_command_mode(if skirmish {
            GameMode::Skirmish
        } else {
            GameMode::SinglePlayer
        });
        let mut row = Dict::new();
        row.set_ascii_string(
            key_player_name(),
            if skirmish {
                "TemplateSource".to_string()
            } else {
                name
            },
        );
        row.set_ascii_string(key_player_faction(), faction);
        row.set_bool(key_player_is_human(), false);
        let catalog = [
            (faction.to_string(), "ExactSide".to_string()),
            ("FactionCivilian".to_string(), "Civilian".to_string()),
        ]
        .into_iter()
        .collect();
        world.sync_legacy_sides_list_from_dicts_with_controller_catalog(
            &[row],
            &[],
            &[],
            &[],
            &catalog,
            None,
        );
    });
}

mod attacks_and_targeting;
mod base_and_building;
mod economy_and_supply;
mod factory_delivery;
mod queue_lifecycle;
mod recruitment;
mod safety;
mod superweapons_and_specials;
mod team_building;
