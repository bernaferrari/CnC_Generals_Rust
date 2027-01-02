//! Authored/action-boundary and external queue regression controls.
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use crate::game_logic::ScriptInterpreter;
use gamelogic::scripting::engine::{get_script_engine};
use generals_sim::scripting::presentation::ScriptActionHandler;

fn world(x: f32) -> (GameLogic, ObjectId, Vec3) {
    let mut world = GameLogic::new();
    // LookAt constrains against the receiving terrain, not cached host bounds.
    // Supply a real extent for these action-order fixtures; exact padded-edge
    // behavior is independently checked by receiving_look_at_tests.
    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.heightmap = vec![0; 64 * 64];
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);
    world.add_player(Player::new(0, Team::USA, "FocusOwner", true));
    let mut unit = ThingTemplate::new("FocusUnit");
    unit.set_health(100.0).add_kind_of(KindOf::Selectable);
    world.definitions.templates.insert("FocusUnit".into(), unit);
    let mut home = ThingTemplate::new("AmericaCommandCenter");
    home.add_kind_of(KindOf::Structure).set_health(100.0);
    world.definitions.templates.insert("AmericaCommandCenter".into(), home);
    let id = world
        .create_object_for_player("FocusUnit", 0, Vec3::new(x, 0.0, 130.0))
        .unwrap();
    world.host_object_mut(id).unwrap().identity.name = "FocusScout".into();
    assert!(world.host_object(id).unwrap().is_selectable());
    world.select_objects(0, vec![id]);
    assert_eq!(world.roster.players.get(&0).unwrap().selected_objects, vec![id]);
    let home = Vec3::new(x + 200.0, 0.0, x + 220.0);
    world
        .create_object_for_player("AmericaCommandCenter", 0, home)
        .unwrap();
    world.mission.script_view.script_time_frozen_by_script = true;
    world.initialize_receiving_named_cache_for_fixture();
    (world, id, home)
}

fn named(kind: ScriptActionType, tether: bool) -> Box<ScriptAction> {
    let mut action = ScriptAction::new(kind);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Unit,
            "FocusScout".into(),
        ))
        .unwrap();
    action
        .add_parameter(Parameter::with_int(ParameterType::Boolean, 1))
        .unwrap();
    if tether {
        action
            .add_parameter(Parameter::with_real(ParameterType::Real, 12.0))
            .unwrap();
    }
    Box::new(action)
}

fn move_to(position: Vec3, seconds: f32) -> Box<ScriptAction> {
    let mut action = ScriptAction::new(ScriptActionType::MoveCameraTo);
    action
        .add_parameter(Parameter::with_coord(
            ParameterType::Coord3D,
            glam::Vec3::new(position.x, position.z, position.y),
        ))
        .unwrap();
    for value in [seconds, 0.0, 0.0, 0.0] {
        action
            .add_parameter(Parameter::with_real(ParameterType::Real, value))
            .unwrap();
    }
    Box::new(action)
}

fn install(world: &mut GameLogic, mut actions: Vec<Box<ScriptAction>>, nested: bool) {
    let mut next = None;
    while let Some(mut action) = actions.pop() {
        action.next_action = next;
        next = Some(action);
    }
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "FocusActions".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = next;
    let mut list = ScriptList::new();
    if nested {
        script.is_subroutine = true;
        let mut call = ScriptAction::new(ScriptActionType::CallSubroutine);
        call.add_parameter(Parameter::with_string(
            ParameterType::Script,
            "FocusActions".into(),
        ))
        .unwrap();
        let mut outer = Script::new();
        outer.script_name = "OuterFocus".into();
        outer.is_one_shot = true;
        outer.condition = script.condition.clone();
        outer.action = Some(Box::new(call));
        list.append_script(Box::new(outer));
    }
    list.append_script(Box::new(script));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine.set_action_handler(Some(Arc::new(MissionScriptActionHandler::new(
        world.scenario.scripting.mission_scripts.clone(),
    ))));
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    world.install_script_interpreter(engine);
    world.scenario.scripts_loaded = true;
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn camera_focus_authored_nested_home_noop_preserves_move_path() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "camera_focus_authored_nested_home_noop_preserves_move_path",
        || {
            let (mut world, id, _) = world(110.0);
            install(
                &mut world,
                vec![
                    move_to(Vec3::new(350.0, 0.0, 350.0), 10.0),
                    Box::new(ScriptAction::new(ScriptActionType::MoveCameraToSelection)),
                    named(ScriptActionType::CameraTetherNamed, true),
                    Box::new(ScriptAction::new(ScriptActionType::CameraMoveHome)),
                ],
                true,
            );
            world.update();
            assert_eq!(world.scenario.mission_script_counter, 1);
            assert_eq!(world.camera_follow_object_id(), Some(id));
            assert_eq!(world.take_camera_focus_request(), None);
            assert_eq!(
                world.script_camera_move_to_target(),
                Some(world.host_object(id).unwrap().get_position()),
                "CAMERA_MOVE_HOME is a C++ no-op and must not clear the active path"
            );
            // The prior walk was consumed; an empty actual final flush does not replay it.
            install(&mut world, vec![], false);
            world.update();
            assert!(world.take_camera_focus_request().is_none());
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn camera_focus_same_id_public_updates_and_next_flush_stay_on_driving_owner() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "camera_focus_same_id_public_updates_and_next_flush_stay_on_driving_owner",
        || {
            let (mut a, id, _) = world(110.0);
            let (mut b, b_id, _) = world(210.0);
            assert_eq!(id, b_id);
            for world in [&mut a, &mut b] {
                install(
                    world,
                    vec![named(ScriptActionType::CameraFollowNamed, false)],
                    false,
                );
                world.update();
                let expected = world.host_object(id).unwrap().get_position();
                assert_eq!(world.camera_follow_object_id(), Some(id));
                assert!(
                    world.take_camera_focus_request().is_none(),
                    "follow admission is not LookAt"
                );
                let facts = crate::presentation_frame::follow::FollowTargetFacts {
                    id,
                    position: expected,
                    airborne_orientation: None,
                };
                world
                    .view.session_view
                    .admit_camera_follow(Some(id), Some(facts), 10., false)
                    .unwrap();
                assert_eq!(
                    world.view.session_view.target,
                    Vec3::new(expected.x, 0., expected.z)
                );
            }
            assert_eq!(
                a.peek_camera_follow_target_position(),
                Some(Vec3::new(110.0, 0.0, 130.0))
            );
            install(
                &mut a,
                vec![
                    Box::new(ScriptAction::new(ScriptActionType::CameraStopFollow)),
                    move_to(Vec3::new(400.0, 5.0, 450.0), 0.0),
                ],
                true,
            );
            a.update();
            assert_eq!(a.camera_follow_object_id(), None);
            assert!(a.take_camera_focus_request().is_none());
            assert!(a.view.session_view.scripted.motion.active);
            assert_eq!(a.view.session_view.scripted.motion.total_time_ms, 0);
            a.headless_camera_view_offer(33).unwrap();
            assert_eq!(a.view.session_view.target, Vec3::new(400., 0., 450.));
            assert!(!a.view.session_view.scripted.motion.active);
            assert_eq!(b.camera_follow_object_id(), Some(b_id));
            assert!(b.take_camera_focus_request().is_none());
            a.reset();
            install(&mut a, vec![], false);
            a.update();
            assert!(
                a.take_camera_focus_request().is_none(),
                "consumed batch must not replay after reset"
            );
            drop(a);
            let c = GameLogic::new();
            assert_eq!(c.camera_follow_object_id(), None);
            assert_eq!(
                b.peek_camera_follow_target_position(),
                Some(Vec3::new(210.0, 0.0, 130.0))
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn camera_focus_external_public_handler_flush_keeps_family_last_and_presence_semantics() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "camera_focus_external_public_handler_flush_keeps_family_last_and_presence_semantics",
        || {
            let (mut world, id, _) = world(110.0);
            install(&mut world, vec![], false);
            let handler = MissionScriptActionHandler::new(world.scenario.scripting.mission_scripts.clone());
            handler.move_camera(220.0, 240.0, 3.0).unwrap();
            handler.move_camera(260.0, 280.0, 5.0).unwrap();
            handler.move_camera_to_selection().unwrap();
            handler.camera_move_home().unwrap();
            handler.camera_follow_object(id.0, true).unwrap();
            handler.stop_camera_follow().unwrap();
            handler.camera_tether_object(id.0, true, 4.0).unwrap();
            handler.camera_tether_object(id.0, true, 9.0).unwrap();
            world.update();
            assert_eq!(world.camera_follow_object_id(), Some(id));
            assert_eq!(world.peek_camera_tether_play(), Some(9.0));
            assert_eq!(
                world.take_camera_focus_request(),
                Some(Vec3::new(260.0, 0.0, 280.0))
            );
            assert!(world.scenario.scripting.mission_scripts.drain_camera_moves().is_empty());
            assert!(
                world
                    .scenario.scripting.mission_scripts
                    .drain_camera_move_to_selection_requests()
                    .is_empty()
            );
            assert!(
                world
                    .scenario.scripting.mission_scripts
                    .drain_camera_move_home_requests()
                    .is_empty()
            );
            assert!(world.scenario.scripting.mission_scripts.drain_camera_follows().is_empty());
            assert!(world.scenario.scripting.mission_scripts.drain_camera_tethers().is_empty());
            // CAMERA_MOVE_HOME enters no queue and clears nothing: C++ leaves
            // doCameraMoveHome empty.
            handler.camera_move_home().unwrap();
            world.update();
            assert_eq!(world.camera_follow_object_id(), Some(id));
            assert_eq!(world.take_camera_focus_request(), None);
            world.update();
            assert!(world.take_camera_focus_request().is_none());
            handler.move_camera(220.0, 240.0, 3.0).unwrap();
            handler.move_camera(260.0, 280.0, 5.0).unwrap();
            world.update();
            assert_eq!(
                world.take_camera_focus_request(),
                Some(Vec3::new(260.0, 0.0, 280.0)),
                "moves retain insertion order; source LookAt sets logical height to zero"
            );
            world.update();
            assert!(world.take_camera_focus_request().is_none());
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn camera_focus_authored_selection_mod_observes_previous_nested_move() {
    super::super::sequential_actor_tests::isolated(
        module_path!(),
        "camera_focus_authored_selection_mod_observes_previous_nested_move",
        || {
            let (mut world, id, _) = world(110.0);
            install(
                &mut world,
                vec![
                    move_to(Vec3::new(350.0, 0.0, 350.0), 10.0),
                    Box::new(ScriptAction::new(ScriptActionType::MoveCameraToSelection)),
                ],
                true,
            );
            world.update();
            assert_eq!(
                world.script_camera_move_to_target(),
                Some(world.host_object(id).unwrap().get_position()),
                "selection modifier must see the move created by the previous nested action"
            );
        },
    );
}
