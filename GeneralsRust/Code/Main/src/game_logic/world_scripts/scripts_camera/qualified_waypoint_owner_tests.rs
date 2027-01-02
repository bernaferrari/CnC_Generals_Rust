//! CPP ScriptActions1336–1359 / 1767–1865 against the actual driving owner.
use crate::game_logic::InterpreterFixture as _;
use crate::game_logic::TeamFactoryFixture as _;
use super::named_command_test_support::world;
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};
use crate::game_logic::ScriptInterpreter;

fn roster(owner: &GameLogic, unit: ObjectId) -> u32 {
    let mut factory = owner.team_factory.lock().unwrap();
    factory
        .init_team("FollowTeam".into(), "NamedOwner".into(), false, None)
        .unwrap();
    let team = factory.create_team("FollowTeam").unwrap();
    let mut team = team.write().unwrap();
    let _ = team.set_controlling_player_id_for_owned_members(Some(1));
    team.add_member(unit.0);
    team.get_id()
}
fn issue(owner: &mut GameLogic, team: u32, action: &ScriptAction) {
    let engine = crate::game_logic::detached_script_interpreter();
    engine.execute_action(action, Some(team), owner.timing.frame, &mut HostScriptExecutionDriver::new(owner)).unwrap();
}
fn action(kind: ScriptActionType, first: &str, second: &str) -> ScriptAction {
    let mut action = ScriptAction::new(kind);
    for token in [first, second] {
        action
            .add_parameter(Parameter::with_string(ParameterType::Team, token.into()))
            .unwrap();
    }
    action
}
#[test]
fn my_inner_perimeter_qualification_uses_owned_player_start_and_polygon() {
    let (mut owner, unit, target) = world();
    let (peer, peer_unit, _) = world();
    let team = roster(&owner, unit);
    owner.roster.players.get_mut(&1).unwrap().start_position = 0;
    owner
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[game_engine::polygon_trigger::PolygonTrigger::new(
            9301,
            "InnerPerimeter1".into(),
            vec![
                glam::IVec3::new(60, 60, 0),
                glam::IVec3::new(90, 60, 0),
                glam::IVec3::new(90, 90, 0),
                glam::IVec3::new(60, 90, 0),
            ],
        )]);
    let order = action(
        ScriptActionType::NamedAttackArea,
        "NamedUnit",
        "[Skirmish]MyInnerPerimeter",
    );
    issue(&mut owner, team, &order);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(target));
    assert_eq!(owner.host_object(unit).unwrap().motion.navigation.formation_id, 19);
    assert_eq!(
        owner.host_object(unit).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(peer.host_object(peer_unit).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(peer_unit).unwrap().motion.navigation.formation_id, 19);
}
#[test]
fn team_waypoint_orders_choose_owned_path_and_preserve_or_clear_formation() {
    for (kind, flag) in [
        (ScriptActionType::TeamFollowWaypoints, 0),
        (ScriptActionType::TeamFollowWaypoints, 1),
        (ScriptActionType::TeamFollowWaypointsExact, 1),
    ] {
        let (mut owner, unit, _) = world();
        let (peer, peer_unit, _) = world();
        let team = roster(&owner, unit);
        let mut map = game_engine::map_data::MapData::new();
        map.width = 64;
        map.height = 64;
        map.heightmap = vec![0; 4096];
        map.boundaries = vec![glam::IVec2::new(64, 64)];
        map.waypoints
            .push(game_engine::map_data::MapWaypoint {
                id: 9401,
                name: "TeamPoint".into(),
                location: glam::Vec3::new(80.0, 90.0, 0.0),
                path_label1: "TeamPath".into(),
                path_label2: String::new(),
                path_label3: String::new(),
                bi_directional: false,
            });
        let mut foreign_map = map.clone();
        foreign_map.waypoints[0].location = glam::Vec3::new(400.0, 400.0, 0.0);
        peer.services.world_services
            .terrain()
            .write()
            .unwrap()
            .map_state_mut().admit_geometry(foreign_map).unwrap();
        let mut order = action(kind, "FollowTeam", "TeamPath");
        order
            .add_parameter(Parameter::with_int(ParameterType::Boolean, flag))
            .unwrap();
        issue(&mut owner, team, &order);
        assert_eq!(
            owner.ai_group_members_of(unit),
            Some(vec![unit]),
            "team follow forms its AI group before looking up the path"
        );
        assert_eq!(
            owner.host_object(unit).unwrap().motion.navigation.requested_destination,
            None,
            "missing owned path never borrows a matching foreign path"
        );
        assert_eq!(owner.host_object(unit).unwrap().motion.navigation.formation_id, 19);
        owner
            .services.world_services
            .terrain()
            .write()
            .unwrap()
            .map_state_mut().admit_geometry(map).unwrap();
        issue(&mut owner, team, &order);
        let object = owner.host_object(unit).unwrap();
        assert_eq!(object.motion.navigation.formation_id, if flag == 0 { 0 } else { 19 });
        // C++ AIFollowWaypointPathState::onEnter (AIStates.cpp:3988-4007)
        // derives as-team offsets as current position minus the live group
        // center, never the stored formation slot. This single-unit team's
        // center is the unit itself, so the offset is zero either way; the
        // formation identity alone is preserved (id stays 19) or cleared.
        let destination = Vec3::new(80.0, 0.0, 90.0);
        if kind == ScriptActionType::TeamFollowWaypointsExact {
            // Exact installs the authored path immediately; ordinary Follow
            // queues its pathfinding request at the original request phase.
            assert!(object.motion.navigation.is_exact_path);
            assert_eq!(object.movement.path.last().copied(), Some(destination));
            assert_eq!(object.movement.target_position, Some(destination));
        } else {
            assert_eq!(object.motion.navigation.requested_destination, Some(destination));
        }
        assert_eq!(
            object.orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
        );
        assert_eq!(
            peer.host_object(peer_unit).unwrap().motion.navigation.requested_destination,
            None
        );
        assert_eq!(peer.host_object(peer_unit).unwrap().motion.navigation.formation_id, 19);
    }
}

#[test]
fn team_face_waypoint_leaves_the_calling_group_and_uses_its_map() {
    let (mut owner, unit, _) = world();
    let (peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    let team = roster(&owner, unit);
    let group = owner.create_team_ai_group(&[unit.0]);
    let turn = action(
        ScriptActionType::TeamFaceWaypoint,
        generals_sim::scripting::program::THIS_TEAM,
        "TurnPoint",
    );
    issue(&mut owner, team, &turn);
    assert_eq!(owner.ai_group_id_of(unit), Some(group));

    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 4096];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.waypoints.push(game_engine::map_data::MapWaypoint {
        id: 9402,
        name: "TurnPoint".into(),
        location: Vec3::new(90.0, 60.0, 0.0),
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
        .map_state_mut().admit_geometry(map).unwrap();
    issue(&mut owner, team, &turn);
    let actor = owner.host_object(unit).unwrap();
    assert_eq!(actor.ai_state(), AIState::FacingPosition);
    assert_eq!(actor.face_goal_pos(), Some(Vec3::new(90.0, 0.0, 60.0)));
    assert_eq!(
        actor.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        owner.ai_group_id_of(unit),
        None,
        "team face-waypoint leaves the AI group"
    );
    assert!(!peer.host_object(peer_unit).unwrap().face_active());
}
