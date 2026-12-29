use super::*;

#[test]
fn camera_mod_final_look_toward_uses_remaining_script_camera_time() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic.start_camera_move_to(CameraMoveToRequest {
        position: Vec3::new(200.0, 0.0, 120.0),
        seconds: 4.0,
        camera_stutter_seconds: 0.0,
        ease_in_seconds: 0.0,
        ease_out_seconds: 0.0,
    });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_look_toward(CameraModFinalLookTowardRequest {
            position: Vec3::new(300.0, 0.0, 220.0),
        });

    game_logic.evaluate_and_execute_scripts(0.0);

    let motion = &game_logic.view.session_view.scripted.motion;
    assert!(motion.active);
    assert_eq!(motion.total_time_ms, 4000);
    assert_eq!(
        motion.elapsed_ms, 0,
        "authored modifier never advances the view clock"
    );
    assert_eq!(motion.angles[0].to_bits(), 0.0f32.to_bits());
    assert_eq!(motion.angles[1].to_bits(), 0.0f32.to_bits());
    let expected = (f64::from(100.0f32 / f64::from(20000.0f32).sqrt() as f32).acos() as f32)
        - std::f32::consts::FRAC_PI_2;
    assert_eq!(
        motion.angles[2].to_bits(),
        expected.to_bits(),
        "final look rewrites the terminal source angle table"
    );
    assert!(
        game_logic.take_camera_look_toward_request().is_none(),
        "path does not request a second yaw interpolation"
    );
    game_logic.headless_camera_view_offer(33).unwrap();
    assert_eq!(game_logic.view.session_view.scripted.motion.elapsed_ms, 33);
    assert!(game_logic.view.session_view.camera.camera_yaw_radians < 0.);
    assert!(!game_logic.view.session_view.camera.rotation_registers.active());
}

#[test]
fn camera_mod_look_toward_is_noop_without_active_move() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_look_toward(CameraModLookTowardRequest {
            position: Vec3::new(150.0, 0.0, 50.0),
        });

    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.take_camera_look_toward_request().is_none(),
        "C++ cameraModLookToward is a no-op unless a camera move/path is active"
    );
}

#[test]
fn camera_mod_look_toward_applies_during_active_move() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic.start_camera_move_to(CameraMoveToRequest {
        position: Vec3::new(200.0, 0.0, 120.0),
        seconds: 4.0,
        camera_stutter_seconds: 0.0,
        ease_in_seconds: 0.0,
        ease_out_seconds: 0.0,
    });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_look_toward(CameraModLookTowardRequest {
            position: Vec3::new(150.0, 0.0, 50.0),
        });

    game_logic.evaluate_and_execute_scripts(0.0);
    game_logic.headless_camera_view_offer(33).unwrap();

    let motion = &game_logic.view.session_view.scripted.motion;
    assert!(motion.active);
    assert_eq!(motion.elapsed_ms, 33);
    assert_eq!(motion.total_time_ms, 4000);
    assert!(
        game_logic.peek_pending_camera_look_toward().is_none(),
        "path mutates its canonical angle table"
    );
    let point = motion.points[motion.num_waypoints];
    let dx = 150. - point.x;
    let dy = 50. - point.y;
    let length = f64::from(dx * dx + dy * dy).sqrt() as f32;
    let mut angle = f64::from(dx / length).acos() as f32;
    if dy < 0. {
        angle = -angle;
    }
    angle -= std::f32::consts::FRAC_PI_2;
    while angle < -std::f32::consts::PI {
        angle += std::f32::consts::TAU;
    }
    assert_eq!(
        motion.angles[motion.num_waypoints].to_bits(),
        angle.to_bits()
    );
}

#[test]
fn camera_mod_freeze_time_applies_to_next_script_camera_move() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic.scenario.scripting.mission_scripts.push_camera_mod_freeze_time();
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        !game_logic.is_script_camera_time_frozen(),
        "freeze time should arm until a scripted camera move starts"
    );

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(200.0, 0.0, 120.0),
            seconds: 3.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        game_logic.is_script_camera_time_frozen(),
        "freeze time should be active during scripted camera movement"
    );

    for _ in 0..91 {
        game_logic.headless_camera_view_offer(33).unwrap();
    }
    assert!(
        !game_logic.is_script_camera_time_frozen(),
        "freeze time should clear once scripted camera movement ends"
    );
}

#[test]
fn camera_mod_freeze_time_marks_simulation_as_frozen() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    assert!(!game_logic.is_time_frozen_for_simulation());

    game_logic.scenario.scripting.mission_scripts.push_camera_mod_freeze_time();
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(120.0, 0.0, 60.0),
            seconds: 2.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(game_logic.is_script_camera_time_frozen());
    assert!(game_logic.is_time_frozen_for_simulation());
}

#[test]
fn camera_mod_freeze_time_and_finished_include_rotate_zoom_pitch() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic.scenario.scripting.mission_scripts.push_camera_mod_freeze_time();
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        !game_logic.is_script_camera_time_frozen(),
        "freeze time should not freeze sim until rotate/zoom/pitch starts"
    );
    assert!(game_logic.scenario.scripting.mission_scripts.is_camera_movement_finished());

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.5,
            duration_seconds: 1.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        game_logic.is_script_camera_time_frozen(),
        "FREEZE_TIME + ROTATE_CAMERA must freeze sim"
    );
    assert!(
        !game_logic.scenario.scripting.mission_scripts.is_camera_movement_finished(),
        "CAMERA_MOVEMENT_FINISHED must be false during rotate"
    );

    for _ in 0..30 {
        game_logic.headless_camera_view_offer(33).unwrap();
    }
    assert!(
        !game_logic.is_script_camera_time_frozen(),
        "freeze must clear when rotate finishes"
    );
    assert!(game_logic.scenario.scripting.mission_scripts.is_camera_movement_finished());

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_zoom(CameraZoomRequest {
            zoom: 1.1,
            duration_seconds: 0.5,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        !game_logic.scenario.scripting.mission_scripts.is_camera_movement_finished(),
        "CAMERA_MOVEMENT_FINISHED must be false during zoom"
    );
    for _ in 0..15 {
        game_logic.headless_camera_view_offer(33).unwrap();
    }
    assert!(game_logic.scenario.scripting.mission_scripts.is_camera_movement_finished());
}

#[test]
fn camera_look_toward_cancels_in_flight_move() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(200.0, 0.0, 120.0),
            seconds: 4.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(game_logic.script_camera_move_to_target().is_some());

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_look_toward_waypoint(CameraLookTowardWaypointRequest {
            position: Vec3::new(10.0, 0.0, 40.0),
            duration_seconds: 2.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
            reverse_rotation: false,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.script_camera_move_to_target().is_none(),
        "LOOK_TOWARD must cancel the in-flight MOVE_CAMERA_TO"
    );
    let look = game_logic
        .peek_pending_camera_look_toward()
        .cloned()
        .expect("look toward should remain queued");
    assert_eq!(look.position, Vec3::new(10.0, 0.0, 40.0));
    assert!(
        !game_logic.scenario.scripting.mission_scripts.is_camera_movement_finished(),
        "look-toward is a rotate and must keep movement unfinished"
    );

    game_logic.headless_camera_view_offer(33).unwrap();
    assert!(
        game_logic.script_camera_move_to_target().is_none(),
        "update must not revive the cancelled move"
    );
    let look = game_logic
        .peek_pending_camera_look_toward()
        .cloned()
        .expect("look toward must not be overwritten by travel look");
    assert_eq!(look.position, Vec3::new(10.0, 0.0, 40.0));
}

#[test]
fn camera_mod_final_zoom_uses_remaining_rotate_time() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.25,
            duration_seconds: 3.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_zoom(CameraModFinalZoomRequest {
            zoom: 0.8,
            ease_in: 0.0,
            ease_out: 0.0,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_pitch(CameraModFinalPitchRequest {
            pitch: 1.1,
            ease_in: 0.0,
            ease_out: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    let remaining = game_logic.script_camera_remaining_seconds();
    assert!(
        (remaining - 2.97).abs() < 0.001,
        "standalone ROTATE_CAMERA remaining must be the rotate duration, got {remaining}"
    );
    let zoom = game_logic
        .peek_pending_camera_zoom()
        .cloned()
        .expect("mod final zoom should ease, not snap");
    assert!(
        (zoom.duration_seconds - 2.97).abs() < 0.001,
        "CAMERA_MOD_SET_FINAL_ZOOM must use remaining rotate time, got {}",
        zoom.duration_seconds
    );
    let pitch = game_logic
        .peek_pending_camera_pitch()
        .cloned()
        .expect("mod final pitch should ease, not snap");
    assert!(
        (pitch.duration_seconds - 2.97).abs() < 0.001,
        "CAMERA_MOD_SET_FINAL_PITCH must use remaining rotate time, got {}",
        pitch.duration_seconds
    );
}

#[test]
fn camera_mod_final_zoom_idle_is_noop() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_zoom(CameraModFinalZoomRequest {
            zoom: 0.8,
            ease_in: 0.0,
            ease_out: 0.0,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_pitch(CameraModFinalPitchRequest {
            pitch: 1.1,
            ease_in: 0.0,
            ease_out: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.peek_pending_camera_zoom().is_none(),
        "idle CAMERA_MOD_SET_FINAL_ZOOM must not snap zoom"
    );
    assert!(
        game_logic.peek_pending_camera_pitch().is_none(),
        "idle CAMERA_MOD_SET_FINAL_PITCH must not snap pitch"
    );
}

#[test]
fn projectiles_step_inside_game_logic_update() {
    // Engine mid-frame dual CombatSystem removed; drain+step is in update_simulation.
    let mut logic = GameLogic::new();
    let shooter = ObjectId(1);
    let target = ObjectId(2);
    let mut s = Object::new_simple(
        shooter,
        crate::game_logic::ObjectType::Infantry,
        "AmericaRanger".to_string(),
    );
    s.set_position(glam::Vec3::ZERO);
    let mut t = Object::new_simple(
        target,
        crate::game_logic::ObjectType::Infantry,
        "GLARebel".to_string(),
    );
    t.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
    let hp_before = t.active_body_ledger.health.current;
    logic.objects.insert(shooter, s);
    logic.objects.insert(target, t);

    crate::game_logic::combat::queue_projectile(&mut logic.weapons.combat_system, crate::game_logic::combat::PendingProjectile {
        shooter_id: shooter,
        shooter_pos: glam::Vec3::ZERO,
        self_damage_position: None,
        selected_weapon_is_laser: false,
        stream_binding: None,
        source_context: None,
        target_id: Some(target),
        target_pos: Some(glam::Vec3::new(5.0, 0.0, 0.0)),
        damage: 25.0,
        speed: 1000.0,
        speed_unit: crate::game_logic::combat::ProjectileSpeedUnit::DistancePerSecond,
        splash_radius: 0.0,
        is_homing: false,
        damage_type: crate::game_logic::combat::DamageType::Bullet,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        projectile_object_name: String::new(),
        projectile_lifecycle: None,
        fire_fx_name: String::new(),
        fire_ocl_name: String::new(),
        detonation_fx_name: String::new(),
        detonation_ocl_name: String::new(),
        exhaust_name: String::new(),
        secondary_damage: 0.0,
        secondary_damage_radius: 0.0,
        shock_wave_amount: 0.0,
        shock_wave_radius: 0.0,
        shock_wave_taper_off: 0.0,
        radius_damage_angle: std::f32::consts::PI,
        radius_damage_affects:
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
        projectile_collides: crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT,
        scatter_radius: 0.0,
        scatter_table_offset: None,
        min_weapon_speed: 0.0,
        scale_weapon_speed: false,
        attack_range: 0.0,
        min_attack_range: 0.0,
        historic_weapon_key: String::new(),
        damage_status_type: None,
        historic_bonus_time_frames: 0,
        historic_bonus_count: 0,
        historic_bonus_radius: 0.0,
        historic_bonus_weapon: String::new(),
        die_on_detonate: false,
    });

    // One fixed step runs drain + projectile update.
    logic.update_simulation(LOGIC_FRAME_TIMESTEP);

    let snapped = logic.combat_system().projectile_count();
    let hp_after = logic
        .objects
        .get(&target)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    // Either still in-flight on host combat system or already applied damage.
    assert!(
        snapped > 0 || hp_after < hp_before,
        "expected projectile retained or damage applied; count={snapped} hp {hp_before}->{hp_after}"
    );
}

#[test]
fn path_follow_owned_by_update_movement_single_step() {
    // Engine mid-frame PathfindingSystem::move_unit_along_path was removed.
    // Path following is sole ownership of GameLogic::update_movement.
    // This unit test exercises the host integrator; GameWorld authority is off.
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let id = logic
        .create_object("TestTank", Team::USA, Vec3::ZERO)
        .expect("tank with an admitted locomotor");
    let start = glam::Vec3::new(0.0, 0.0, 0.0);
    {
        // The AI's path request leaves the cursor on the first goal node and
        // the locomotor goal at that node (AIPathfind.cpp:9060 keeps the source).
        let obj = logic.host_object_mut(id).expect("tank");
        obj.movement.set_path_coords(vec![
            start,
            glam::Vec3::new(100.0, 0.0, 0.0),
            glam::Vec3::new(200.0, 0.0, 0.0),
        ]);
        obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1);
        obj.movement.target_position = obj.movement.current_path_position();
    }

    logic.update_movement_for_test(&[id], LOGIC_FRAME_TIMESTEP);

    let after = logic.host_object(id).expect("obj").get_position();
    let dist = (after - start).length();
    // The Locomotor owns speed and acceleration: one frame from rest moves the
    // unit forward by a small step (Crusader tops out near 1 unit per frame).
    assert!(
        dist > 0.0 && dist < 2.5,
        "expected a single locomotor-limited step, got dist={dist} pos={after:?}"
    );
    let movement = &logic.host_object(id).unwrap().movement;
    assert_eq!(
        movement.path.cursor_ordinal(&movement.path_cursor),
        1,
        "should not skip waypoints in one frame"
    );
}

#[test]
fn camera_mod_freeze_time_blocks_simulation_movement_updates() {
    // C++ registerObject starts sleepy updates at frame1 when admitted at frame0.
    // Warm the driving instance normally before measuring one movement frame.
    let mut baseline = GameLogic::new();
    ensure_test_tank_template(&mut baseline);
    let baseline_unit = baseline
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("baseline unit should be created");
    baseline.update_with_dt_budget(LOGIC_FRAME_TIMESTEP, 1);
    assert_eq!(
        baseline.timing.frame, 1,
        "warm-up must advance the actual initial frame"
    );
    assert_eq!(baseline.fixed_step_diagnostics().steps_run, 1);
    assert!(baseline.unit_command_move_to(baseline_unit, Vec3::new(120.0, 0.0, 0.0)));
    {
        let obj = baseline
            .host_object_mut(baseline_unit)
            .expect("baseline unit should exist");
        obj.movement.max_speed = 60.0;
        obj.movement.acceleration = 3600.0;
    }
    let baseline_before = baseline
        .host_object(baseline_unit)
        .expect("baseline unit should exist")
        .get_position();
    let baseline_frame = baseline.timing.frame;
    // A tank takes a moment to turn and pick up speed.
    for step in 1..=15 {
        baseline.update_with_dt_budget(LOGIC_FRAME_TIMESTEP, 1);
        assert_eq!(baseline.timing.frame, baseline_frame + step);
        assert_eq!(baseline.fixed_step_diagnostics().steps_run, 1);
        assert_eq!(baseline.fixed_step_diagnostics().frozen_steps, 0);
    }
    let baseline_after = baseline
        .host_object(baseline_unit)
        .expect("baseline unit should exist")
        .get_position();
    assert!(
        baseline_after.distance(baseline_before) > 0.5,
        "baseline simulation should advance movement when not frozen"
    );

    let mut frozen = GameLogic::new();
    frozen.scenario.scripts_loaded = true;
    ensure_test_tank_template(&mut frozen);
    let frozen_unit = frozen
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("frozen unit should be created");
    frozen.update_with_dt_budget(LOGIC_FRAME_TIMESTEP, 1);
    assert_eq!(
        frozen.timing.frame, 1,
        "warm-up must advance the actual initial frame"
    );
    assert_eq!(frozen.fixed_step_diagnostics().steps_run, 1);
    assert!(frozen.unit_command_move_to(frozen_unit, Vec3::new(120.0, 0.0, 0.0)));
    {
        let obj = frozen
            .host_object_mut(frozen_unit)
            .expect("frozen unit should exist");
        obj.movement.max_speed = 60.0;
        obj.movement.acceleration = 3600.0;
    }

    frozen.scenario.scripting.mission_scripts.push_camera_mod_freeze_time();
    frozen
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(220.0, 0.0, 120.0),
            seconds: 2.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    frozen.evaluate_and_execute_scripts(0.0);
    assert!(frozen.is_time_frozen_for_simulation());

    let frozen_before = frozen
        .host_object(frozen_unit)
        .expect("frozen unit should exist")
        .get_position();
    let frozen_frame = frozen.timing.frame;
    let frozen_time = frozen.get_total_play_time();
    // A full fixed step exercises GameLogic's early-script/freeze return;
    // a half-step could leave pose unchanged without reaching that boundary.
    for _ in 0..15 {
        frozen.update_with_dt_budget(LOGIC_FRAME_TIMESTEP, 1);
        assert_eq!(frozen.fixed_step_diagnostics().frozen_steps, 1);
        assert_eq!(frozen.fixed_step_diagnostics().steps_run, 0);
        assert_eq!(frozen.timing.frame, frozen_frame);
    }
    assert_eq!(frozen.get_total_play_time(), frozen_time);
    let frozen_after = frozen
        .host_object(frozen_unit)
        .expect("frozen unit should exist")
        .get_position();
    assert!(
        frozen_after.distance(frozen_before) < 0.001,
        "movement should not advance while camera freeze-time is active"
    );
}

#[test]
fn camera_mod_freeze_angle_is_noop_without_active_move() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic.scenario.scripting.mission_scripts.push_camera_mod_freeze_angle();
    game_logic.evaluate_and_execute_scripts(0.0);

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.25,
            duration_seconds: 1.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    let rotate = game_logic
        .take_camera_rotate_request()
        .expect("later ROTATE_CAMERA must replace after a no-op FREEZE_ANGLE");
    assert!((rotate.rotations - 0.25).abs() < f32::EPSILON);
}

#[test]
fn camera_mod_freeze_angle_pins_move_but_later_rotate_applies() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(180.0, 0.0, 90.0),
            seconds: 2.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.scenario.scripting.mission_scripts.push_camera_mod_freeze_angle();
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.is_script_camera_angle_frozen(),
        "freeze angle should pin the in-flight move"
    );
    assert!(
        game_logic.take_camera_look_toward_request().is_none(),
        "freeze angle should not emit travel look-toward"
    );

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.5,
            duration_seconds: 1.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        game_logic.take_camera_rotate_request().is_some(),
        "later ROTATE_CAMERA replaces the animation even while the move is frozen"
    );
}

#[test]
fn camera_mod_freeze_angle_pins_in_flight_rotate() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.5,
            duration_seconds: 2.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    for _ in 0..10 {
        game_logic.headless_camera_view_offer(33).unwrap();
    }
    let pinned = game_logic.view.session_view.camera.camera_yaw_radians;
    assert_ne!(pinned.to_bits(), 0.0f32.to_bits());
    game_logic.scenario.scripting.mission_scripts.push_camera_mod_freeze_angle();
    game_logic.evaluate_and_execute_scripts(0.0);
    let camera = &game_logic.view.session_view.camera;
    assert_eq!(
        camera
            .rotation_registers
            .scalar_start()
            .unwrap_or(0.)
            .to_bits(),
        pinned.to_bits()
    );
    assert_eq!(camera.rotation_registers.scalar_target(), Some(pinned));
    assert_eq!(camera.rotation.duration_seconds(), 2.);
    assert_eq!(
        camera.camera_yaw_frame, 10,
        "freeze retains the original rotation clock"
    );
    for _ in 0..49 {
        game_logic.headless_camera_view_offer(33).unwrap();
    }
    assert_eq!(
        game_logic
            .view.session_view
            .camera
            .rotation_registers
            .scalar_target(),
        Some(pinned)
    );
    assert_eq!(
        game_logic.view.session_view.camera.camera_yaw_radians.to_bits(),
        pinned.to_bits()
    );
    game_logic.headless_camera_view_offer(33).unwrap();
    assert!(!game_logic.view.session_view.camera.rotation_registers.active());
    assert_eq!(
        game_logic.view.session_view.camera.camera_yaw_radians.to_bits(),
        pinned.to_bits()
    );
}

#[test]
fn script_reset_camera_animates_zoom_pitch_and_yaw() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_reset(CameraResetRequest {
            position: Vec3::new(100.0, 0.0, 80.0),
            duration_seconds: 2.5,
            ease_in_seconds: 0.4,
            ease_out_seconds: 0.6,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(game_logic.peek_pending_camera_zoom_reset());
    assert!(
        (game_logic.peek_pending_camera_zoom_reset_duration() - 2.5).abs() < 0.001,
        "RESET_CAMERA must keep the script duration for zoom/pitch/yaw"
    );
    assert_eq!(game_logic.peek_pending_camera_zoom_reset_ease(), (0.4, 0.6));
}

#[test]
fn camera_setup_cancels_in_flight_move() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(200.0, 0.0, 120.0),
            seconds: 4.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(game_logic.script_camera_move_to_target().is_some());

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_setup(CameraSetupRequest {
            position: Vec3::new(10.0, 0.0, 20.0),
            zoom: 0.7,
            pitch: 0.4,
            look_toward: Vec3::new(30.0, 0.0, 40.0),
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    let motion = &game_logic.view.session_view.scripted.motion;
    assert!(
        motion.active,
        "Setup replaces prior path with its instantaneous original motion"
    );
    assert_eq!(motion.total_time_ms, 0);
    assert_eq!(motion.points[2].world(), Vec3::new(10., 0., 20.));
    assert!(game_logic.peek_pending_camera_look_toward().is_none());
    assert_eq!(
        game_logic.view.session_view.camera.camera_pitch_target,
        Some(0.4)
    );
    game_logic.headless_camera_view_offer(33).unwrap();
    assert!(!game_logic.view.session_view.scripted.motion.active);
    assert_eq!(game_logic.view.session_view.target, Vec3::new(10., 0., 20.));
    assert!(game_logic.peek_pending_camera_look_toward().is_none());
}

#[test]
fn reset_camera_clears_stale_rotate() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.5,
            duration_seconds: 3.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(game_logic.peek_pending_camera_rotate().is_some());

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_reset(CameraResetRequest {
            position: Vec3::new(100.0, 0.0, 80.0),
            duration_seconds: 2.5,
            ease_in_seconds: 0.4,
            ease_out_seconds: 0.6,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        game_logic.peek_pending_camera_rotate().is_none(),
        "RESET_CAMERA must drop the stale ROTATE_CAMERA"
    );
    assert!(game_logic.peek_pending_camera_zoom_reset());
    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
    assert!(
        frame.camera.rotate.is_none(),
        "RESET_CAMERA must not leave ROTATE_CAMERA on the presentation frame"
    );
    assert!(frame.camera.zoom_reset);
}

#[test]
fn camera_mod_final_zoom_pitch_idle_is_noop() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_zoom(CameraModFinalZoomRequest {
            zoom: 0.8,
            ease_in: 0.0,
            ease_out: 0.0,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_pitch(CameraModFinalPitchRequest {
            pitch: 1.1,
            ease_in: 0.0,
            ease_out: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        game_logic.peek_pending_camera_zoom().is_none(),
        "idle CAMERA_MOD_SET_FINAL_ZOOM must not snap zoom"
    );
    assert!(
        game_logic.peek_pending_camera_pitch().is_none(),
        "idle CAMERA_MOD_SET_FINAL_PITCH must not snap pitch"
    );
}

#[test]
fn camera_mod_freeze_angle_pins_already_queued_rotate() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.5,
            duration_seconds: 2.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    game_logic.evaluate_and_execute_scripts(0.0);
    assert!(
        game_logic
            .peek_pending_camera_rotate()
            .is_some_and(|r| (r.rotations - 0.5).abs() < f32::EPSILON)
    );

    game_logic.scenario.scripting.mission_scripts.push_camera_mod_freeze_angle();
    game_logic.evaluate_and_execute_scripts(0.0);
    let camera = &game_logic.view.session_view.camera;
    assert_eq!(
        camera
            .rotation_registers
            .scalar_start()
            .unwrap_or(0.)
            .to_bits(),
        camera.camera_yaw_radians.to_bits()
    );
    assert_eq!(
        camera.rotation_registers.scalar_target(),
        Some(camera.camera_yaw_radians)
    );
    assert_eq!(camera.rotation.duration_seconds(), 2.);
    assert_eq!(camera.camera_yaw_frame, 0);
    let pinned = camera.camera_yaw_radians;
    for _ in 0..59 {
        game_logic.headless_camera_view_offer(33).unwrap();
    }
    assert_eq!(
        game_logic
            .view.session_view
            .camera
            .rotation_registers
            .scalar_target(),
        Some(pinned)
    );
    assert_eq!(
        game_logic.view.session_view.camera.camera_yaw_radians.to_bits(),
        pinned.to_bits()
    );
    game_logic.headless_camera_view_offer(33).unwrap();
    assert!(!game_logic.view.session_view.camera.rotation_registers.active());
    assert_eq!(
        game_logic.view.session_view.camera.camera_yaw_radians.to_bits(),
        pinned.to_bits()
    );
}

#[test]
fn script_zoom_pitch_rotate_preserve_ease_on_presentation_frame() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_zoom(CameraZoomRequest {
            zoom: 1.2,
            duration_seconds: 2.0,
            ease_in_seconds: 0.3,
            ease_out_seconds: 0.5,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_pitch(CameraPitchRequest {
            pitch: 0.8,
            duration_seconds: 1.5,
            ease_in_seconds: 0.2,
            ease_out_seconds: 0.4,
        });
    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_rotate(CameraRotateRequest {
            rotations: 0.25,
            duration_seconds: 3.0,
            ease_in_seconds: 0.1,
            ease_out_seconds: 0.2,
        });
    game_logic.evaluate_and_execute_scripts(0.0);

    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
    assert_eq!(frame.camera.zoom, Some((1.2, 2.0)));
    assert_eq!(frame.camera.zoom_ease, (0.3, 0.5));
    assert_eq!(frame.camera.pitch, Some((0.8, 1.5)));
    assert_eq!(frame.camera.pitch_ease, (0.2, 0.4));
    assert_eq!(frame.camera.rotate, Some((0.25, 3.0)));
    assert_eq!(frame.camera.rotate_ease, (0.1, 0.2));
}

#[test]
fn camera_mod_final_speed_multiplier_applies_to_next_script_camera_move() {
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
    for _ in 0..60 {
        baseline.headless_camera_view_offer(33).unwrap();
    }
    let baseline_remaining = baseline.script_camera_remaining_seconds();

    let mut modified = GameLogic::new();
    modified.scenario.scripts_loaded = true;
    modified
        .scenario.scripting.mission_scripts
        .push_camera_mod_final_speed_multiplier(CameraModFinalSpeedMultiplierRequest {
            multiplier: 4,
        });
    modified.evaluate_and_execute_scripts(0.0);
    modified
        .scenario.scripting.mission_scripts
        .push_camera_move_to(CameraMoveToRequest {
            position: Vec3::new(300.0, 0.0, 200.0),
            seconds: 6.0,
            camera_stutter_seconds: 0.0,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    modified.evaluate_and_execute_scripts(0.0);
    for _ in 0..60 {
        modified.headless_camera_view_offer(33).unwrap();
    }
    let modified_remaining = modified.script_camera_remaining_seconds();

    assert_eq!(
        modified_remaining, baseline_remaining,
        "CPP modifier changes client time multiplier, not path elapsed per admitted view"
    );
    assert_eq!(modified.visual_speed_multiplier(), 4.);
    assert_eq!(modified.view.session_view.scripted.motion.time_multipliers[2], 4);
}

#[test]
fn camera_mod_rolling_average_idle_does_not_arm_next_path() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_rolling_average(CameraModRollingAverageRequest { frames: 7 });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert!(
        !game_logic.script_camera_path_active(),
        "idle CAMERA_MOD_SET_ROLLING_AVERAGE must not start a path"
    );

    // C++ setupWaypointPath hard-resets rollingAverageFrames=1. A later path
    // must start unsmoothed even if an idle request already ran.
    game_logic.install_script_camera_path_for_test();
    assert_eq!(
        game_logic.script_camera_path_rolling_average_frames(),
        Some(1)
    );
}

#[test]
fn camera_mod_rolling_average_applies_to_in_flight_path() {
    let mut game_logic = GameLogic::new();
    game_logic.scenario.scripts_loaded = true;
    game_logic.install_script_camera_path_for_test();

    game_logic
        .scenario.scripting.mission_scripts
        .push_camera_mod_rolling_average(CameraModRollingAverageRequest { frames: 7 });
    game_logic.evaluate_and_execute_scripts(0.0);

    assert_eq!(
        game_logic.script_camera_path_rolling_average_frames(),
        Some(7)
    );
}
