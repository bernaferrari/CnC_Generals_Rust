use super::*;

#[test]
fn weather_visibility_script_requests_apply_last_value() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    assert!(game_logic.weather_state().visible);

    game_logic.scenario.scripting.mission_scripts.push_weather_visible(false);
    game_logic.scenario.scripting.mission_scripts.push_weather_visible(true);
    game_logic.scenario.scripting.mission_scripts.push_weather_visible(false);
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        !game_logic.weather_state().visible,
        "weather visibility should follow the final script request"
    );

    game_logic.scenario.scripting.mission_scripts.push_weather_visible(true);
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(game_logic.weather_state().visible);
}

#[test]
fn popup_and_script_ui_requests_are_forwarded_into_runtime_state() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_popup_message(ScriptPopupMessageRequest {
            message: "Script popup".to_string(),
            x_percent: 45,
            y_percent: 60,
            width: 420,
            pause: true,
            pause_music: true,
            popup_generation: 0,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_view_guardband(ViewGuardbandRequest {
            x_bias: 1.4,
            y_bias: 0.6,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_bw_mode(CameraBwModeRequest {
            enabled: true,
            frames: 30,
        });
    game_logic.scenario.scripting.mission_scripts.push_skybox_enabled(false);
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_motion_blur(CameraMotionBlurRequest::Basic {
            zoom_in: true,
            saturate: false,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_motion_blur(CameraMotionBlurRequest::Jump {
            position: Vec3::new(120.0, 20.0, 260.0),
            saturate: true,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_named_timer_mutation(NamedTimerMutation::Add {
            name: "LaunchClock".to_string(),
            text: "Launch in".to_string(),
            countdown: true,
        });
    game_logic.scenario.scripting.mission_scripts.push_named_timer_display(false);
    game_logic
        .scenario.scripting.mission_scripts
        .push_superweapon_display_enabled(false);
    game_logic
        .scenario.scripting.mission_scripts
        .push_superweapon_object_display_mutation(SuperweaponObjectDisplayMutation::Hide {
            object_id: 88,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_cameo_flash(CameoFlashRequest {
            command_button_name: "CommandButtonA".to_string(),
            flash_count: 6,
        });

    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        !game_logic.timing.is_paused,
        "popup pause is reconciled by Main's active-popup pause owner, not the raw script evaluator"
    );
    assert!(
        game_logic.take_music_stop_request(),
        "popup pause_music should request music stop"
    );

    let popups = game_logic.take_popup_message_requests();
    assert_eq!(popups.len(), 1);
    assert_eq!(popups[0].message, "Script popup");
    assert_eq!(popups[0].x_percent, 45);
    assert_eq!(popups[0].y_percent, 60);
    assert_eq!(popups[0].width, 420);
    assert!(popups[0].pause);
    assert!(popups[0].pause_music);
    assert_ne!(
        popups[0].popup_generation, 0,
        "mission-hook popups carry a live-only acknowledgement identity"
    );

    let guardband = game_logic
        .take_view_guardband_request()
        .expect("view guardband request should be pending");
    assert!((guardband.x_bias - 1.4).abs() < f32::EPSILON);
    assert!((guardband.y_bias - 0.6).abs() < f32::EPSILON);

    let bw = game_logic
        .take_camera_bw_mode_request()
        .expect("camera bw request should be pending");
    assert!(bw.enabled);
    assert_eq!(bw.frames, 30);

    assert!(
        !game_logic.mission.script_hud.script_skybox_enabled,
        "skybox flag should reflect latest script update"
    );
    assert_eq!(
        game_logic
            .mission.script_hud.script_cameo_flash_count
            .get("CommandButtonA")
            .copied(),
        Some(6)
    );
    assert_eq!(
        game_logic.mission.script_hud.script_named_timers.get("LaunchClock"),
        Some(&("Launch in".to_string(), true))
    );
    assert!(
        !game_logic.mission.script_hud.script_named_timer_display_shown,
        "named timer display should be disabled by script"
    );
    assert!(
        !game_logic.mission.script_hud.script_superweapon_display_enabled,
        "superweapon display should be disabled by script"
    );
    assert!(
        game_logic
            .mission.script_hud.script_superweapon_hidden_objects
            .contains(&ObjectId(88)),
        "hidden object list should include scripted object id"
    );

    let blur_requests = game_logic.take_camera_motion_blur_requests();
    assert_eq!(blur_requests.len(), 2);
    assert!(matches!(
        blur_requests[0],
        CameraMotionBlurRequest::Basic {
            zoom_in: true,
            saturate: false
        }
    ));
    assert!(matches!(
        blur_requests[1],
        CameraMotionBlurRequest::Jump {
            position,
            saturate: true
        } if position == Vec3::new(120.0, 20.0, 260.0)
    ));
    assert!(
        game_logic.take_camera_focus_request().is_none(),
        "C++ doCameraMotionBlurJump lookAt only if leftover filter fails; live must not snap immediately"
    );
}

#[test]
fn popup_runtime_keeps_only_the_latest_cxx_active_dialog() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    // Retail InGameUI clears the old layout before opening the new one.  A
    // pause popup immediately followed by a non-pause popup must not leave a
    // stale presentation record that re-pauses the authoritative world.
    game_logic
        .scenario.scripting.mission_scripts
        .push_popup_message(ScriptPopupMessageRequest {
            message: "old pause".to_string(),
            x_percent: 50,
            y_percent: 50,
            width: 40,
            pause: true,
            pause_music: false,
            popup_generation: 0,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_popup_message(ScriptPopupMessageRequest {
            message: "latest nonpause".to_string(),
            x_percent: 50,
            y_percent: 50,
            width: 40,
            pause: false,
            pause_music: false,
            popup_generation: 0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    let popups = game_logic.take_popup_message_requests();
    assert_eq!(popups.len(), 1);
    assert_eq!(popups[0].message, "latest nonpause");
    assert!(!popups[0].pause);
    assert!(!game_logic.timing.is_paused);

    // The converse retains exactly the newer pause record so Main may claim
    // and release only that popup's pause ownership.
    game_logic
        .scenario.scripting.mission_scripts
        .push_popup_message(ScriptPopupMessageRequest {
            message: "old nonpause".to_string(),
            x_percent: 50,
            y_percent: 50,
            width: 40,
            pause: false,
            pause_music: false,
            popup_generation: 0,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_popup_message(ScriptPopupMessageRequest {
            message: "latest pause".to_string(),
            x_percent: 50,
            y_percent: 50,
            width: 40,
            pause: true,
            pause_music: false,
            popup_generation: 0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    let popups = game_logic.take_popup_message_requests();
    assert_eq!(popups.len(), 1);
    assert_eq!(popups[0].message, "latest pause");
    assert!(popups[0].pause);
    assert!(!game_logic.timing.is_paused);
}

#[test]
fn script_named_timer_and_superweapon_mutations_respect_order() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_named_timer_mutation(NamedTimerMutation::Add {
            name: "TimerA".to_string(),
            text: "Phase 1".to_string(),
            countdown: true,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_named_timer_mutation(NamedTimerMutation::Remove {
            name: "TimerA".to_string(),
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_named_timer_mutation(NamedTimerMutation::Add {
            name: "TimerA".to_string(),
            text: "Phase 2".to_string(),
            countdown: false,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_superweapon_object_display_mutation(SuperweaponObjectDisplayMutation::Hide {
            object_id: 123,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_superweapon_object_display_mutation(SuperweaponObjectDisplayMutation::Show {
            object_id: 123,
        });

    game_logic.evaluate_and_execute_scripts(0.0);

    assert_eq!(
        game_logic.mission.script_hud.script_named_timers.get("TimerA"),
        Some(&("Phase 2".to_string(), false)),
        "later timer mutation should win"
    );
    assert!(
        !game_logic
            .mission.script_hud.script_superweapon_hidden_objects
            .contains(&ObjectId(123)),
        "show mutation should undo prior hide mutation for the same object"
    );
}
