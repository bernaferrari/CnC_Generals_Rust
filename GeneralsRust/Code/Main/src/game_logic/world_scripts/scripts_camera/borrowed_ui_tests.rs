//! Each scripted letterbox change is visible to the next authored action.
use super::super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use super::{action, engine, script, world};
use generals_sim::scripting::program::{
    Parameter, ParameterType, ScriptAction, ScriptActionType, ScriptList,
};
use generals_sim::scripting::driver::ScriptExecutionDriver;
use std::{cell::Cell, rc::Rc};

/// A UI whose command bar is hidden while the letterbox is up.
#[derive(Default)]
struct ReceivingUi {
    bar_hidden: Rc<Cell<bool>>,
    delivered: Vec<bool>,
}

impl crate::game_logic::ScriptUiEffects for ReceivingUi {
    fn weather_visible(&mut self, _visible: bool) {}

    fn letterbox(
        &mut self,
        _camera: &mut crate::presentation_frame::camera::SessionCamera,
        enabled: bool,
    ) {
        self.bar_hidden.set(enabled);
        self.delivered.push(enabled);
    }
}

#[test]
fn authored_letterbox_updates_real_parent_before_next_action_and_subroutine_return() {
    let (mut owner, _, _) = world(120.);
    let (peer, _, _) = world(320.);
    let mut ui = ReceivingUi::default();
    let bar_hidden = Rc::clone(&ui.bar_hidden);
    let mut list = ScriptList::new();
    let mut sub = script(
        "Sub",
        vec![
            action(ScriptActionType::CameraLetterboxEnd, vec![]),
        ],
        true,
    );
    sub.is_subroutine = true;
    list.append_script(sub);
    list.append_script(script(
        "Caller",
        vec![
            action(ScriptActionType::CameraLetterboxBegin, vec![]),
            action(
                ScriptActionType::CallSubroutine,
                vec![Parameter::with_string(ParameterType::Script, "Sub".into())],
            ),
            action(ScriptActionType::CameraLetterboxEnd, vec![]),
        ],
        true,
    ));
    let interpreter = engine(peer.scenario.scripting.mission_scripts.clone(), list);
    let mut hidden = Vec::new();
    let mut observer = |_: &GameLogic| hidden.push(bar_hidden.get());
    let mut driver = HostScriptExecutionDriver::with_ui(&mut owner, &interpreter, Some(&mut ui))
        .with_after_action_observer(&mut observer);
    interpreter
        .update_with_driver(
            generals_sim::scripting::context::ScriptContext::at_frame(0),
            &mut driver,
        )
        .unwrap();
    drop(driver);
    assert_eq!(
        hidden,
        [true, false, false, false],
        "each action's effect is on screen before the next one runs"
    );
    assert_eq!(ui.delivered, [true, false, false]);
    assert!(
        owner.view.session_view.pending_letterbox_visibility.is_empty(),
        "native presentation must not replay already-delivered actions"
    );
    assert!(!owner.mission.cinematics.cinematic_letterbox);
    assert!(!bar_hidden.get());
    assert!(peer.view.session_view.pending_letterbox_visibility.is_empty());
}

#[test]
fn fixed_step_receives_ui_only_for_admitted_script_execution() {
    let (mut owner, _, _) = world(120.);
    let mut ui = ReceivingUi::default();
    let bar_hidden = Rc::clone(&ui.bar_hidden);
    let mut list = ScriptList::new();
    list.append_script(script(
        "Step",
        vec![action(ScriptActionType::CameraLetterboxBegin, vec![])],
        true,
    ));
    owner.install_owned_script_engine(engine(owner.scenario.scripting.mission_scripts.clone(), list));
    owner.scenario.scripts_loaded = true;
    owner.tick_logic_frame_with_script_ui(0., Some(1), Some(&mut ui), |_| {}, |_| {});
    assert!(ui.delivered.is_empty());
    assert!(!bar_hidden.get());
    owner.tick_logic_frame_with_script_ui(1. / 30., Some(1), Some(&mut ui), |_| {}, |_| {});
    assert_eq!(ui.delivered, [true]);
    assert!(bar_hidden.get());
    assert!(owner.view.session_view.pending_letterbox_visibility.is_empty());
    owner.tick_logic_frame_with_script_ui(0., Some(1), Some(&mut ui), |_| {}, |_| {});
    assert_eq!(ui.delivered, [true]);
}

#[test]
fn earlier_pending_visibility_precedes_borrowed_actions_and_is_not_replayed() {
    let (mut owner, _, _) = world(120.);
    let (peer, _, _) = world(320.);
    let mut ui = ReceivingUi::default();
    let bar_hidden = Rc::clone(&ui.bar_hidden);
    owner
        .scenario.scripting.mission_scripts
        .apply_camera_request(generals_sim::scripting::world::ScriptCameraRequest::LetterboxBegin)
        .unwrap();
    owner.apply_script_action_requests();
    assert_eq!(owner.view.session_view.pending_letterbox_visibility, [true]);
    let mut list = ScriptList::new();
    list.append_script(script(
        "ContinueAfterCallback",
        vec![
            action(ScriptActionType::CameraLetterboxEnd, vec![]),
        ],
        true,
    ));
    let interpreter = engine(peer.scenario.scripting.mission_scripts.clone(), list);
    let mut hidden = Vec::new();
    let mut observer = |_: &GameLogic| hidden.push(bar_hidden.get());
    let mut driver = HostScriptExecutionDriver::with_ui(&mut owner, &interpreter, Some(&mut ui))
        .with_after_action_observer(&mut observer);
    assert!(bar_hidden.get(), "an earlier request shows before the walk begins");
    interpreter
        .update_with_driver(
            generals_sim::scripting::context::ScriptContext::at_frame(0),
            &mut driver,
        )
        .unwrap();
    drop(driver);
    assert_eq!(hidden, [false]);
    assert_eq!(ui.delivered, [true, false]);
    assert!(!bar_hidden.get());
    let (pending, delivered) = owner.view.session_view.take_letterbox_visibility_output();
    assert!(pending.is_empty());
    assert!(
        delivered,
        "presentation must suppress its UI transition fallback"
    );
    assert_eq!(
        owner.view.session_view.take_letterbox_visibility_output(),
        (vec![], false)
    );
}

#[test]
fn authored_letterbox_zoom_policy_changes_at_action_and_only_on_transition() {
    let (mut owner, _, _) = world(120.);
    let (peer, _, _) = world(320.);
    let mut ui = ReceivingUi::default();
    for (enabled, expected_limit) in [(true, false), (true, true), (false, true), (false, false)] {
        let mut list = ScriptList::new();
        list.append_script(script(
            "ZoomPolicy",
            vec![action(
                if enabled {
                    ScriptActionType::CameraLetterboxBegin
                } else {
                    ScriptActionType::CameraLetterboxEnd
                },
                vec![],
            )],
            true,
        ));
        let interpreter = engine(peer.scenario.scripting.mission_scripts.clone(), list);
        interpreter
            .update_with_driver(
                generals_sim::scripting::context::ScriptContext::at_frame(0),
                &mut HostScriptExecutionDriver::with_ui(&mut owner, &interpreter, Some(&mut ui)),
            )
            .unwrap();
        assert_eq!(
            owner.view.session_view.camera.native_camera.zoom_limited(),
            expected_limit,
            "CPP W3DDisplay::enableLetterBox changes zoom policy only at a flag transition"
        );
        owner
            .view.session_view
            .camera
            .native_camera
            .set_zoom_limited(!expected_limit);
        let (_, delivered) = owner.view.session_view.take_letterbox_visibility_output();
        assert!(delivered);
        assert_eq!(
            owner.view.session_view.camera.native_camera.zoom_limited(),
            !expected_limit
        );
    }
}

