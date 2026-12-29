//! Actual ScriptActions effects against distinct driving owners with colliding IDs.
use super::named_command_test_support::{execute, world, world_with};
use crate::fixture_content::FixtureObject;

/// A structure whose authored StructureToppleUpdate creates the topple Die
/// interface (C++ creates it only for an authored module row).
fn toppling_structure(name: &str) -> FixtureObject {
    FixtureObject::new(name)
        .kind_of("STRUCTURE")
        .health(100.0)
        .module("Behavior = StructureToppleUpdate ModuleTag_Topple\nEnd")
}
use super::*;
use generals_sim::scripting::program::{
    Parameter, ParameterType, ScriptAction, ScriptActionType, THIS_TEAM,
};
use gamelogic::scripting::engine::ScriptEngine;

fn roster(owner: &GameLogic, name: &str, unit: ObjectId, player: u32) -> u32 {
    // GameLogic::new leaves ambient WorldServices clear; TeamFactory player
    // bind needs the owning bag published for the call.
    let services = owner.services.world_services.clone();
    gamelogic::system::engine_stores::with_world_services(&services, || {
        let mut factory = owner.team_factory.lock().unwrap();
        factory
            .init_team(name.into(), "NamedOwner".into(), false, None)
            .unwrap();
        let team = factory.create_team(name).unwrap();
        let mut team = team.write().unwrap();
        let _ = team.set_controlling_player_id_for_owned_members(Some(player));
        team.add_member(unit.0);
        team.get_id()
    })
}

#[test]
fn team_attack_team_keeps_group_and_locomotor_and_uses_owned_victim_roster() {
    let (mut owner, unit, target) = world();
    let (peer, peer_unit, peer_target) = world();
    assert_eq!((unit, target), (peer_unit, peer_target));
    roster(&owner, "Attackers", unit, 1);
    roster(&owner, "Victims", target, 2);
    roster(&peer, "Attackers", peer_unit, 1);
    roster(&peer, "Victims", peer_unit, 1);
    assert_eq!(
        execute(
            &mut owner,
            &[(ScriptActionType::TeamAttackTeam, "Attackers", "Victims")]
        ),
        1
    );
    let object = owner.host_object(unit).unwrap();
    assert_eq!(object.targeting.target, Some(target));
    assert_eq!(object.motion.navigation.formation_id, 19);
    assert_eq!(
        object.motion.locomotor.cur_locomotor_set.as_deref(),
        Some("SET_PANIC")
    );
    assert_eq!(object.armament.firing.max_shots_to_fire, -1);
    assert_eq!(
        object.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(peer.host_object(peer_unit).unwrap().targeting.target, None);
}

#[test]
fn team_stop_forms_a_group_on_the_calling_team() {
    let (mut owner, unit, target) = world();
    let (peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    let team = roster(&owner, "OwnedStop", unit, 1);
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::NamedAttackNamed,
                "NamedUnit",
                "NamedTarget"
            )]
        ),
        1
    );
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(target));

    let mut action = ScriptAction::new(ScriptActionType::TeamStop);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            THIS_TEAM.into(),
        ))
        .unwrap();
    let engine = ScriptEngine::new_in_published_world().unwrap();
    let frame = generals_sim::scripting::context::ScriptContext::at_frame(owner.timing.frame);
    engine
        .friend_execute_action_with_driver_checked(
            &action,
            Some(team),
            frame,
            &mut super::script_execution_driver::HostScriptExecutionDriver::with_interpreter(
                &mut owner, &engine,
            ),
        )
        .unwrap();

    assert_eq!(
        owner.ai_group_members_of(unit),
        Some(vec![unit]),
        "TEAM_STOP must form an AI group on the calling team's members"
    );
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, None);
    assert_eq!(peer.ai_group_id_of(peer_unit), None);
}

#[test]
fn team_guard_supply_center_hands_the_calling_roster_to_its_controller() {
    let (mut owner, unit, opponent) = world_with(
        &[FixtureObject::new("OwnedGuardWarehouse")
            .kind_of("STRUCTURE IMMOBILE SUPPLY_SOURCE")
            .health(100.0)
            .module("Behavior = SupplyWarehouseDockUpdate Dock\nStartingBoxes = 4\nEnd")],
        &[],
        "",
    );
    owner
        .behavior.ai_manager
        .add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Medium);
    let team = roster(&owner, "OwnedSupplyGuard", unit, 1);
    let engine = ScriptEngine::new_in_published_world().unwrap();
    let execute = |owner: &mut GameLogic, min_supplies| {
        let mut action = ScriptAction::new(ScriptActionType::TeamGuardSupplyCenter);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Team,
                THIS_TEAM.into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, min_supplies))
            .unwrap();
        let context = generals_sim::scripting::context::ScriptContext::at_frame(owner.timing.frame);
        engine
            .friend_execute_action_with_driver_checked(
                &action,
                Some(team),
                context,
                &mut super::script_execution_driver::HostScriptExecutionDriver::with_interpreter(
                    owner, &engine,
                ),
            )
            .unwrap();
    };
    execute(&mut owner, 0);
    assert_eq!(owner.ai_group_id_of(unit), None);
    owner
        .create_object_for_player("OwnedGuardWarehouse", 1, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    // AIPlayer::findSupplyCenter retries with half the minimum cash.
    execute(&mut owner, i32::MAX);
    assert_eq!(owner.ai_group_members_of(unit), Some(vec![unit]));
    assert_eq!(owner.ai_group_id_of(opponent), None);
    assert_eq!(
        owner.host_object(unit).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
}

#[test]
fn team_attack_area_creates_owned_group_and_uses_the_calling_players_polygon() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::context::ScriptContext;

    let (mut owner, unit, target) = world();
    let (peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    owner.roster.players.get_mut(&1).unwrap().start_position = 2;
    let team = roster(&owner, "AreaAttackers", unit, 1);
    let engine = ScriptEngine::new_in_published_world().unwrap();
    let execute = |world: &mut GameLogic, area: &str| {
        let mut action = ScriptAction::new(ScriptActionType::TeamAttackArea);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Team,
                THIS_TEAM.into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_string(
                ParameterType::TriggerArea,
                area.into(),
            ))
            .unwrap();
        let context = ScriptContext::at_frame(world.timing.frame);
        let mut driver = HostScriptExecutionDriver::with_interpreter(world, &engine);
        engine
            .friend_execute_action_with_driver_checked(&action, Some(team), context, &mut driver)
            .unwrap();
    };

    execute(&mut owner, "MissingArea");
    let group = owner
        .ai_group_id_of(unit)
        .expect("team attack-area must form its AI group before checking the polygon");
    assert_eq!(owner.ai_group_members_of(unit).unwrap(), [unit]);
    let actor = owner.host_object(unit).unwrap();
    assert_eq!(actor.targeting.target, None);
    assert_eq!(actor.orders.attack_priority_set, None);

    owner
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[game_engine::polygon_trigger::PolygonTrigger::new(
            8471,
            "InnerPerimeter3".into(),
            vec![
                glam::IVec3::new(60, 60, 0),
                glam::IVec3::new(90, 60, 0),
                glam::IVec3::new(90, 90, 0),
                glam::IVec3::new(60, 90, 0),
            ],
        )]);
    owner.host_object_mut(unit).unwrap().status.disabled.held = true;
    execute(&mut owner, "[Skirmish]MyInnerPerimeter");
    let actor = owner.host_object(unit).unwrap();
    assert_eq!(actor.targeting.target, None);
    assert_eq!(actor.orders.attack_priority_set, None);
    owner.host_object_mut(unit).unwrap().status.disabled.held = false;

    execute(&mut owner, "[Skirmish]MyInnerPerimeter");
    assert_ne!(owner.ai_group_id_of(unit), Some(group));
    assert_eq!(owner.ai_group_members_of(unit).unwrap(), [unit]);
    let actor = owner.host_object(unit).unwrap();
    assert_eq!(actor.targeting.target, Some(target));
    assert_eq!(actor.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_PANIC"));
    assert_eq!(
        actor.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(peer.ai_group_id_of(peer_unit), None);
    assert_eq!(peer.host_object(peer_unit).unwrap().targeting.target, None);
}

#[test]
fn named_waypoint_orders_read_owned_map_preserve_formation_and_use_script_source() {
    let (mut owner, unit, _) = world();
    let (peer, peer_unit, _) = world();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 9101,
            name: "OwnedWaypoint".into(),
            location: glam::Vec3::new(80.0, 90.0, 0.0),
            path_label1: "OwnedPath".into(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    owner
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);
    owner
        .host_object_mut(unit)
        .unwrap()
        .stamp_pending_waypoint_labels(["OldPath".to_owned()]);
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::MoveNamedUnitTo,
                "NamedUnit",
                "OwnedWaypoint"
            )]
        ),
        1
    );
    let object = owner.host_object(unit).unwrap();
    assert_eq!(object.motion.navigation.formation_id, 19);
    assert_eq!(
        object.motion.locomotor.cur_locomotor_set.as_deref(),
        Some("SET_NORMAL")
    );
    assert_eq!(
        object.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        object.motion.navigation.requested_destination,
        Some(Vec3::new(80.0, 0.0, 90.0))
    );
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::NamedFollowWaypoints,
                "NamedUnit",
                "OwnedPath"
            )]
        ),
        1
    );
    assert_eq!(
        owner.host_object(unit).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(peer.host_object(peer_unit).unwrap().motion.navigation.formation_id, 19);
    assert_eq!(
        peer.host_object(peer_unit).unwrap().motion.navigation.requested_destination,
        None
    );
}

#[test]
fn team_move_uses_the_receiving_world_for_colliding_object_ids() {
    let (mut owner, unit, _) = world();
    let (peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    roster(&owner, "MoveTeam", unit, 1);
    roster(&peer, "MoveTeam", peer_unit, 1);

    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 9201,
            name: "MoveOwnerWaypoint".into(),
            location: glam::Vec3::new(180.0, 210.0, 0.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    owner
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::MoveTeamTo,
                "MoveTeam",
                "MoveOwnerWaypoint"
            )]
        ),
        1
    );
    assert_eq!(
        owner.host_object(unit).unwrap().motion.navigation.requested_destination,
        Some(Vec3::new(180.0, 0.0, 210.0))
    );
    assert_eq!(
        peer.host_object(peer_unit).unwrap().motion.navigation.requested_destination,
        None
    );
}

#[test]
fn team_move_this_team_uses_calling_team_identity() {
    let (mut owner, calling_unit, _) = world();
    let condition_unit = owner
        .create_object_for_player("OwnedNamedInfantry", 2, Vec3::new(110.0, 0.0, 110.0))
        .unwrap();
    let services = owner.services.world_services.clone();
    let (calling_id, condition_id) = gamelogic::system::engine_stores::with_world_services(
        &services,
        || {
            let mut factory = owner.team_factory.lock().unwrap();
            factory
                .init_team("SameNameMoveTeam".into(), "NamedOwner".into(), false, None)
                .unwrap();
            let calling = factory.create_inactive_team("SameNameMoveTeam").unwrap();
            calling.write().unwrap().add_member(calling_unit.0);
            let calling_id = calling.read().unwrap().get_id();
            let condition = factory.create_inactive_team("SameNameMoveTeam").unwrap();
            condition.write().unwrap().add_member(condition_unit.0);
            let condition_id = condition.read().unwrap().get_id();
            drop(factory);
            (calling_id, condition_id)
        },
    );

    let mut map = game_engine::map_data::MapData::new();
    map.waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 9202,
            name: "ContextMoveWaypoint".into(),
            location: glam::Vec3::new(210.0, 230.0, 0.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    owner
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    let mut action = ScriptAction::new(ScriptActionType::MoveTeamTo);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            THIS_TEAM.into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Waypoint,
            "ContextMoveWaypoint".into(),
        ))
        .unwrap();
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_external_eval_context(None, Some(condition_id));
    let services = owner.services.world_services.clone();
    gamelogic::system::engine_stores::with_world_services(&services, || {
        engine.friend_execute_action_with_driver(
            &action,
            Some(calling_id),
            generals_sim::scripting::context::ScriptContext::at_frame(owner.timing.frame),
            &mut super::script_execution_driver::HostScriptExecutionDriver::new(&mut owner),
        );
    });

    assert_eq!(
        owner
            .host_object(calling_unit)
            .unwrap()
            .motion.navigation.requested_destination,
        Some(Vec3::new(210.0, 0.0, 230.0))
    );
    assert_eq!(
        owner
            .host_object(condition_unit)
            .unwrap()
            .motion.navigation.requested_destination,
        None
    );
}

#[test]
fn team_move_this_team_prefers_calling_team_identity_over_condition_team() {
    let (mut owner, calling_unit, _) = world();
    let condition_unit = owner
        .create_object_for_player("OwnedNamedInfantry", 2, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let services = owner.services.world_services.clone();
    let (calling_id, condition_id) = gamelogic::system::engine_stores::with_world_services(
        &services,
        || {
            let mut factory = owner.team_factory.lock().unwrap();
            factory
                .init_team("SameNameMoveTeam".into(), "NamedOwner".into(), false, None)
                .unwrap();
            let calling = factory.create_inactive_team("SameNameMoveTeam").unwrap();
            calling.write().unwrap().add_member(calling_unit.0);
            let calling_id = calling.read().unwrap().get_id();
            let condition = factory.create_inactive_team("SameNameMoveTeam").unwrap();
            condition.write().unwrap().add_member(condition_unit.0);
            let condition_id = condition.read().unwrap().get_id();
            drop(factory);
            (calling_id, condition_id)
        },
    );

    let mut map = game_engine::map_data::MapData::new();
    map.waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 9202,
            name: "ContextMoveWaypoint".into(),
            location: glam::Vec3::new(210.0, 230.0, 0.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    owner
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    let mut action = ScriptAction::new(ScriptActionType::MoveTeamTo);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            THIS_TEAM.into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Waypoint,
            "ContextMoveWaypoint".into(),
        ))
        .unwrap();
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_external_eval_context(None, Some(condition_id));
    let services = owner.services.world_services.clone();
    gamelogic::system::engine_stores::with_world_services(&services, || {
        engine.friend_execute_action_with_driver(
            &action,
            Some(calling_id),
            generals_sim::scripting::context::ScriptContext::at_frame(owner.timing.frame),
            &mut super::script_execution_driver::HostScriptExecutionDriver::new(&mut owner),
        );
    });

    assert_eq!(
        owner
            .host_object(calling_unit)
            .unwrap()
            .motion.navigation.requested_destination,
        Some(Vec3::new(210.0, 0.0, 230.0))
    );
    assert_eq!(
        owner
            .host_object(condition_unit)
            .unwrap()
            .motion.navigation.requested_destination,
        None
    );
}

#[test]
fn team_transfer_updates_sibling_owner_views_and_preserves_selected_team_scope() {
    let (mut owner, unit, _) = world();
    let (peer, peer_unit, _) = world();
    let team_id = roster(&owner, "TransferTeam", unit, 1);
    assert_eq!(team_id, roster(&peer, "TransferTeam", peer_unit, 1));
    {
        let object = owner.host_object_mut(unit).unwrap();
        object.identity.team_instance_id = Some(team_id);
        object.identity.team_instance_name = "TransferTeam".into();
    }
    let sibling_unit = owner
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::new(135.0, 0.0, 145.0))
        .expect("create same-world sibling object");
    let sibling_team_id = {
        let mut factory = owner.team_factory.lock().unwrap();
        let sibling = factory
            .create_inactive_team("TransferTeam")
            .expect("create sibling Team instance");
        sibling.write().unwrap().add_member(sibling_unit.0);
        sibling.read().unwrap().get_id()
    };
    {
        let sibling = owner.host_object_mut(sibling_unit).unwrap();
        sibling.identity.team_instance_id = Some(sibling_team_id);
        sibling.identity.team_instance_name = "TransferTeam".into();
    }
    let selected_team_id = owner
        .team_factory
        .with_read_without_flushing(|factory| {
            factory
                .instances()
                .snapshot_for_prototype("TransferTeam")
                .first()
                .and_then(|team| team.read().ok().map(|team| team.get_id()))
        })
        .unwrap()
        .expect("factory has a selected TransferTeam instance");
    assert_eq!(selected_team_id, sibling_team_id);
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::TeamTransferToPlayer,
                "TransferTeam",
                "NamedVictim"
            )]
        ),
        1
    );
    assert_eq!(owner.host_object(unit).unwrap().owner_player_id, Some(2));
    assert_eq!(
        owner.host_object(sibling_unit).unwrap().owner_player_id,
        Some(2)
    );
    assert_eq!(owner.host_object(unit).unwrap().team, Team::China);
    assert_eq!(owner.host_object(sibling_unit).unwrap().team, Team::China);
    assert_eq!(owner.host_object(unit).unwrap().motion.navigation.formation_id, 19);
    let factory = owner.team_factory.lock().unwrap();
    let team = factory.instances().find_by_id(team_id).unwrap();
    assert_eq!(team.read().unwrap().get_controlling_player_id(), Some(2));
    assert_eq!(team.read().unwrap().get_members(), &[unit.0]);
    let sibling = factory.instances().find_by_id(sibling_team_id).unwrap();
    assert_eq!(sibling.read().unwrap().get_controlling_player_id(), Some(2));
    assert_eq!(sibling.read().unwrap().get_members(), &[sibling_unit.0]);
    assert_ne!(team_id, sibling_team_id);
    assert_eq!(
        peer.host_object(peer_unit).unwrap().owner_player_id,
        Some(1)
    );
}

#[test]
fn sell_everything_uses_owned_faction_structure_filter_and_real_sell_lifecycle() {
    let (mut owner, unit, _) = world_with(
        &[FixtureObject::new("OwnedSellFactory")
            .kind_of("STRUCTURE FS_WARFACTORY")
            .health(100.0)],
        &[],
        "",
    );
    let (peer, peer_unit, _) = world();
    let factory = owner
        .create_object_for_player("OwnedSellFactory", 1, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let foreign = owner
        .create_object_for_player("OwnedSellFactory", 2, Vec3::new(130.0, 0.0, 130.0))
        .unwrap();
    assert_eq!(
        execute(
            &mut owner,
            &[(ScriptActionType::PlayerSellEverything, "NamedOwner", "")]
        ),
        1
    );
    assert!(owner.host_object(factory).unwrap().status.sold);
    assert!(owner.host_object(factory).unwrap().status.unselectable);
    assert!(!owner.host_object(unit).unwrap().status.sold);
    assert!(!owner.host_object(foreign).unwrap().status.sold);
    assert!(!peer.host_object(peer_unit).unwrap().status.sold);
}

#[test]
fn command_button_hunt_validates_authored_button_then_arms_owned_real_update() {
    // Each world admits the authored button into its own catalog (C++ the
    // owning engine's TheControlBar), without publishing either world.
    const BUTTON: &str = "Command_OwnedRuntimeFireWeapon";
    let definition = format!("CommandButton {BUTTON}\n Command = FIRE_WEAPON\nEnd\n");
    let (mut owner, unit, _) = world_with(&[], &[], &definition);
    let (peer, peer_unit, _) = world_with(&[], &[], &definition);
    roster(&owner, "HuntTeam", unit, 1);
    roster(&peer, "HuntTeam", peer_unit, 1);
    // Only units authored with the hunt module take this order.
    crate::fixture_content::attach_fixture_behavior_module(
        owner.host_object_mut(unit).unwrap().template_mut(),
        "CommandButtonHuntUpdate",
    );
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::TeamHuntWithCommandButton,
                "HuntTeam",
                "MissingButton"
            )]
        ),
        1
    );
    assert!(
        owner
            .host_object(unit)
            .unwrap()
            .orders.command_button_hunt
            .is_none()
    );
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::TeamHuntWithCommandButton,
                "HuntTeam",
                BUTTON
            )]
        ),
        1
    );
    let hunt = owner
        .host_object(unit)
        .unwrap()
        .orders.command_button_hunt
        .as_ref()
        .unwrap();
    assert!(hunt.active);
    assert_eq!(hunt.button_name.as_str(), BUTTON);
    assert!(
        peer.host_object(peer_unit)
            .unwrap()
            .orders.command_button_hunt
            .is_none()
    );
}

#[test]
fn guard_object_rejects_missing_owner_target_and_preserves_group_and_locomotor() {
    let (mut owner, unit, target) = world();
    let (peer, peer_unit, _) = world();
    roster(&owner, "GuardTeam", unit, 1);
    roster(&peer, "GuardTeam", peer_unit, 1);
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::TeamGuardObject,
                "GuardTeam",
                "MissingTarget"
            )]
        ),
        1
    );
    assert_eq!(owner.host_object(unit).unwrap().active_guard_target(), None);
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::TeamGuardObject,
                "GuardTeam",
                "NamedTarget"
            )]
        ),
        1
    );
    let object = owner.host_object(unit).unwrap();
    assert_eq!(object.active_guard_target(), Some(target));
    assert_eq!(object.motion.navigation.formation_id, 19);
    assert_eq!(
        object.motion.locomotor.cur_locomotor_set.as_deref(),
        Some("SET_PANIC")
    );
    assert_eq!(
        object.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        peer.host_object(peer_unit).unwrap().active_guard_target(),
        None
    );
}

#[test]
fn team_damage_runs_immediate_owned_unresistable_health_and_negative_kill() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction};
    let (mut owner, unit, _) = world();
    let (peer, peer_unit, _) = world();
    roster(&owner, "DamageTeam", unit, 1);
    roster(&peer, "DamageTeam", peer_unit, 1);
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    for amount in [25.0, -1.0] {
        let mut action = ScriptAction::new(ScriptActionType::DamageMembersOfTeam);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Team,
                "DamageTeam".into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_real(ParameterType::Real, amount))
            .unwrap();
        let frame = owner.timing.frame;
        let mut driver = HostScriptExecutionDriver::with_interpreter(&mut owner, &engine);
        engine.friend_execute_action_with_driver(
            &action,
            None,
            generals_sim::scripting::context::ScriptContext::at_frame(frame),
            &mut driver,
        );
        if amount > 0.0 {
            assert_eq!(owner.host_object(unit).unwrap().active_body_ledger.health.current, 75.0);
        } else {
            assert!(!owner.host_object(unit).unwrap().is_alive());
        }
        assert_eq!(peer.host_object(peer_unit).unwrap().active_body_ledger.health.current, 100.0);
    }
}

#[test]
fn world_effects_deliver_to_the_driving_interpreter_hooks_before_next_action() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction};
    let (mut owner, _, _) = world();
    let (peer, _, _) = world();
    let mut engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    engine.set_action_handler(Some(Arc::new(
        crate::game_logic::mission_scripts::MissionScriptActionHandler::new(Arc::clone(
            &owner.scenario.scripting.mission_scripts,
        )),
    )));
    for kind in [
        ScriptActionType::MoviePlayFullscreen,
        ScriptActionType::RadarForceEnable,
        ScriptActionType::FreezeTime,
    ] {
        let mut action = ScriptAction::new(kind);
        if kind == ScriptActionType::MoviePlayFullscreen {
            action
                .add_parameter(Parameter::with_string(
                    ParameterType::Movie,
                    "OwnedMovie.bik".into(),
                ))
                .unwrap();
        }
        let frame = owner.timing.frame;
        engine.friend_execute_action_with_driver(
            &action,
            None,
            generals_sim::scripting::context::ScriptContext::at_frame(frame),
            &mut HostScriptExecutionDriver::with_interpreter(&mut owner, &engine),
        );
    }
    assert!(owner.radar_forced());
    assert!(!peer.radar_forced());
    assert!(owner.is_script_time_frozen());
    assert!(!peer.is_script_time_frozen());
    // after_action delivers the hook to the canonical host before proceeding.
    assert_eq!(owner.mission.cinematics.pending_movie.as_deref(), Some("OwnedMovie.bik"));
    assert!(peer.mission.cinematics.pending_movie.is_none());
    assert!(owner.scenario.scripting.mission_scripts.drain_movie_requests().is_empty());
    assert!(peer.scenario.scripting.mission_scripts.drain_movie_requests().is_empty());
}

#[test]
fn named_presentation_and_sequential_use_owned_identity_then_topple_consumes_owned_cache() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::program::{
        Parameter, ParameterType, Script, ScriptAction, ScriptList,
    };
    let (mut owner, unit, _) = world_with(&[toppling_structure("OwnedTopplingStructure")], &[], "");
    let (peer, peer_unit, _) = world();
    let building = owner
        .create_object_for_player("OwnedTopplingStructure", 1, Vec3::new(200.0, 0.0, 200.0))
        .unwrap();
    owner.host_object_mut(building).unwrap().identity.name = "OwnedFallingHall".into();
    assert!(owner.add_receiving_named_script_object(building));
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    let mut script = Script::new();
    script.script_name = "OwnedUnitSequence".into();
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    for kind in [
        ScriptActionType::NamedHideSpecialPowerDisplay,
        ScriptActionType::NamedShowSpecialPowerDisplay,
        ScriptActionType::UnitExecuteSequentialScript,
        ScriptActionType::UnitStopSequentialScript,
        ScriptActionType::NamedSetToppleDirection,
    ] {
        let mut action = ScriptAction::new(kind);
        let name = if kind == ScriptActionType::NamedSetToppleDirection {
            "OwnedFallingHall"
        } else {
            "NamedUnit"
        };
        action
            .add_parameter(Parameter::with_string(ParameterType::Unit, name.into()))
            .unwrap();
        if kind == ScriptActionType::UnitExecuteSequentialScript {
            action
                .add_parameter(Parameter::with_string(
                    ParameterType::Script,
                    "OwnedUnitSequence".into(),
                ))
                .unwrap();
        }
        if kind == ScriptActionType::NamedSetToppleDirection {
            action
                .add_parameter(Parameter::with_coord(
                    ParameterType::Coord3D,
                    generals_sim::scripting::program::Coord3D::new(0.0, 1.0, 0.0),
                ))
                .unwrap();
        }
        let frame = owner.timing.frame;
        engine.friend_execute_action_with_driver(
            &action,
            None,
            generals_sim::scripting::context::ScriptContext::at_frame(frame),
            &mut HostScriptExecutionDriver::with_interpreter(&mut owner, &engine),
        );
        match kind {
            ScriptActionType::NamedHideSpecialPowerDisplay => {
                assert!(owner.mission.script_hud.script_superweapon_hidden_objects.contains(&unit))
            }
            ScriptActionType::NamedShowSpecialPowerDisplay => {
                assert!(!owner.mission.script_hud.script_superweapon_hidden_objects.contains(&unit))
            }
            ScriptActionType::UnitExecuteSequentialScript => {
                assert!(engine.has_active_sequential_script_for_object(unit.0))
            }
            ScriptActionType::UnitStopSequentialScript => {
                assert!(!engine.has_active_sequential_script_for_object(unit.0))
            }
            ScriptActionType::NamedSetToppleDirection => assert!(
                owner
                    .host_object(building)
                    .unwrap()
                    .display.collapse.structure_topple_data
                    .is_none()
            ),
            _ => unreachable!(),
        }
    }
    assert_eq!(peer.host_object(peer_unit).unwrap().motion.navigation.formation_id, 19);
    assert!(!peer.mission.script_hud.script_superweapon_hidden_objects.contains(&peer_unit));
    owner.scenario.scripting.session_scripts = Some(Box::new(
        crate::game_logic::script_execution::SessionScripts::Legacy(engine),
    ));
    assert!(owner.try_begin_structure_topple_instead_of_destroy(building));
    let data = owner
        .host_object(building)
        .unwrap()
        .display.collapse.structure_topple_data
        .as_ref()
        .unwrap();
    assert!(data.dir_x.abs() < 0.05 && (data.dir_y - 1.0).abs() < 0.05);
}

#[test]
fn input_actions_and_victory_admit_only_the_driving_world() {
    let (mut owner, _, _) = world();
    let (peer, _, _) = world();
    assert!(owner.script_input_enabled());
    assert!(peer.script_input_enabled());
    assert_eq!(
        execute(&mut owner, &[(ScriptActionType::DisableInput, "", "")]),
        1
    );
    assert!(!owner.script_input_enabled());
    assert!(peer.script_input_enabled());
    assert_eq!(
        execute(&mut owner, &[(ScriptActionType::EnableInput, "", "")]),
        1
    );
    assert!(owner.script_input_enabled());
    assert_eq!(
        execute(&mut owner, &[(ScriptActionType::Victory, "", "")]),
        1
    );
    assert!(!owner.script_input_enabled());
    assert!(peer.script_input_enabled());
}

#[test]
fn borrowed_script_topple_override_reaches_immediate_named_and_negative_team_death() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction};
    for team_kill in [false, true] {
        let content = [toppling_structure("BorrowedScriptToppleBuilding")];
        let (mut owner, _, _) = world_with(&content, &[], "");
        let (mut peer, _, _) = world_with(&content, &[], "");
        let building = owner
            .create_object_for_player(
                "BorrowedScriptToppleBuilding",
                1,
                Vec3::new(200.0, 0.0, 200.0),
            )
            .unwrap();
        let foreign = peer
            .create_object_for_player(
                "BorrowedScriptToppleBuilding",
                1,
                Vec3::new(200.0, 0.0, 200.0),
            )
            .unwrap();
        assert_eq!(building, foreign);
        owner.host_object_mut(building).unwrap().identity.name = "BorrowedFallingHall".into();
        peer.host_object_mut(foreign).unwrap().identity.name = "BorrowedFallingHall".into();
        assert!(owner.add_receiving_named_script_object(building));
        assert!(peer.add_receiving_named_script_object(foreign));
        roster(&owner, "BorrowedKillTeam", building, 1);
        roster(&peer, "BorrowedKillTeam", foreign, 1);
        // Exercise the actual detached-interpreter phase, as a script walk does.
        let engine = owner.take_legacy_script_engine_for_test().unwrap();
        let foreign_engine = peer.scenario.scripting.session_scripts.take().unwrap();
        foreign_engine
            .interpreter()
            .set_topple_direction("BorrowedFallingHall", Some(glam::Vec3::new(-1.0, 0.0, 0.0)));
        peer.scenario.scripting.session_scripts = Some(foreign_engine);
        assert!(owner.scenario.scripting.session_scripts.is_none());
        let mut topple = ScriptAction::new(ScriptActionType::NamedSetToppleDirection);
        topple
            .add_parameter(Parameter::with_string(
                ParameterType::Unit,
                "BorrowedFallingHall".into(),
            ))
            .unwrap();
        topple
            .add_parameter(Parameter::with_coord(
                ParameterType::Coord3D,
                generals_sim::scripting::program::Coord3D::new(0.0, 1.0, 0.0),
            ))
            .unwrap();
        engine.friend_execute_action_with_driver(
            &topple,
            None,
            generals_sim::scripting::context::ScriptContext::at_frame(0),
            &mut HostScriptExecutionDriver::with_interpreter(&mut owner, &engine),
        );
        assert!(
            owner
                .host_object(building)
                .unwrap()
                .display.collapse.structure_topple_data
                .is_none()
        );
        let mut damage = ScriptAction::new(if team_kill {
            ScriptActionType::DamageMembersOfTeam
        } else {
            ScriptActionType::NamedDamage
        });
        damage
            .add_parameter(Parameter::with_string(
                ParameterType::Unit,
                if team_kill {
                    "BorrowedKillTeam"
                } else {
                    "BorrowedFallingHall"
                }
                .into(),
            ))
            .unwrap();
        damage
            .add_parameter(if team_kill {
                Parameter::with_real(ParameterType::Real, -1.0)
            } else {
                Parameter::with_int(ParameterType::Int, 100)
            })
            .unwrap();
        engine.friend_execute_action_with_driver(
            &damage,
            None,
            generals_sim::scripting::context::ScriptContext::at_frame(0),
            &mut HostScriptExecutionDriver::with_interpreter(&mut owner, &engine),
        );
        let object = owner.host_object(building).unwrap();
        assert!(object.status.death.started);
        let data = object.display.collapse.structure_topple_data.as_ref().unwrap();
        assert!(data.dir_x.abs() < 0.05 && (data.dir_y - 1.0).abs() < 0.05);
        assert_eq!(peer.host_object(foreign).unwrap().active_body_ledger.health.current, 100.0);
        assert!(
            peer.host_object(foreign)
                .unwrap()
                .display.collapse.structure_topple_data
                .is_none()
        );
    }
}

#[test]
fn team_move_admits_roster_order_before_waypoint_and_keeps_membership_when_missing() {
    // C++ ScriptActions::doMoveToWaypoint:
    // createGroup → getTeamAsAIGroup (roster order) → waypoint lookup → groupMove.
    // C++ Team::addMember prepends (Object.cpp:853); registration order must not
    // replace that roster walk.
    let (mut owner, first, _) = world();
    let team_id = roster(&owner, "RosterMoveTeam", first, 1);
    let second = owner
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    assert!(first.0 < second.0, "registration order is ascending ObjectId");
    {
        let factory = owner.team_factory.lock().unwrap();
        let team = factory.instances().find_by_id(team_id).expect("team");
        let mut team = team.write().unwrap();
        team.add_member(second.0);
        assert_eq!(
            team.get_members(),
            &[second.0, first.0],
            "C++ prepend roster must walk newest-first"
        );
    }

    // Missing waypoint: C++ still builds the AIGroup from the roster.
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::MoveTeamTo,
                "RosterMoveTeam",
                "NoSuchWaypoint"
            )]
        ),
        1
    );
    let group = owner
        .ai_group_id_of(second)
        .expect("newest roster member must join the script AIGroup before waypoint lookup");
    assert_eq!(owner.ai_group_id_of(first), Some(group));
    assert_eq!(
        owner.ai_group_members(group),
        vec![second, first],
        "AIGroup membership must keep Team roster order, not ObjectId registration order"
    );
    assert_eq!(owner.host_object(first).unwrap().motion.navigation.requested_destination, None);
    assert_eq!(owner.host_object(second).unwrap().motion.navigation.requested_destination, None);

    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 9301,
            name: "RosterWaypoint".into(),
            location: glam::Vec3::new(300.0, 300.0, 0.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    owner
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::MoveTeamTo,
                "RosterMoveTeam",
                "RosterWaypoint"
            )]
        ),
        1
    );
    let group = owner.ai_group_id_of(second).expect("group after move");
    assert_eq!(
        owner.ai_group_members(group),
        vec![second, first],
        "successful TeamMove must keep roster order through groupMoveToPosition"
    );
    // groupMoveToPosition packs offsets around the waypoint; both movers must
    // receive a destination near the authored point while keeping roster order.
    let second_dest = owner
        .host_object(second)
        .unwrap()
        .motion.navigation.requested_destination
        .expect("newest roster member moves");
    let first_dest = owner
        .host_object(first)
        .unwrap()
        .motion.navigation.requested_destination
        .expect("older roster member moves");
    for dest in [second_dest, first_dest] {
        assert!(
            (dest.x - 300.0).abs() < 80.0 && (dest.z - 300.0).abs() < 80.0,
            "script TeamMove destination {dest:?} must stay near waypoint (300,0,300)"
        );
    }
}

#[test]
fn two_worlds_taking_turns_on_one_thread_read_only_their_own_control_bar() {
    // C++ each engine's TheControlBar owns its CommandButtons. Two worlds on
    // one thread alternate; each answer comes from the asking world even while
    // the peer is the published world.
    const SHARED: &str = "Command_TurnTakingShared";
    const ONLY_A: &str = "Command_TurnTakingOnlyA";
    let (a, _, _) = world_with(
        &[],
        &[],
        &format!(
            "CommandButton {SHARED}\n Command = FIRE_WEAPON\nEnd\nCommandButton {ONLY_A}\n Command = STOP\nEnd\n"
        ),
    );
    let (b, _, _) = world_with(&[], &[], &format!("CommandButton {SHARED}\n Command = STOP\nEnd\n"));
    let a_bridge = a.control_bar_bridge().expect("a's bridge");
    let b_bridge = b.control_bar_bridge().expect("b's bridge");
    assert!(!std::sync::Arc::ptr_eq(&a_bridge, &b_bridge));

    for _turn in 0..3 {
        assert!(a.leftover_command_button_is_hunt_capable(SHARED));
        assert!(!b.leftover_command_button_is_hunt_capable(SHARED));
        assert!(a.skirmish_command_button_exists(ONLY_A));
        assert!(!b.skirmish_command_button_exists(ONLY_A));
        // The peer published on this thread does not redirect the asker.
        b.with_own_services(|| {
            assert!(a.leftover_command_button_is_hunt_capable(SHARED));
            assert!(a.skirmish_command_button_exists(ONLY_A));
        });
        a.with_own_services(|| {
            assert!(!b.leftover_command_button_is_hunt_capable(SHARED));
            assert!(!b.skirmish_command_button_exists(ONLY_A));
        });
    }
    // The bridges are the ones each world built, not rebuilt by the turns.
    assert!(std::sync::Arc::ptr_eq(&a_bridge, &a.control_bar_bridge().unwrap()));
    assert!(std::sync::Arc::ptr_eq(&b_bridge, &b.control_bar_bridge().unwrap()));
}

fn check_button_on_calling_roster(kind: ScriptActionType) {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use crate::game_logic::AIState;
    use game_engine::common::game_common::Relationship;

    const BUTTON: &str = "FixtureCallingTeamStop";
    const COMMAND_SET: &str = "FixtureCallingTeamSet";
    let fixture = || {
        let actions = format!(
            "CommandButton {BUTTON}\n Command = STOP\nEnd\nCommandSet {COMMAND_SET}\n 1 = {BUTTON}\nEnd\n"
        );
        let (mut world, actor, enemy) = world_with(&[], &[], &actions);
        world
            .get_player_mut(1)
            .unwrap()
            .set_map_relationship(2, Relationship::Enemies);
        let sibling = world
            .create_object_for_player("OwnedNamedInfantry", 1, Vec3::new(85.0, 0.0, 85.0))
            .unwrap();
        let services = world.services.world_services.clone();
        let (calling, condition) =
            gamelogic::system::engine_stores::with_world_services(&services, || {
                let mut factory = world.team_factory.lock().unwrap();
                factory
                    .init_team_owned(
                        "ButtonRoster".into(),
                        "NamedOwner".into(),
                        false,
                        None,
                        Some(1),
                    )
                    .unwrap();
                let calling = factory.create_inactive_team("ButtonRoster").unwrap();
                let condition = factory.create_inactive_team("ButtonRoster").unwrap();
                let mut calling = calling.write().unwrap();
                let mut condition = condition.write().unwrap();
                calling.add_member(actor.0);
                condition.add_member(sibling.0);
                calling.set_active();
                condition.set_active();
                (calling.get_id(), condition.get_id())
            });
        for id in [actor, sibling] {
            let object = world.host_object_mut(id).unwrap();
            object.set_command_set_override(Some(COMMAND_SET.into()));
            object.identity.team_instance_name = "ButtonRoster".into();
            assert!(world.unit_command_move_to(id, Vec3::new(310.0, 0.0, 310.0)));
            assert_ne!(world.host_object(id).unwrap().ai_state(), AIState::Idle);
        }
        (world, actor, sibling, enemy, calling, condition)
    };
    let (mut owner, actor, sibling, enemy, calling, condition) = fixture();
    let (peer, peer_actor, peer_sibling, peer_enemy, peer_calling, peer_condition) = fixture();
    assert_eq!(
        (actor, sibling, enemy, calling, condition),
        (
            peer_actor,
            peer_sibling,
            peer_enemy,
            peer_calling,
            peer_condition
        )
    );

    let mut action = ScriptAction::new(kind);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            THIS_TEAM.into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::CommandButton,
            BUTTON.into(),
        ))
        .unwrap();
    if kind == ScriptActionType::SkirmishPerformCommandbuttonOnMostValuableObject {
        action
            .add_parameter(Parameter::with_real(ParameterType::Real, 150.0))
            .unwrap();
    }
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_external_eval_context(None, Some(condition));
    let services = owner.services.world_services.clone();
    gamelogic::system::engine_stores::with_world_services(&services, || {
        engine.friend_execute_action_with_driver_checked(
            &action,
            Some(calling),
            generals_sim::scripting::context::ScriptContext::at_frame(owner.timing.frame),
            &mut HostScriptExecutionDriver::with_interpreter(&mut owner, &engine),
        )
    })
    .unwrap();

    assert_eq!(
        owner.host_object(actor).unwrap().ai_state(),
        AIState::Idle,
        "the authored button must execute on its calling Team"
    );
    assert_ne!(
        owner.host_object(sibling).unwrap().ai_state(),
        AIState::Idle
    );
    assert_ne!(
        peer.host_object(peer_actor).unwrap().ai_state(),
        AIState::Idle
    );
    assert_ne!(
        peer.host_object(peer_sibling).unwrap().ai_state(),
        AIState::Idle
    );
}

#[test]
fn team_command_button_runs_on_its_exact_calling_roster() {
    check_button_on_calling_roster(ScriptActionType::TeamUseCommandbuttonAbility);
}

#[test]
fn skirmish_most_valuable_button_runs_on_its_exact_calling_roster() {
    check_button_on_calling_roster(
        ScriptActionType::SkirmishPerformCommandbuttonOnMostValuableObject,
    );
}

#[test]
fn scripted_paradrop_uses_the_authored_button_during_recharge() {
    use game_engine::map_data::{MapData, MapWaypoint};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Paradrops", false));
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut world,
        &[
            FixtureObject::new("AmericaInfantryRanger").kind_of("INFANTRY"),
            FixtureObject::new("AmericaJetCargoPlane").kind_of("AIRCRAFT VEHICLE"),
            FixtureObject::new("AmericaParachute").kind_of("PARACHUTE"),
            FixtureObject::new("OwnedParadropCenter")
            .kind_of("STRUCTURE COMMANDCENTER")
            .health(1000.0)
            .field("CommandSet = OwnedParadropSet")
            .module(
                "Behavior = OCLSpecialPower ModuleTag_Paradrop\n\
                 SpecialPowerTemplate = SuperweaponParadropAmerica\n\
                 OCL = SUPERWEAPON_Paradrop1\n\
                 CreateLocation = CREATE_AT_EDGE_NEAR_SOURCE\nEnd",
            ),
        ],
        &[],
        "SpecialPower SuperweaponParadropAmerica\n\
         Enum = SPECIAL_PARADROP_AMERICA\n\
         ReloadTime = 240000\n\
         SharedSyncedTimer = Yes\nEnd\n\
         CommandButton Command_Paradrop\n\
         Command = SPECIAL_POWER\n\
         SpecialPower = SuperweaponParadropAmerica\n\
         Options = NEED_SPECIAL_POWER_SCIENCE NEED_TARGET_POS\nEnd\n\
         CommandSet OwnedParadropSet\n6 = Command_Paradrop\nEnd\n",
    );
    let center = world
        .create_object_for_player("OwnedParadropCenter", 1, Vec3::new(30.0, 0.0, 30.0))
        .unwrap();
    world.host_object_mut(center).unwrap().identity.name = "Paradroppers".into();
    world.initialize_receiving_named_cache_for_fixture();
    assert_eq!(
        world.host_object_id_by_script_name("Paradroppers"),
        Some(center)
    );
    let mut map = MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 4096];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.waypoints.push(MapWaypoint {
        id: 1,
        name: "Drop Here".into(),
        location: Vec3::new(100.0, 140.0, 0.0),
        path_label1: String::new(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    let mut action = ScriptAction::new(ScriptActionType::NamedUseCommandbuttonAbilityAtWaypoint);
    for (kind, name) in [
        (ParameterType::Unit, "Paradroppers"),
        (ParameterType::CommandbuttonAbility, "Command_Paradrop"),
        (ParameterType::Waypoint, "Drop Here"),
    ] {
        action
            .add_parameter(Parameter::with_string(kind, name.into()))
            .unwrap();
    }
    let engine = ScriptEngine::new_in_published_world().unwrap();
    let issue = |world: &mut GameLogic| {
        let frame = generals_sim::scripting::context::ScriptContext::at_frame(world.timing.frame);
        engine
            .friend_execute_action_with_driver_checked(
                &action,
                None,
                frame,
                &mut super::script_execution_driver::HostScriptExecutionDriver::with_interpreter(
                    world, &engine,
                ),
            )
            .unwrap();
    };
    let power = crate::command_system::SpecialPowerType::Paradrop;
    assert!(world.is_special_power_ready_for(center, &power));
    assert!(world.consume_special_power_charge_for(center, &power));
    assert!(!world.is_special_power_ready_for(center, &power));
    issue(&mut world);
    let first = world.host_paradrops().get(1).expect("scripted paradrop");
    assert_eq!(first.source_object, center);
    assert_eq!(first.source_owner_player_id, Some(1));
    assert_eq!(first.target_position, Vec3::new(100.0, 0.0, 140.0));
    assert_eq!(first.unit_count, 5);

    // Script dispatch skips the player admission gate on the second cast too.
    issue(&mut world);
    assert_eq!(world.paradrop_mission_unit_count(2), Some(5));

    world.set_control_bar_override("OwnedParadropSet", 5, None);
    issue(&mut world);
    assert_eq!(world.paradrop_mission_unit_count(3), None);
}
