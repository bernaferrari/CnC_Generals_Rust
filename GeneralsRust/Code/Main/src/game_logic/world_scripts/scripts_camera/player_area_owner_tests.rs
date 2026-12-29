//! CPP420/513/2088: canonical players/objects with the owned polygon.
use super::named_command_test_support::{named_infantry, world, world_with};
use super::*;
use generals_sim::scripting::program::{Condition, ConditionType, Parameter, ParameterType};
fn area(world: &mut GameLogic) {
    area_named(world, "OwnerTriangle");
}

fn area_named(world: &mut GameLogic, name: &str) {
    world
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[game_engine::polygon_trigger::PolygonTrigger::new(
            501,
            name.into(),
            vec![
                glam::IVec3::new(0, 0, 0),
                glam::IVec3::new(20, 0, 0),
                glam::IVec3::new(0, 20, 0),
            ],
        )]);
}

fn run_team_set_state_action(world: &mut GameLogic, team: &str, state: &str) {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::program::{
        OrCondition, Script, ScriptAction, ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;

    let mut action = ScriptAction::new(ScriptActionType::TeamSetState);
    action
        .add_parameter(Parameter::with_string(ParameterType::Team, team.into()))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::TeamState,
            state.into(),
        ))
        .unwrap();
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "SetOwnedTeamState".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    engine
        .update_with_driver(
            generals_sim::scripting::context::ScriptContext::at_frame(world.timing.frame),
            &mut HostScriptExecutionDriver::with_interpreter(world, &engine),
        )
        .unwrap();
}

fn team_state_condition(kind: ConditionType, team: &str, state: &str) -> Condition {
    let mut condition = Condition::new(kind);
    condition
        .add_parameter(Parameter::with_string(ParameterType::Team, team.into()))
        .unwrap();
    condition
        .add_parameter(Parameter::with_string(
            ParameterType::TeamState,
            state.into(),
        ))
        .unwrap();
    condition
}

fn player_area_condition(kind: ConditionType, side: &str) -> Condition {
    let mut condition = Condition::new(kind);
    condition
        .add_parameter(Parameter::with_string(ParameterType::Side, side.into()))
        .unwrap();
    condition
        .add_parameter(Parameter::with_string(
            ParameterType::TriggerArea,
            "OwnerTriangle".into(),
        ))
        .unwrap();
    condition
}

#[test]
fn outside_area_distinguishes_an_absent_player_from_an_absent_trigger() {
    let (mut owner, unit, _) = world();
    let (mut peer, ..) = world();
    area(&mut owner);
    owner.set_fixture_object_position(unit, Vec3::new(18.0, 0.0, 18.0));
    let condition = player_area_condition(
        ConditionType::SkirmishPlayerIsOutsideArea,
        "UnknownAreaPlayer",
    );
    assert!(!owner.owned_script_condition_for_test(condition.clone()));
    assert!(!peer.owned_script_condition_for_test(condition));
    let present = player_area_condition(ConditionType::SkirmishPlayerIsOutsideArea, "NamedOwner");
    assert!(owner.owned_script_condition_for_test(present.clone()));
    assert!(!peer.owned_script_condition_for_test(present));
}

#[test]
fn polygon_conditions_use_authored_names_and_exact_type_membership() {
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::scripting::program::{OrCondition, Script, THIS_PLAYER};

    let (mut world, unit, _) = world();
    area_named(&mut world, THIS_PLAYER);
    world.set_fixture_object_position(unit, Vec3::new(2.0, 0.0, 2.0));
    let engine = ScriptEngine::new_with_services(&world.services.world_services).unwrap();
    for (template, count) in [("OwnedNamedInfantry", 1), ("ownednamedinfantry", 0)] {
        let mut branch = OrCondition::new();
        branch.set_first_and_condition(Some(Box::new(condition(
            ConditionType::PlayerHasComparisonUnitTypeInTriggerArea,
            2,
            count,
            template,
            THIS_PLAYER,
        ))));
        let mut script = Script::new();
        script.condition = Some(Box::new(branch));
        assert!(world.evaluate_owned_script_conditions(world.script_execution_for(&engine), &mut script, Some("NamedOwner")));
    }
}

#[test]
fn player_area_assesses_the_enemy_only_after_finding_the_trigger() {
    use game_engine::common::game_common::Relationship;
    use generals_sim::scripting::program::{OrCondition, Script, THIS_PLAYER_ENEMY};

    let (mut owner, _, target) = world();
    owner.rules.match_rules.game_mode = GameMode::Skirmish;
    owner.timing.frame = 149;
    let player = owner.get_player_mut(1).unwrap();
    player.is_human = false;
    player.map_side.is_skirmish_ai = true;
    player.set_map_relationship(2, Relationship::Enemies);
    owner
        .behavior.ai_manager
        .add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Medium);
    owner.set_fixture_object_position(target, Vec3::new(2.0, 0.0, 2.0));

    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(player_area_condition(
        ConditionType::SkirmishPlayerHasUnitsInArea,
        THIS_PLAYER_ENEMY,
    ))));
    let mut script = Script::new();
    script.condition = Some(Box::new(branch));
    let evaluate = |owner: &mut GameLogic, script: &mut Script| {
        owner
            .with_owned_script_engine(|engine, world| {
                world.evaluate_owned_script_conditions(world.script_execution_for(engine), script, Some("NamedOwner"))
            })
            .unwrap()
    };

    assert!(!evaluate(&mut owner, &mut script));
    assert_eq!(owner.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 0);

    let mut outside = OrCondition::new();
    outside.set_first_and_condition(Some(Box::new(player_area_condition(
        ConditionType::SkirmishPlayerIsOutsideArea,
        THIS_PLAYER_ENEMY,
    ))));
    let mut outside_script = Script::new();
    outside_script.condition = Some(Box::new(outside));
    assert!(!evaluate(&mut owner, &mut outside_script));
    assert_eq!(owner.behavior.ai_manager.ai_players[&1].enemy_player_id, Some(2));
    assert_eq!(owner.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 299);

    area(&mut owner);
    assert!(evaluate(&mut owner, &mut script));
    assert_eq!(owner.behavior.ai_manager.ai_players[&1].enemy_player_id, Some(2));
    assert_eq!(owner.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 299);
}

#[test]
fn team_inside_area_condition_reads_the_receiving_same_id_objects() {
    use super::condition_cursor_control_tests::admit;

    let (mut owner, id, _) = world();
    let (mut peer, peer_id, _) = world();
    assert_eq!(id, peer_id);
    area(&mut owner);
    area(&mut peer);
    admit(&owner, "AreaTeam", 81, Some(id));
    admit(&peer, "AreaTeam", 81, Some(peer_id));
    owner.set_fixture_object_position(id, Vec3::new(2.0, 0.0, 2.0));
    peer.set_fixture_object_position(peer_id, Vec3::new(18.0, 0.0, 18.0));
    // Production `evaluate_and_execute_scripts_with_effects` projects these
    // receiving object positions into each owner's trigger slots before the
    // early ScriptEngine condition walk.
    owner.inject_host_script_query_snapshot();
    peer.inject_host_script_query_snapshot();

    let condition = |kind, team: &str| {
        let mut condition = Condition::new(kind);
        condition
            .add_parameter(Parameter::with_string(ParameterType::Team, team.into()))
            .unwrap();
        condition
            .add_parameter(Parameter::with_string(
                ParameterType::TriggerArea,
                "OwnerTriangle".into(),
            ))
            .unwrap();
        condition
            .add_parameter(Parameter::with_int(ParameterType::SurfacesAllowed, 1))
            .unwrap();
        condition
    };

    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::TeamInsideAreaPartially,
        "AreaTeam"
    )));
    let member = owner.host_object(id).unwrap();
    assert!(member.has_ai_update_interface());
    let authored_surfaces = member.motion.locomotor.locomotor_surfaces;
    assert_ne!(authored_surfaces, 0);
    owner.host_object_mut(id).unwrap().motion.locomotor.locomotor_surfaces = 0;
    assert!(
        !owner.owned_script_condition_for_test(condition(
            ConditionType::TeamInsideAreaPartially,
            "AreaTeam"
        )),
        "an AI member's valid-surfaces mask of zero matches no requested surface"
    );
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::TeamOutsideAreaEntirely,
        "AreaTeam"
    )));
    let mut air_only = condition(ConditionType::TeamInsideAreaPartially, "AreaTeam");
    air_only.parameters[2].as_mut().unwrap().int_value =
        gamelogic::scripting::ScriptSurfacesAllowed::AIR.bits() as i32;
    owner.host_object_mut(id).unwrap().motion.locomotor.locomotor_surfaces = gamelogic::locomotor::SURFACE_WATER;
    assert!(!owner.owned_script_condition_for_test(air_only.clone()));
    owner.host_object_mut(id).unwrap().motion.locomotor.locomotor_surfaces = gamelogic::locomotor::SURFACE_AIR;
    assert!(owner.owned_script_condition_for_test(air_only));
    owner.host_object_mut(id).unwrap().motion.locomotor.locomotor_surfaces = authored_surfaces;
    owner.host_object_mut(id).unwrap().status.effectively_dead = true;
    assert!(
        !owner.owned_script_condition_for_test(condition(
            ConditionType::TeamInsideAreaPartially,
            "AreaTeam"
        )),
        "C++ Team area walks skip effectively-dead members"
    );
    assert!(
        !owner.owned_script_condition_for_test(condition(
            ConditionType::TeamInsideAreaEntirely,
            "AreaTeam"
        )),
        "a dead-only roster also fails C++ Team::hasAnyObjects"
    );
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::TeamOutsideAreaEntirely,
        "AreaTeam"
    )));
    owner.host_object_mut(id).unwrap().status.effectively_dead = false;
    assert!(
        !peer.owned_script_condition_for_test(condition(
            ConditionType::TeamInsideAreaPartially,
            "AreaTeam"
        )),
        "same numeric object and team IDs in a peer cannot borrow the owner's position"
    );
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::TeamInsideAreaEntirely,
        "AreaTeam"
    )));
    assert!(!peer.owned_script_condition_for_test(condition(
        ConditionType::TeamInsideAreaEntirely,
        "AreaTeam"
    )));
    assert!(!owner.owned_script_condition_for_test(condition(
        ConditionType::TeamOutsideAreaEntirely,
        "AreaTeam"
    )));
    assert!(peer.owned_script_condition_for_test(condition(
        ConditionType::TeamOutsideAreaEntirely,
        "AreaTeam"
    )));
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::TeamOutsideAreaEntirely,
        "MissingTeam"
    )));
}

#[test]
fn enemy_perimeter_condition_acquires_only_the_receiving_worlds_enemy() {
    use glam::IVec3 as ICoord3D;
    use game_engine::common::game_common::Relationship;
    use game_engine::polygon_trigger::PolygonTrigger;
    use generals_sim::scripting::program::{OrCondition, Script};

    fn fixture(outside: bool) -> (GameLogic, ObjectId) {
        let (mut world, unit, _) = world();
        let owner = world.get_player_mut(1).unwrap();
        owner.map_side.is_skirmish_ai = true;
        owner.set_map_relationship(2, Relationship::Enemies);
        world.behavior.ai_manager.add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Medium);
        let enemy_start = if outside { 5 } else { 1 };
        world.get_player_mut(2).unwrap().start_position = enemy_start;
        let low = if outside { 200 } else { 0 };
        let high = low + 100;
        world.host_trigger_world.lock().unwrap().set_trigger_areas(&[
            PolygonTrigger::new(
                1,
                format!("OuterPerimeter{}", enemy_start + 1).into(),
                vec![
                    ICoord3D::new(low, low, 0),
                    ICoord3D::new(high, low, 0),
                    ICoord3D::new(high, high, 0),
                    ICoord3D::new(low, high, 0),
                ],
            ),
        ]);
        (world, unit)
    }

    fn inside_enemy_perimeter(world: &mut GameLogic, unit: &str) -> bool {
        let mut condition = Condition::new(ConditionType::NamedInsideArea);
        condition.add_parameter(Parameter::with_string(ParameterType::Unit, unit.into())).unwrap();
        condition.add_parameter(Parameter::with_string(
            ParameterType::TriggerArea, "[Skirmish]EnemyOuterPerimeter".into(),
        )).unwrap();
        let mut branch = OrCondition::new();
        branch.set_first_and_condition(Some(Box::new(condition)));
        let mut script = Script::new();
        script.condition = Some(Box::new(branch));
        world.with_owned_script_engine(|engine, world| {
            world.evaluate_owned_script_conditions(world.script_execution_for(engine), &mut script, Some("NamedOwner"))
        }).unwrap()
    }

    let (mut first, unit) = fixture(false);
    let (mut peer, peer_unit) = fixture(true);
    assert_eq!(unit, peer_unit);
    first.timing.frame = 149;
    assert!(!inside_enemy_perimeter(&mut first, "MissingUnit"));
    assert_eq!(first.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 0);
    assert!(inside_enemy_perimeter(&mut first, "NamedUnit"));
    assert_eq!(first.behavior.ai_manager.ai_players[&1].enemy_player_id, Some(2));
    assert_eq!(first.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 299);
    assert_eq!(peer.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 0);
    peer.timing.frame = 50;
    assert!(!inside_enemy_perimeter(&mut peer, "NamedUnit"));
    assert_eq!(peer.behavior.ai_manager.ai_players[&1].enemy_player_id, Some(2));
    assert_eq!(peer.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 200);
    assert_eq!(first.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 299);
}

#[test]
fn team_set_state_action_and_conditions_share_the_receiving_team_owner() {
    use super::condition_cursor_control_tests::admit;

    let (mut owner, unit, _) = world();
    let (mut peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    admit(&owner, "ActionTeam", 82, Some(unit));
    admit(&peer, "ActionTeam", 82, Some(peer_unit));

    run_team_set_state_action(&mut owner, "ActionTeam", "OwnerState");
    assert!(owner.owned_script_condition_for_test(team_state_condition(
        ConditionType::TeamStateIs,
        "ActionTeam",
        "OwnerState"
    )));
    assert!(!peer.owned_script_condition_for_test(team_state_condition(
        ConditionType::TeamStateIs,
        "ActionTeam",
        "OwnerState"
    )));
    assert!(owner.owned_script_condition_for_test(team_state_condition(
        ConditionType::TeamStateIsNot,
        "ActionTeam",
        "PeerState"
    )));

    run_team_set_state_action(&mut peer, "ActionTeam", "PeerState");
    assert!(peer.owned_script_condition_for_test(team_state_condition(
        ConditionType::TeamStateIs,
        "ActionTeam",
        "PeerState"
    )));
    assert!(!owner.owned_script_condition_for_test(team_state_condition(
        ConditionType::TeamStateIs,
        "ActionTeam",
        "PeerState"
    )));
}

#[test]
fn team_state_condition_compares_the_literal_authored_value() {
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::scripting::program::{OrCondition, Script, THIS_PLAYER};

    let (mut world, unit, _) = world();
    super::condition_cursor_control_tests::admit(&world, "LiteralStateTeam", 95, Some(unit));
    let factory = world.team_factory.lock().unwrap();
    let team = factory.instances().snapshot_for_prototype("LiteralStateTeam").remove(0);
    drop(factory);
    team.write().unwrap().set_state(THIS_PLAYER.into());

    let engine = ScriptEngine::new_with_services(&world.services.world_services).unwrap();
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(team_state_condition(
        ConditionType::TeamStateIs,
        "LiteralStateTeam",
        THIS_PLAYER,
    ))));
    let mut script = Script::new();
    script.condition = Some(Box::new(branch));
    assert!(world.evaluate_owned_script_conditions(world.script_execution_for(&engine), &mut script, Some("NamedOwner")));
}

fn condition(
    kind: ConditionType,
    comparison: i32,
    count: i32,
    selected: &str,
    region: &str,
) -> Condition {
    let mut condition = Condition::new(kind);
    condition
        .add_parameter(Parameter::with_string(
            ParameterType::Side,
            "NamedOwner".into(),
        ))
        .unwrap();
    condition
        .add_parameter(Parameter::with_int(ParameterType::Comparison, comparison))
        .unwrap();
    condition
        .add_parameter(Parameter::with_int(ParameterType::Int, count))
        .unwrap();
    if kind == ConditionType::PlayerHasComparisonUnitKindInTriggerArea {
        let index = generals_sim::kind_of::classic::ALL_KIND_OF
            .iter()
            .position(|kind| *kind == generals_sim::kind_of::classic::KindOf::Infantry)
            .unwrap();
        condition
            .add_parameter(Parameter::with_int(
                ParameterType::KindOfParam,
                index as i32,
            ))
            .unwrap();
    } else if kind != ConditionType::SkirmishValueInArea {
        condition
            .add_parameter(Parameter::with_string(
                ParameterType::ObjectType,
                selected.into(),
            ))
            .unwrap();
    }
    condition
        .add_parameter(Parameter::with_string(
            ParameterType::TriggerArea,
            region.into(),
        ))
        .unwrap();
    condition
}
#[test]
fn actual_owned_area_counts_respect_polygon_owner_zero_and_same_id_peer() {
    let (mut owner, id, foreign) = world();
    let (mut peer, peer_id, _) = world();
    assert_eq!(id, peer_id);
    area(&mut owner);
    area(&mut peer);
    owner.set_fixture_object_position(id, Vec3::new(2.0, 0.0, 2.0));
    owner.set_fixture_object_position(foreign, Vec3::new(2.0, 0.0, 2.0));
    peer.set_fixture_object_position(peer_id, Vec3::new(18.0, 0.0, 18.0)); // AABB inside, polygon outside
    let kind = ConditionType::PlayerHasComparisonUnitTypeInTriggerArea;
    assert!(owner.owned_script_condition_for_test(condition(
        kind,
        2,
        1,
        "OwnedNamedInfantry",
        "OwnerTriangle"
    )));
    assert!(!owner.owned_script_condition_for_test(condition(
        kind,
        2,
        0,
        "OwnedNamedInfantry",
        "OwnerTriangle"
    )));
    assert!(peer.owned_script_condition_for_test(condition(
        kind,
        2,
        0,
        "OwnedNamedInfantry",
        "OwnerTriangle"
    )));
    assert!(!owner.owned_script_condition_for_test(condition(
        kind,
        2,
        0,
        "OwnedNamedInfantry",
        "MissingArea"
    )));
    assert!(owner.owned_script_condition_for_test(condition(
        kind,
        2,
        0,
        "OtherTemplate",
        "OwnerTriangle"
    )));
}
#[test]
fn actual_area_type_counts_dead_crates_but_kind_and_value_exclude_dead_inert() {
    let (mut owner, id, _) = world();
    area(&mut owner);
    let (object, fixture_partition_object) = owner.host_object_and_partition_mut(id).unwrap();
    object.set_position_with_partition_owner(
        Vec3::new(2.0, 0.0, 2.0),
        0,
        &mut Default::default(),
        fixture_partition_object,
    );
    object
        .template_mut()
        .add_kind_of(KindOf::Crate)
        .add_kind_of(KindOf::Inert);
    object.status.effectively_dead = true;
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::PlayerHasComparisonUnitTypeInTriggerArea,
        2,
        1,
        "OwnedNamedInfantry",
        "OwnerTriangle"
    )));
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::PlayerHasComparisonUnitKindInTriggerArea,
        2,
        0,
        "INFANTRY",
        "OwnerTriangle"
    )));
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::SkirmishValueInArea,
        2,
        0,
        "",
        "OwnerTriangle"
    )));
    owner.host_object_mut(id).unwrap().status.effectively_dead = false;
    owner
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .kind_of
        .remove(&KindOf::Inert);
    owner
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .construction.build_cost
        .supplies = 731;
    assert!(owner.owned_script_condition_for_test(condition(
        ConditionType::SkirmishValueInArea,
        2,
        731,
        "",
        "OwnerTriangle"
    )));
}

fn strings(kind: ConditionType, params: &[(ParameterType, &str)]) -> Condition {
    let mut condition = Condition::new(kind);
    for (kind, value) in params {
        condition
            .add_parameter(Parameter::with_string(*kind, (*value).into()))
            .unwrap();
    }
    condition
}

fn run_team_waypoint_trigger(world: &mut GameLogic, team: &str, path: &str) -> bool {
    run_condition_trigger(
        world,
        strings(
            ConditionType::TeamReachedWaypointsEnd,
            &[
                (ParameterType::Team, team),
                (ParameterType::WaypointPath, path),
            ],
        ),
    )
}

fn run_condition_trigger(world: &mut GameLogic, condition: Condition) -> bool {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::program::{
        OrCondition, Script, ScriptAction, ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;

    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(condition)));
    let mut action = ScriptAction::new(ScriptActionType::SetCounter);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "WaypointObserved".into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .unwrap();
    let mut script = Script::new();
    script.script_name = "ObserveOwnedTeamWaypoint".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_counter("WaypointObserved", 0).unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    engine
        .update_with_driver(
            generals_sim::scripting::context::ScriptContext::at_frame(world.timing.frame),
            &mut HostScriptExecutionDriver::with_interpreter(world, &engine),
        )
        .unwrap();
    engine.get_counter("WaypointObserved").unwrap().value == 1
}

#[test]
fn discovery_and_waypoint_conditions_read_actual_owned_state_with_colliding_ids() {
    use super::condition_cursor_control_tests::admit;
    use generals_sim::object::ObjectShroudStatus;
    let (mut owner, unit, victim) = world();
    let (mut peer, peer_unit, peer_victim) = world();
    assert_eq!((unit, victim), (peer_unit, peer_victim));
    for logic in [&owner, &peer] {
        admit(logic, "FinishedTeam", 91, Some(unit));
    }
    owner
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .set_host_object_shroud_status(1, victim.0, ObjectShroudStatus::PartialClear);
    peer.services.world_services
        .shroud()
        .lock()
        .unwrap()
        .set_host_object_shroud_status(1, peer_victim.0, ObjectShroudStatus::Fogged);
    let discovered = || {
        strings(
            ConditionType::SkirmishPlayerHasDiscoveredPlayer,
            &[
                (ParameterType::Side, "NamedVictim"),
                (ParameterType::Side, "NamedOwner"),
            ],
        )
    };
    assert!(owner.owned_script_condition_for_test(discovered()));
    assert!(!peer.owned_script_condition_for_test(discovered()));
    owner
        .host_object_mut(unit)
        .unwrap()
        .motion.navigation.pending_waypoint_labels
        .push("ActualPath".into());
    let finished = || {
        strings(
            ConditionType::TeamReachedWaypointsEnd,
            &[
                (ParameterType::Team, "FinishedTeam"),
                (ParameterType::WaypointPath, "ActualPath"),
            ],
        )
    };
    assert!(!owner.owned_script_condition_for_test(finished()));
    owner
        .host_object_mut(unit)
        .unwrap()
        .commit_completed_waypoint_labels();
    assert!(owner.owned_script_condition_for_test(finished()));
    assert!(!peer.owned_script_condition_for_test(finished()));
    owner
        .host_object_mut(unit)
        .unwrap()
        .template_mut()
        .set_authored_ai_update_interface(Some(false));
    assert!(!owner.owned_script_condition_for_test(finished()));
}

#[test]
fn authored_team_waypoint_trigger_uses_the_receiving_world_for_colliding_ids() {
    let (mut owner, unit, _) = world();
    let (mut peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    for logic in [&owner, &peer] {
        super::condition_cursor_control_tests::admit(logic, "FinishedTeam", 91, Some(unit));
    }

    owner
        .host_object_mut(unit)
        .unwrap()
        .motion.navigation.pending_waypoint_labels
        .push("OwnerOnlyPath".into());
    owner
        .host_object_mut(unit)
        .unwrap()
        .commit_completed_waypoint_labels();
    peer.host_object_mut(peer_unit)
        .unwrap()
        .motion.navigation.pending_waypoint_labels
        .push("PeerOnlyPath".into());
    peer.host_object_mut(peer_unit)
        .unwrap()
        .commit_completed_waypoint_labels();

    assert!(run_team_waypoint_trigger(
        &mut owner,
        "FinishedTeam",
        "OwnerOnlyPath"
    ));
    assert!(!run_team_waypoint_trigger(
        &mut peer,
        "FinishedTeam",
        "OwnerOnlyPath"
    ));
    assert!(run_team_waypoint_trigger(
        &mut peer,
        "FinishedTeam",
        "PeerOnlyPath"
    ));
    assert!(!run_team_waypoint_trigger(
        &mut owner,
        "FinishedTeam",
        "PeerOnlyPath"
    ));
}

#[test]
fn authored_team_state_conditions_use_the_receiving_team_instance() {
    let (mut owner, unit, _) = world();
    let (mut peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    for logic in [&owner, &peer] {
        super::condition_cursor_control_tests::admit(logic, "StatefulTeam", 92, Some(unit));
    }
    for (logic, state) in [(&owner, "OwnerState"), (&peer, "PeerState")] {
        let factory = logic.team_factory.lock().unwrap();
        factory
            .instances()
            .snapshot_for_prototype("StatefulTeam")
            .first()
            .unwrap()
            .write()
            .unwrap()
            .set_state(state.into());
    }

    let is_state = |state: &str| {
        strings(
            ConditionType::TeamStateIs,
            &[
                (ParameterType::Team, "StatefulTeam"),
                (ParameterType::TeamState, state),
            ],
        )
    };
    let is_not_state = |state: &str| {
        strings(
            ConditionType::TeamStateIsNot,
            &[
                (ParameterType::Team, "StatefulTeam"),
                (ParameterType::TeamState, state),
            ],
        )
    };
    assert!(run_condition_trigger(&mut owner, is_state("OwnerState")));
    assert!(!run_condition_trigger(&mut peer, is_state("OwnerState")));
    assert!(run_condition_trigger(&mut peer, is_state("PeerState")));
    assert!(!run_condition_trigger(&mut owner, is_state("PeerState")));
    assert!(run_condition_trigger(&mut owner, is_not_state("PeerState")));
    assert!(!run_condition_trigger(&mut peer, is_not_state("PeerState")));
    let missing_team = strings(
        ConditionType::TeamStateIsNot,
        &[
            (ParameterType::Team, "MissingTeam"),
            (ParameterType::TeamState, "OwnerState"),
        ],
    );
    assert!(!run_condition_trigger(&mut owner, missing_team));
}
#[test]
fn skirmish_counts_use_actual_owner_and_neutral_identity() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::driver::ScriptExecutionDriver;
    use generals_sim::scripting::world::{ScriptOwnerQuery, ScriptSkirmishCensus};
    let (mut owner, unit, victim) = world();
    let (mut peer, _, _) = world();
    owner.host_object_mut(unit).unwrap().status.private_captured = true;
    owner.host_object_mut(unit).unwrap().status.effectively_dead = true; // C++ has no dead filter.
    owner
        .host_object_mut(unit)
        .unwrap()
        .template_mut()
        .transport.contain_module
        .kind = ContainModuleKind::Garrison;
    owner.host_object_mut(unit).unwrap().transit.occupants.push(victim);
    owner.add_player(Player::new(3, Team::Neutral, "OwnedNeutral", false));
    peer.add_player(Player::new(3, Team::Neutral, "OwnedNeutral", false));
    let peer_neutral = peer
        .create_object("OwnedNamedInfantry", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let neutral = owner
        .create_object("OwnedNamedInfantry", Team::Neutral, Vec3::ZERO)
        .unwrap();
    // Neutral map objects are canonically admitted without an explicit player
    // ID; their Neutral team belongs to this session's neutral player.
    assert_eq!(owner.host_object(neutral).unwrap().owner_player_id, None);
    assert_eq!(neutral, peer_neutral);
    owner
        .host_object_mut(neutral)
        .unwrap()
        .status
        .disabled_unmanned = true;
    owner
        .host_object_mut(victim)
        .unwrap()
        .status
        .disabled_unmanned = true; // wrong owner is excluded.
    let driver = HostScriptExecutionDriver::new(&mut owner);
    assert_eq!(
        driver.skirmish_census(ScriptSkirmishCensus::Captured(1)),
        ScriptOwnerQuery::Present(1)
    );
    assert_eq!(
        driver.skirmish_census(ScriptSkirmishCensus::Garrisoned(1)),
        ScriptOwnerQuery::Present(1)
    );
    assert_eq!(
        driver.skirmish_census(ScriptSkirmishCensus::NeutralUnmanned),
        ScriptOwnerQuery::Present(1)
    );
    assert_eq!(
        HostScriptExecutionDriver::new(&mut peer).skirmish_census(ScriptSkirmishCensus::Captured(1)),
        ScriptOwnerQuery::Present(0)
    );
    assert_eq!(
        HostScriptExecutionDriver::new(&mut peer).skirmish_census(ScriptSkirmishCensus::NeutralUnmanned),
        ScriptOwnerQuery::Present(0)
    );
}
#[test]
fn skirmish_discovery_uses_both_cached_sides_and_receiving_visibility() {
    use generals_sim::object::ObjectShroudStatus;

    let (mut owner, unit, _) = world();
    let (mut peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    owner.services.world_services.shroud().lock().unwrap()
        .set_host_object_shroud_status(2, unit.0, ObjectShroudStatus::PartialClear);
    peer.services.world_services.shroud().lock().unwrap()
        .set_host_object_shroud_status(2, unit.0, ObjectShroudStatus::Shrouded);

    let mut condition = strings(
        ConditionType::SkirmishPlayerHasDiscoveredPlayer,
        &[(ParameterType::Side, "FormerOwner"), (ParameterType::Side, "FormerViewer")],
    );
    condition.parameters[0].as_mut().unwrap().int_value = 1 << 1;
    condition.parameters[1].as_mut().unwrap().int_value = 1 << 2;
    assert!(owner.owned_script_condition_for_test(condition.clone()));
    assert!(!peer.owned_script_condition_for_test(condition));
}

#[test]
fn script_economy_conditions_read_the_receiving_players_power_and_science_points() {
    let (mut owner, _, _) = world();
    let (mut peer, _, _) = world();
    for (world, power, points) in [(&mut owner, 8, 3), (&mut peer, 2, 1)] {
        let player = world.roster.players.get_mut(&1).unwrap();
        player.power_produced = power;
        player.power_consumed = 4;
        player.science_purchase_points = points;
    }

    for (kind, comparison, threshold) in [
        (ConditionType::PlayerPowerComparePercent, Some(3), 150),
        (ConditionType::PlayerExcessPowerCompareValue, Some(4), 0),
        (ConditionType::PlayerHasSciencepurchasepoints, None, 2),
    ] {
        let mut condition = Condition::new(kind);
        let mut side = Parameter::with_string(ParameterType::Side, "FormerOwner".into());
        side.int_value = 1 << 1;
        condition.add_parameter(side).unwrap();
        if let Some(comparison) = comparison {
            condition.add_parameter(Parameter::with_int(ParameterType::Comparison, comparison)).unwrap();
        }
        condition.add_parameter(Parameter::with_int(ParameterType::Int, threshold)).unwrap();
        assert!(owner.owned_script_condition_for_test(condition.clone()), "{kind:?}");
        assert!(!peer.owned_script_condition_for_test(condition), "{kind:?}");
    }
}

#[test]
fn special_power_readiness_uses_owned_module_and_timer() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use crate::command_system::SpecialPowerType;
    use generals_sim::scripting::driver::ScriptExecutionDriver;
    use generals_sim::scripting::world::ScriptOwnerQuery;
    // SpecialPower.ini loads at startup; only the owner's content authors
    // the power and the unit whose OCLSpecialPower module names it.
    const POWER: &str = "SpecialPowerSpySatellite";
    let (mut owner, _, _) = world_with(
        &[named_infantry("OwnerSpyUnit").module(format!(
            "Behavior = OCLSpecialPower ModuleTag_Spy\n SpecialPowerTemplate = {POWER}\nEnd"
        ))],
        &[],
        &format!("SpecialPower {POWER}\n Enum = SPECIAL_SPY_SATELLITE\n ReloadTime = 60000\n PublicTimer = Yes\nEnd\n"),
    );
    let unit = owner
        .create_object_for_player("OwnerSpyUnit", 1, Vec3::new(60.0, 0.0, 60.0))
        .unwrap();
    let (mut peer, _, _) = world();
    owner
        .host_object_mut(unit)
        .unwrap()
        .set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, 2.0);
    let driver = HostScriptExecutionDriver::new(&mut owner);
    assert_eq!(driver.skirmish_special_power_exists(POWER), ScriptOwnerQuery::Present(true));
    assert!(matches!(
        driver.skirmish_special_power_readiness(1, POWER),
        ScriptOwnerQuery::Present(generals_sim::scripting::world::ScriptSpecialPowerReadiness::NotReady {
            earliest_ready_frame: Some(60),
        })
    ));
    owner
        .host_object_mut(unit)
        .unwrap()
        .set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, 0.0);
    let power = || {
        strings(
            ConditionType::SkirmishSpecialPowerReady,
            &[
                (ParameterType::Side, "NamedOwner"),
                (ParameterType::SpecialPower, POWER),
            ],
        )
    };
    assert!(owner.owned_script_condition_for_test(power()));
    assert!(!peer.owned_script_condition_for_test(power()));
    owner
        .host_object_mut(unit)
        .unwrap()
        .status
        .under_construction = true;
    assert!(!owner.owned_script_condition_for_test(power()));
}
