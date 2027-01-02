//! Actual driving-world camera callbacks, with deliberately foreign retained owners.
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use crate::game_logic::ScriptInterpreter;
use gamelogic::scripting::engine::{get_script_engine};

fn real(kind: ScriptActionType, values: &[f32]) -> Box<ScriptAction> {
    let mut action = ScriptAction::new(kind);
    for value in values {
        action
            .add_parameter(Parameter::with_real(ParameterType::Real, *value))
            .unwrap();
    }
    Box::new(action)
}

fn authored(zoom: f32, hooks: Arc<MissionScriptHooks>) -> ScriptInterpreter {
    let mut rotate = real(ScriptActionType::RotateCamera, &[2.0, 3.0, 0.25, 0.5]);
    rotate.next_action = Some(real(ScriptActionType::ZoomCamera, &[zoom, 2.0, 0.2, 0.4]));
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "SameCamera".into();
    script.is_one_shot = false;
    script.condition = Some(Box::new(condition));
    script.action = Some(rotate);
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine.set_action_handler(Some(Arc::new(MissionScriptActionHandler::new(hooks))));
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    engine
}

fn walk(world: &mut GameLogic, engine: ScriptInterpreter) -> ScriptInterpreter {
    world.install_script_interpreter(engine);
    world.scenario.scripts_loaded = true;
    world.evaluate_and_execute_scripts(0.0);
    world.take_script_interpreter().unwrap()
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_camera_actions_ignore_another_world_retained_handler() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_camera_actions_ignore_another_world_retained_handler",
        || {
            let mut first = GameLogic::new();
            let mut second = GameLogic::new();
            let first_engine = authored(0.75, second.scenario.scripting.mission_scripts.clone());
            let second_engine = authored(1.25, first.scenario.scripting.mission_scripts.clone());
            assert!(first.mission.script_view.pending_camera_rotate.is_none());
            assert!(second.mission.script_view.pending_camera_zoom.is_none());
            let first_engine = walk(&mut first, first_engine);
            let rotate = first
                .mission.script_view.pending_camera_rotate
                .as_ref()
                .expect("driving world must receive rotation");
            assert_eq!(
                (
                    rotate.rotations,
                    rotate.duration_seconds,
                    rotate.ease_in_seconds,
                    rotate.ease_out_seconds
                ),
                (2.0, 3.0, 0.25, 0.5)
            );
            let zoom = first.mission.script_view.pending_camera_zoom.as_ref().unwrap();
            assert_eq!(
                (
                    zoom.zoom,
                    zoom.duration_seconds,
                    zoom.ease_in_seconds,
                    zoom.ease_out_seconds
                ),
                (0.75, 2.0, 0.2, 0.4)
            );
            assert!(second.mission.script_view.pending_camera_rotate.is_none());
            assert!(
                second
                    .scenario.scripting.mission_scripts
                    .drain_camera_rotate_requests()
                    .is_empty()
            );
            assert!(
                second
                    .scenario.scripting.mission_scripts
                    .drain_camera_zoom_requests()
                    .is_empty()
            );
            let second_engine = walk(&mut second, second_engine);
            assert_eq!(second.mission.script_view.pending_camera_zoom.as_ref().unwrap().zoom, 1.25);
            assert_eq!(first.mission.script_view.pending_camera_zoom.as_ref().unwrap().zoom, 0.75);
            let _ = walk(&mut first, first_engine);
            let _ = walk(&mut second, second_engine);
            assert_eq!(first.mission.script_view.pending_camera_zoom.as_ref().unwrap().zoom, 0.75);
            assert_eq!(second.mission.script_view.pending_camera_zoom.as_ref().unwrap().zoom, 1.25);
            assert_eq!(
                (first.scenario.mission_script_counter, second.scenario.mission_script_counter),
                (2, 2)
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_camera_move_keeps_engine_axes_and_zero_duration_without_a_handler() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_camera_move_keeps_engine_axes_and_zero_duration_without_a_handler",
        || {
            for seconds in [0.0, -2.0, 3.0] {
                let mut world = GameLogic::new();
                let mut action = ScriptAction::new(ScriptActionType::MoveCameraTo);
                action
                    .add_parameter(Parameter::with_coord(
                        ParameterType::Coord3D,
                        glam::Vec3::new(120.0, 240.0, 35.0),
                    ))
                    .unwrap();
                for value in [seconds, 0.5, 0.25, 0.75] {
                    action
                        .add_parameter(Parameter::with_real(ParameterType::Real, value))
                        .unwrap();
                }
                let mut script = Script::new();
                let mut condition = OrCondition::new();
                condition.set_first_and_condition(Some(Box::new(Condition::new(
                    ConditionType::ConditionTrue,
                ))));
                script.condition = Some(Box::new(condition));
                script.action = Some(Box::new(action));
                let mut list = ScriptList::new();
                list.append_script(Box::new(script));
                let mut engine = crate::game_logic::detached_script_interpreter();
                assert!(engine.action_handler().is_none());
                engine
                    .set_script_list_for_player(0, Some(Box::new(list)))
                    .unwrap();
                let receiving_engine = walk(&mut world, engine);
                let request = &world.view.session_view.scripted.motion;
                assert!(request.active);
                assert_eq!(
                    request.points[request.num_waypoints].world(),
                    Vec3::new(120., 35., 240.)
                );
                if seconds <= 0. {
                    assert_eq!(
                        request.total_time_ms, 0,
                        "instant command crosses path but defers final pose"
                    );
                    assert!(world.peek_pending_camera_focus().is_none());
                    world
                        .headless_camera_view_offer_with_interpreter(33, Some(receiving_engine))
                        .unwrap();
                    assert_eq!(world.view.session_view.target, Vec3::new(120., 0., 240.));
                    assert!(!world.view.session_view.scripted.motion.active);
                } else {
                    assert_eq!(request.total_time_ms, 3000);
                    assert_eq!(request.shutter, 1, "C++ MoveTo ignores authored shutter");
                }
            }
        },
    );
}

#[path = "camera_movement_script_tests.rs"]
mod receiving_movement_rule;
