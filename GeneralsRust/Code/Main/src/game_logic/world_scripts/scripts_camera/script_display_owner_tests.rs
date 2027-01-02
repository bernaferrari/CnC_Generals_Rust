//! ScriptActions.cpp:2521–2539,3828: display effects belong to the driving game.
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use generals_sim::scripting::driver::ScriptExecutionDriver;
use generals_sim::scripting::world::ScriptDisplayRequest;
use crate::game_logic::ScriptInterpreter;
use gamelogic::scripting::engine::{get_script_engine};
use generals_sim::scripting::context::ScriptContext;

fn display(kind: ScriptActionType, text: &str) -> Box<ScriptAction> {
    let mut action = ScriptAction::new(kind);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::TextString,
            text.into(),
        ))
        .unwrap();
    if kind == ScriptActionType::ShowMilitaryCaption {
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, 4000))
            .unwrap();
    }
    Box::new(action)
}

fn authored_engine(text: &str, retained_hooks: Arc<MissionScriptHooks>) -> ScriptInterpreter {
    let mut actions = vec![
        display(ScriptActionType::DisplayText, text),
        display(ScriptActionType::DisplayCinematicText, text),
        display(ScriptActionType::ShowMilitaryCaption, text),
    ];
    let mut next = None;
    while let Some(mut action) = actions.pop() {
        action.next_action = next;
        next = Some(action);
    }
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "SameDisplayScript".into();
    script.is_one_shot = false;
    script.condition = Some(Box::new(condition));
    script.action = next;
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = crate::game_logic::detached_script_interpreter();
    engine.set_action_handler(Some(Arc::new(MissionScriptActionHandler::new(
        retained_hooks,
    ))));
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
fn actual_main_display_actions_ignore_another_world_retained_handler() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_display_actions_ignore_another_world_retained_handler",
        || {
            let mut first = GameLogic::new();
            let mut second = GameLogic::new();
            first.restore_session_clock(10.0, first.timing.simulation_clock.carried_seconds());
            second.restore_session_clock(20.0, second.timing.simulation_clock.carried_seconds());
            // Deliberately retain the other world's callbacks, as an engine
            // created before world replacement can. Execution's owner wins.
            let first_engine = authored_engine("first", second.scenario.scripting.mission_scripts.clone());
            let second_engine = authored_engine("second", first.scenario.scripting.mission_scripts.clone());
            assert!(first.scenario.scripting.new_script_messages.is_empty());
            assert!(second.scenario.scripting.new_script_messages.is_empty());

            let first_engine = walk(&mut first, first_engine);
            assert_eq!(first.scenario.scripting.new_script_messages, ["first"]);
            assert_eq!(first.mission.cinematics.cinematic_text, Some(("first".into(), 10.0)));
            assert_eq!(first.mission.cinematics.cinematic_font.as_deref(), Some("Default"));
            assert_eq!(first.mission.cinematics.military_caption, Some(("first".into(), 14.0)));
            assert!(second.scenario.scripting.new_script_messages.is_empty());
            assert!(second.mission.cinematics.cinematic_text.is_none());
            assert!(second.mission.cinematics.military_caption.is_none());
            assert!(second.scenario.scripting.mission_scripts.drain_messages().is_empty());
            assert!(second.scenario.scripting.mission_scripts.drain_cinematic_text().is_empty());
            assert!(second.scenario.scripting.mission_scripts.drain_military_captions().is_empty());

            let second_engine = walk(&mut second, second_engine);
            assert_eq!(second.scenario.scripting.new_script_messages, ["second"]);
            assert_eq!(second.mission.cinematics.cinematic_text, Some(("second".into(), 20.0)));
            assert_eq!(second.mission.cinematics.military_caption, Some(("second".into(), 24.0)));
            assert!(first.scenario.scripting.mission_scripts.drain_messages().is_empty());
            assert!(first.scenario.scripting.mission_scripts.drain_cinematic_text().is_empty());
            assert!(first.scenario.scripting.mission_scripts.drain_military_captions().is_empty());

            let _first_engine = walk(&mut first, first_engine);
            let _second_engine = walk(&mut second, second_engine);
            assert_eq!(
                first.scenario.scripting.new_script_messages,
                ["first", "first"]
            );
            assert_eq!(
                second.scenario.scripting.new_script_messages,
                ["second", "second"]
            );
            assert_eq!(first.scenario.mission_script_counter, 2);
            assert_eq!(second.scenario.mission_script_counter, 2);
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_nested_display_flushes_before_the_next_instruction_without_a_handler() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_nested_display_flushes_before_the_next_instruction_without_a_handler",
        || {
            let mut call = ScriptAction::new(ScriptActionType::CallSubroutine);
            call.add_parameter(Parameter::with_string(
                ParameterType::Script,
                "Inner".into(),
            ))
            .unwrap();
            call.next_action = Some(display(ScriptActionType::DisplayText, "after"));
            let mut before = display(ScriptActionType::DisplayText, "before");
            before.next_action = Some(Box::new(call));
            let mut condition = OrCondition::new();
            condition.set_first_and_condition(Some(Box::new(Condition::new(
                ConditionType::ConditionTrue,
            ))));
            let mut outer = Script::new();
            outer.script_name = "Outer".into();
            outer.is_one_shot = true;
            outer.condition = Some(Box::new(condition));
            outer.action = Some(before);
            let mut inner = Script::new();
            inner.script_name = "Inner".into();
            inner.is_subroutine = true;
            inner.condition = outer.condition.clone();
            let mut first_inner = display(ScriptActionType::DisplayText, "inner-a");
            first_inner.next_action = Some(display(ScriptActionType::DisplayText, "inner-b"));
            inner.action = Some(first_inner);
            let mut list = ScriptList::new();
            list.append_script(Box::new(outer));
            list.append_script(Box::new(inner));
            let mut engine = crate::game_logic::detached_script_interpreter();
            assert!(engine.action_handler().is_none());
            engine
                .set_script_list_for_player(0, Some(Box::new(list)))
                .unwrap();
            let mut world = GameLogic::new();
            let context = world.script_context();
            let mut flushed = Vec::new();
            let mut observer = |world: &GameLogic| flushed.push(world.scenario.scripting.new_script_messages.clone());
            let mut driver = HostScriptExecutionDriver::with_interpreter(&mut world, &engine)
                .with_after_action_observer(&mut observer);
            engine.update_with_driver(context, &mut driver).unwrap();
            drop(driver);
            // CPP ScriptEngine.cpp7609–7654: nested effects are visible before
            // returning to the outer action. The call itself also flushes.
            assert_eq!(
                flushed,
                [
                    vec!["before"],
                    vec!["before", "inner-a"],
                    vec![
                        "before",
                        "inner-a",
                        "inner-b"
                    ],
                    vec![
                        "before",
                        "inner-a",
                        "inner-b"
                    ],
                    vec![
                        "before",
                        "inner-a",
                        "inner-b",
                        "after"
                    ],
                ]
            );
            assert!(world.scenario.scripting.mission_scripts.drain_messages().is_empty());
        },
    );
}

#[test]
fn named_presentation_actions_mutate_only_the_borrowed_same_id_world() {
    use generals_sim::scripting::context::ScriptContext;
    fn session() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("OwnedPresentationUnit");
        template.set_health(100.0);
        world
            .definitions.templates
            .insert("OwnedPresentationUnit".into(), template);
        let id = world
            .create_object("OwnedPresentationUnit", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        world.host_object_mut(id).unwrap().identity.name = "SameNamedUnit".into();
        world.initialize_receiving_named_cache_for_fixture();
        (world, id)
    }
    let (mut first, id) = session();
    let (second, peer) = session();
    assert_eq!(id, peer);
    let engine = crate::game_logic::detached_script_interpreter();
    let mut flash = ScriptAction::new(ScriptActionType::NamedFlashWhite);
    flash
        .add_parameter(Parameter::with_string(
            ParameterType::Unit,
            "SameNamedUnit".into(),
        ))
        .unwrap();
    flash
        .add_parameter(Parameter::with_int(ParameterType::Int, 2))
        .unwrap();
    engine.friend_execute_action_with_driver(
        &flash,
        None,
        ScriptContext::at_frame(0),
        &mut HostScriptExecutionDriver::new(&mut first),
    );
    assert_eq!(first.host_object(id).unwrap().display.appearance.script_flash.count, 4);
    assert_eq!(second.host_object(peer).unwrap().display.appearance.script_flash.count, 0);
    let mut color = ScriptAction::new(ScriptActionType::NamedCustomColor);
    color
        .add_parameter(Parameter::with_string(
            ParameterType::Unit,
            "SameNamedUnit".into(),
        ))
        .unwrap();
    color
        .add_parameter(Parameter::with_int(ParameterType::Color, -65536))
        .unwrap();
    engine.friend_execute_action_with_driver(
        &color,
        None,
        ScriptContext::at_frame(0),
        &mut HostScriptExecutionDriver::new(&mut first),
    );
    assert_eq!(
        first.host_object(id).unwrap().display.appearance.custom_indicator_color,
        Some(0xffff0000)
    );
    assert_eq!(
        second.host_object(peer).unwrap().display.appearance.custom_indicator_color,
        None
    );
    color.parameters[1] = Some(Parameter::with_int(ParameterType::Color, 0));
    engine.friend_execute_action_with_driver(
        &color,
        None,
        ScriptContext::at_frame(0),
        &mut HostScriptExecutionDriver::new(&mut first),
    );
    assert_eq!(first.host_object(id).unwrap().display.appearance.custom_indicator_color, None);
}
