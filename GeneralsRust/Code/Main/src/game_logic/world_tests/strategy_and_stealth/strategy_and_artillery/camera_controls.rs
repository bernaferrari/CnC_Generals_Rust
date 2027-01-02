use super::*;

#[test]
fn visual_speed_multiplier_scales_script_camera_update_rate() {
    let mut baseline = GameLogic::new();
    baseline.scenario.scripts_loaded = true;
    baseline
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(300.0, 0.0, 200.0),
            seconds: 6.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    baseline.evaluate_and_execute_scripts(0.0);
    baseline.evaluate_and_execute_scripts(1.0 / 60.0);
    let baseline_remaining = baseline.script_camera_remaining_seconds();

    let mut accelerated = GameLogic::new();
    accelerated.scenario.scripts_loaded = true;
    accelerated
        .scenario.scripting.mission_scripts
        .push_visual_speed_multiplier(VisualSpeedMultiplierRequest { multiplier: 3 });
    accelerated.evaluate_and_execute_scripts(0.0);
    accelerated
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(300.0, 0.0, 200.0),
            seconds: 6.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    accelerated.evaluate_and_execute_scripts(0.0);
    accelerated.evaluate_and_execute_scripts(1.0 / 60.0);
    let accelerated_remaining = accelerated.script_camera_remaining_seconds();

    assert_eq!(accelerated.visual_speed_multiplier(), 3.0);
    assert_eq!(
        accelerated_remaining, baseline_remaining,
        "logic evaluation does not advance any receiving view clock"
    );
    baseline.headless_camera_view_offer(33).unwrap();
    accelerated.headless_camera_view_offer(33).unwrap();
    assert_eq!(
        accelerated.script_camera_remaining_seconds(),
        baseline.script_camera_remaining_seconds(),
        "one view offer advances33ms regardless of multiplier"
    );
}

#[test]
fn freeze_and_unfreeze_time_toggle_script_freeze_state() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic.scenario.scripting.mission_scripts.push_script_freeze_time(true);
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(game_logic.mission.script_view.script_time_frozen_by_script);
    assert!(game_logic.is_script_time_frozen());

    game_logic.scenario.scripting.mission_scripts.push_script_freeze_time(false);
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(!game_logic.mission.script_view.script_time_frozen_by_script);
    assert!(!game_logic.is_script_time_frozen());
}

#[test]
fn set_fps_limit_request_is_forwarded_to_engine() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_set_fps_limit(SetFpsLimitRequest { fps: 90 });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert_eq!(game_logic.take_script_fps_limit_request(), Some(90));
    assert_eq!(game_logic.take_script_fps_limit_request(), None);
}

#[test]
fn move_camera_to_selection_without_path_is_not_lookat() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);

    let first = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(100.0, 0.0, 200.0))
        .expect("first selected object should exist");
    let second = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(160.0, 0.0, 260.0))
        .expect("second selected object should exist");
    game_logic.select_objects(0, vec![first, second]);

    game_logic.scenario.scripting.mission_scripts.push_camera_move_to_selection();
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.take_camera_focus_request().is_none(),
        "C++ cameraModFinalMoveTo is a no-op without an in-flight path"
    );
}

#[test]
fn move_camera_to_selection_retargets_in_flight_move() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_tank_template(&mut game_logic);

    let first = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(100.0, 0.0, 200.0))
        .expect("first selected object should exist");
    let second = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(160.0, 0.0, 260.0))
        .expect("second selected object should exist");
    game_logic.select_objects(0, vec![first, second]);

    game_logic.request_camera_focus(Vec3::new(0.0, 10.0, 0.0));
    let _ = game_logic.take_camera_focus_request();
    game_logic.start_camera_move_to(CameraMoveToRequest {
        position: Vec3::new(400.0, 10.0, 400.0),
        seconds: 10.0,
        camera_stutter_seconds: 0.0,
        ease_in_seconds: 0.0,
        ease_out_seconds: 0.0,
    });

    game_logic.scenario.scripting.mission_scripts.push_camera_move_to_selection();
    game_logic.evaluate_and_execute_scripts(0.0);

    // The retarget itself never queues a lookAt (W3DView.cpp:2637-2655).
    // The per-frame update_script_camera tick inside
    // evaluate_and_execute_scripts legitimately re-requests the in-flight
    // move's CURRENT focus (dt=0 → the move's start (0,10,0)); a request
    // for anything else would mean a stray new lookAt.
    let focus = game_logic.take_camera_focus_request();
    assert!(
        focus.is_none() || focus.unwrap().distance(Vec3::new(0.0, 10.0, 0.0)) < 0.01,
        "retarget must not start a new lookAt"
    );
    let target = game_logic
        .script_camera_move_to_target()
        .expect("in-flight move should remain");
    assert!((target.x - 130.0).abs() < 0.001);
    assert!((target.z - 230.0).abs() < 0.001);
}

#[test]
fn move_camera_to_selection_with_empty_selection_is_noop() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    game_logic.select_objects(0, Vec::new());
    game_logic.scenario.scripting.mission_scripts.push_camera_move_to_selection();
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.take_camera_focus_request().is_none(),
        "empty selection should not emit camera focus request"
    );
}

#[test]
fn camera_set_default_updates_script_camera_defaults() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_set_default(CameraSetDefaultRequest {
            pitch: 0.8,
            angle: 35.0,
            max_height: 2.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        (game_logic.view.session_view.scripted.script_default_camera_pitch - 0.8).abs() < f32::EPSILON
    );
    assert!(
        game_logic
            .view.session_view
            .scripted
            .script_default_camera_angle
            .abs()
            < f32::EPSILON,
        "C++ W3DView::setDefaultView ignores the angle parameter"
    );
    assert!(
        (game_logic
            .view.session_view
            .scripted
            .script_default_camera_max_height
            - 2.0)
            .abs()
            < f32::EPSILON
    );
}

#[test]
fn camera_set_default_sanitizes_non_finite_max_height() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_set_default(CameraSetDefaultRequest {
            pitch: 0.9,
            angle: 0.0,
            max_height: f32::NAN,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        (game_logic
            .view.session_view
            .scripted
            .script_default_camera_max_height
            - 1.0)
            .abs()
            < f32::EPSILON
    );
}

#[test]
fn camera_set_default_allows_zero_max_height_scale_like_cpp() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_set_default(CameraSetDefaultRequest {
            pitch: 1.0,
            angle: 15.0,
            max_height: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic
            .view.session_view
            .scripted
            .script_default_camera_angle
            .abs()
            < f32::EPSILON
    );
    assert!(
        game_logic
            .view.session_view
            .scripted
            .script_default_camera_max_height
            .abs()
            < f32::EPSILON
    );
}

#[test]
fn script_screen_shake_hook_fallback_applies_once_before_engine_intake() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    game_logic
        .scenario.scripting.mission_scripts
        .push_screen_shake(ScreenShakeRequest { intensity: 2 });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert_eq!(
        game_logic.view.session_view.impulse.intensity, 2.5,
        "source Strong category"
    );
    game_logic
        .scenario.scripting.mission_scripts
        .push_screen_shake(ScreenShakeRequest { intensity: 5 });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert_eq!(
        game_logic.view.session_view.impulse.intensity, 3.,
        "2.5+12 exceeds10 and uses source fixed3"
    );
    assert!(
        game_logic.take_screen_shake_requests().is_empty(),
        "applied hooks are not delayed Engine requests"
    );
    game_logic.evaluate_and_execute_scripts(0.0);
    assert_eq!(
        game_logic.view.session_view.impulse.intensity, 3.,
        "drained fallback never reapplies"
    );
}

#[test]
fn camera_add_shaker_requests_are_drained_for_engine() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_add_shaker(CameraAddShakerRequest {
            position: Vec3::new(10.0, 4.0, 20.0),
            amplitude: 3.5,
            duration_seconds: 2.0,
            radius: 120.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    let shakers = game_logic.take_camera_add_shaker_requests();
    assert_eq!(shakers.len(), 1);
    assert_eq!(shakers[0].position, Vec3::new(10.0, 4.0, 20.0));
    assert!((shakers[0].amplitude - 3.5).abs() < f32::EPSILON);
    assert!((shakers[0].duration_seconds - 2.0).abs() < f32::EPSILON);
    assert!((shakers[0].radius - 120.0).abs() < f32::EPSILON);
    assert!(
        game_logic.take_camera_add_shaker_requests().is_empty(),
        "camera shaker queue should be drained after take"
    );
}

#[test]
fn camera_slave_mode_enable_and_disable_requests_are_drained_for_engine() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_slave_mode_enable(CameraSlaveModeRequest {
            thing_template_name: "CineRig".to_string(),
            bone_name: "Bone01".to_string(),
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    let enable = game_logic
        .take_camera_slave_mode_enable_request()
        .expect("slave mode enable should be forwarded");
    assert_eq!(enable.thing_template_name, "CineRig");
    assert_eq!(enable.bone_name, "Bone01");
    assert!(
        !game_logic.take_camera_slave_mode_disable_request(),
        "enable should not set disable flag"
    );

    game_logic.scenario.scripting.mission_scripts.push_camera_slave_mode_disable();
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        game_logic.take_camera_slave_mode_disable_request(),
        "disable should set disable flag"
    );
    assert!(
        game_logic.take_camera_slave_mode_enable_request().is_none(),
        "disable should clear pending enable request"
    );
}

fn admit_camera_home_terrain(game_logic: &mut GameLogic) {
    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.heightmap = vec![0; 64 * 64];
    game_logic
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .map_state_mut().admit_geometry(map).unwrap();
}

#[test]
fn camera_move_home_prefers_local_command_center() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    // LookAt uses actual receiving terrain. Cached host bounds deliberately
    // differ; target selection must not clip an interior Home against them.
    game_logic.override_world_size(1024., 1024.);
    admit_camera_home_terrain(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_command_center_template(&mut game_logic);
    game_logic.objects.clear();

    game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(80.0, 0.0, 90.0))
        .expect("fallback structure should exist");
    game_logic
        .create_object("TestCommandCenter", Team::USA, Vec3::new(320.0, 0.0, 410.0))
        .expect("command center should exist");

    game_logic.scenario.scripting.mission_scripts.push_camera_move_home();
    game_logic.evaluate_and_execute_scripts(0.0);

    let focus = game_logic
        .take_camera_focus_request()
        .expect("camera move home should produce focus request");
    assert_eq!(game_logic.view.session_view.target, focus);
    assert_eq!(focus, Vec3::new(320.0, 0.0, 410.0));
}

#[test]
fn camera_move_home_falls_back_to_local_team_base() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    // LookAt uses actual receiving terrain. Cached host bounds deliberately
    // differ; target selection must not clip an interior Home against them.
    game_logic.override_world_size(1024., 1024.);
    admit_camera_home_terrain(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_structure_template(&mut game_logic);
    game_logic.objects.clear();

    game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(190.0, 0.0, 260.0))
        .expect("team base structure should exist");

    game_logic.scenario.scripting.mission_scripts.push_camera_move_home();
    game_logic.evaluate_and_execute_scripts(0.0);

    let focus = game_logic
        .take_camera_focus_request()
        .expect("camera move home should focus local team base");
    assert_eq!(game_logic.view.session_view.target, focus);
    assert_eq!(focus, Vec3::new(190.0, 0.0, 260.0));
}

#[test]
fn camera_move_home_without_local_player_is_noop() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    game_logic.roster.players.clear();

    game_logic.scenario.scripting.mission_scripts.push_camera_move_home();
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.take_camera_focus_request().is_none(),
        "camera move home should no-op when no local player exists"
    );
}
