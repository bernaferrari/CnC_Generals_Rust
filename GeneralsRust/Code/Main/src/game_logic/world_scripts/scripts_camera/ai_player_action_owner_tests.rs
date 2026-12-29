use super::*;

#[test]
fn authored_ai_repair_resolves_the_receiving_scripts_enemy() {
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::object::BodyDamageType;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList, THIS_PLAYER_ENEMY,
    };

    let prepare = |enemy| {
        let mut world = GameLogic::new();
        world.rules.match_rules.game_mode = GameMode::Skirmish;
        for (id, team, name) in [
            (1, Team::USA, "Caller"),
            (2, Team::China, "East"),
            (3, Team::GLA, "West"),
        ] {
            world.add_player(Player::new(id, team, name, false).with_script_identity(name));
            world
                .behavior.ai_manager
                .add_ai_player(id, team, AIDifficulty::Medium);
        }
        world.get_player_mut(1).unwrap().map_side.is_skirmish_ai = true;
        let caller = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
        caller.enemy_player_id = Some(enemy);
        caller.frame_to_check_enemy = 30;

        let mut template = ThingTemplate::new("RepairTarget");
        template.add_kind_of(KindOf::Structure).set_health(100.0);
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object_for_player("RepairTarget", enemy, Vec3::ZERO)
            .unwrap();
        let target = world.host_object_mut(id).unwrap();
        target.identity.name = "DamagedStructure".into();
        target.active_body_ledger.health.current = 20.0;
        target.active_body_ledger.body_damage_state = BodyDamageType::ReallyDamaged;
        world.initialize_receiving_named_cache_for_fixture();
        (world, id)
    };
    let script_engine = || {
        let mut action = ScriptAction::new(ScriptActionType::PlayerRepairNamedStructure);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Side,
                THIS_PLAYER_ENEMY.into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Unit,
                "DamagedStructure".into(),
            ))
            .unwrap();
        let mut branch = OrCondition::new();
        branch
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.is_one_shot = true;
        script.condition = Some(Box::new(branch));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = ScriptEngine::new_in_published_world().unwrap();
        engine
            .set_script_list_for_player(1, Some(Box::new(list)))
            .unwrap();
        engine
    };

    let queued_repairs = |world: &GameLogic, player| {
        world.behavior.ai_manager.ai_players[&player]
            .capture_queue_persist()
            .structures_to_repair
    };

    let (mut first, first_id) = prepare(2);
    let (mut second, second_id) = prepare(3);
    assert_eq!(first_id, second_id);
    let first_engine = script_engine();
    let second_engine = script_engine();
    first
        .update_local_script_engine_with_owner(&first_engine)
        .unwrap();
    assert_eq!(queued_repairs(&first, 2), vec![first_id.0]);
    assert!(queued_repairs(&first, 1).is_empty());
    assert!(queued_repairs(&first, 3).is_empty());
    assert!(
        [1, 2, 3]
            .into_iter()
            .all(|player| queued_repairs(&second, player).is_empty())
    );

    second
        .update_local_script_engine_with_owner(&second_engine)
        .unwrap();
    assert_eq!(queued_repairs(&second, 3), vec![second_id.0]);
    assert!(queued_repairs(&second, 1).is_empty());
    assert!(queued_repairs(&second, 2).is_empty());
    assert_eq!(queued_repairs(&first, 2), vec![first_id.0]);
}
