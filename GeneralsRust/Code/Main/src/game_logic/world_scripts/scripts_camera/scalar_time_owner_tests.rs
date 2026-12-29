//! Actual authored script intake and receiving scalar time continuation.
use super::*;

#[test]
fn authored_scalar_rotation_final_speed_belongs_to_receiving_view() {
    let (mut first, first_id, _) = world(110.0);
    let (mut peer, peer_id, _) = world(210.0);
    assert_eq!(first_id, peer_id);
    let foreign_hooks = peer.scenario.scripting.mission_scripts.clone();
    let mut list = ScriptList::new();
    list.append_script(script(
        "ScalarSpeed",
        vec![
            reals(ScriptActionType::RotateCamera, &[0.25, 0.132, 0.0, 0.0]),
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[5]),
        ],
        true,
    ));
    let interpreter = run(&mut first, engine(foreign_hooks, list));
    assert_eq!(
        first.mission.script_view.visual_speed_multiplier, 1.0,
        "scalar rotation modifier changes its endpoint, not current view time"
    );
    assert_eq!(peer.mission.script_view.visual_speed_multiplier, 1.0);
    for expected in [2.0, 3.0, 4.0, 5.0] {
        first
            .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
            .unwrap();
        assert_eq!(
            first.mission.script_view.visual_speed_multiplier, expected,
            "rotation writes rounded eased time at the admitted scalar phase"
        );
        assert_eq!(
            peer.mission.script_view.visual_speed_multiplier, 1.0,
            "same-ID peer is not the camera multiplier owner"
        );
    }
    assert!(!first.view.session_view.camera.rotation_registers.active());
}

#[test]
fn authored_zoom_only_final_speed_is_immediate_and_does_not_ramp() {
    let (mut world, _, _) = world(110.0);
    let hooks = world.scenario.scripting.mission_scripts.clone();
    let mut list = ScriptList::new();
    list.append_script(script(
        "ZoomSpeed",
        vec![
            reals(ScriptActionType::ZoomCamera, &[0.8, 0.132, 0.0, 0.0]),
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[5]),
        ],
        true,
    ));
    let interpreter = run(&mut world, engine(hooks, list));
    assert_eq!(
        world.mission.script_view.visual_speed_multiplier, 5.0,
        "C++ final idle else belongs to rotation/path, not zoom/pitch flags"
    );
    for _ in 0..4 {
        world
            .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
            .unwrap();
        assert_eq!(
            world.mission.script_view.visual_speed_multiplier, 5.0,
            "zoomCameraOneFrame never consumes zcInfo time endpoints"
        );
    }
}

#[test]
fn authored_scalar_speed_save_continuation_and_peer_interleaving_are_independent() {
    let (mut source, source_id, _) = world(110.0);
    let (mut peer, peer_id, _) = world(210.0);
    assert_eq!(source_id, peer_id);
    let mut list = ScriptList::new();
    list.append_script(script(
        "SpeedSave",
        vec![
            reals(ScriptActionType::RotateCamera, &[0.25, 0.132, 0.0, 0.0]),
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[5]),
        ],
        true,
    ));
    let interpreter = run(&mut source, engine(peer.scenario.scripting.mission_scripts.clone(), list));
    for _ in 0..2 {
        source
            .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
            .unwrap();
    }
    assert_eq!(source.mission.script_view.visual_speed_multiplier, 3.0);
    let saved = source.capture_camera_continuation().unwrap();
    let (mut restored, restored_id, _) = world(110.0);
    assert_eq!(source_id, restored_id);
    restored
        .admit_camera_continuation(GameLogic::decode_camera_continuation(&saved).unwrap())
        .unwrap();
    // This is the camera companion continuation, not a full ScriptEngine save.
    // Each receiving world still supplies its own explicit interpreter loan.
    let restored_interpreter = engine(restored.scenario.scripting.mission_scripts.clone(), ScriptList::new());
    let mut peer_list = ScriptList::new();
    peer_list.append_script(script(
        "PeerOnly",
        vec![
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[9]),
            reals(ScriptActionType::RotateCamera, &[1.0, 0.132, 0.0, 0.0]),
        ],
        true,
    ));
    let peer_interpreter = run(&mut peer, engine(source.scenario.scripting.mission_scripts.clone(), peer_list));
    for expected in [4.0, 5.0] {
        peer.headless_camera_view_offer_with_interpreter(33, Some(peer_interpreter.interpreter()))
            .unwrap();
        source
            .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
            .unwrap();
        restored
            .headless_camera_view_offer_with_interpreter(33, Some(restored_interpreter.interpreter()))
            .unwrap();
        assert_eq!(source.mission.script_view.visual_speed_multiplier, expected);
        assert_eq!(restored.mission.script_view.visual_speed_multiplier, expected);
        assert_eq!(
            source.view.session_view.camera.camera_yaw_radians.to_bits(),
            restored.view.session_view.camera.camera_yaw_radians.to_bits()
        );
    }
    drop(peer);
    assert_eq!(
        source.mission.script_view.visual_speed_multiplier,
        restored.mission.script_view.visual_speed_multiplier
    );
    assert_eq!(
        source
            .view.session_view
            .camera
            .rotation_registers
            .scalar_target(),
        restored
            .view.session_view
            .camera
            .rotation_registers
            .scalar_target()
    );
}

#[test]
fn authored_waypoint_look_and_freeze_angle_keep_the_same_rotation_time_owner() {
    let (mut world, _, _) = world(110.0);
    *world.services.world_services.terrain().write().unwrap() = camera_terrain();
    let hooks = world.scenario.scripting.mission_scripts.clone();
    let mut list = ScriptList::new();
    list.append_script(script(
        "LookSpeed",
        vec![
            action(
                ScriptActionType::CameraLookTowardWaypoint,
                vec![
                    Parameter::with_string(ParameterType::Waypoint, "LookPoint".into()),
                    Parameter::with_real(ParameterType::Real, 0.132),
                    Parameter::with_real(ParameterType::Real, 0.0),
                    Parameter::with_real(ParameterType::Real, 0.0),
                    Parameter::with_int(ParameterType::Boolean, 0),
                ],
            ),
            Box::new(ScriptAction::new(ScriptActionType::CameraModFreezeAngle)),
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[5]),
        ],
        true,
    ));
    let interpreter = run(&mut world, engine(hooks, list));
    assert_eq!(world.mission.script_view.visual_speed_multiplier, 1.0);
    assert!(world.view.session_view.camera.rotation_registers.active());
    assert!(!world.view.session_view.camera.rotation_registers.is_tracking());
    let angle = world.view.session_view.camera.camera_yaw_radians.to_bits();
    for expected in [2.0, 3.0, 4.0, 5.0] {
        world
            .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
            .unwrap();
        assert_eq!(world.mission.script_view.visual_speed_multiplier, expected);
        assert_eq!(
            world.view.session_view.camera.camera_yaw_radians.to_bits(),
            angle
        );
    }
}

#[test]
fn authored_scalar_rotation_replaces_tracking_identity_before_continuation_capture() {
    let (mut world, _, _) = world(110.0);
    let mut tracking = ScriptList::new();
    tracking.append_script(script(
        "TrackingFirst",
        vec![action(
            ScriptActionType::CameraLookTowardObject,
            vec![
                Parameter::with_string(ParameterType::Unit, "FocusScout".into()),
                Parameter::with_real(ParameterType::Real, 1.0),
                Parameter::with_real(ParameterType::Real, 2.0),
                Parameter::with_real(ParameterType::Real, 0.0),
                Parameter::with_real(ParameterType::Real, 0.0),
            ],
        )],
        true,
    ));
    let hooks = world.scenario.scripting.mission_scripts.clone();
    run(&mut world, engine(hooks, tracking));
    assert!(world.view.session_view.camera.rotation_registers.is_tracking());
    let mut rotate = ScriptList::new();
    rotate.append_script(script(
        "ScalarSecond",
        vec![
            reals(ScriptActionType::RotateCamera, &[0.25, 0.132, 0.0, 0.0]),
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[5]),
        ],
        true,
    ));
    let hooks = world.scenario.scripting.mission_scripts.clone();
    let interpreter = run(&mut world, engine(hooks, rotate));
    assert!(!world.view.session_view.camera.rotation_registers.is_tracking());
    assert!(
        world
            .view.session_view
            .camera
            .rotation_registers
            .legacy_id()
            .is_none()
    );
    let saved = world.capture_camera_continuation().unwrap();
    GameLogic::decode_camera_continuation(&saved).unwrap();
    world
        .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
        .unwrap();
    assert_eq!(world.mission.script_view.visual_speed_multiplier, 2.0);
}

#[test]
fn authored_tracking_freeze_then_near_zero_look_retains_common_curve_and_union_projection() {
    let (mut owner, id, _) = world(110.);
    let (peer, peer_id, _) = world(210.);
    assert_eq!(id, peer_id);
    *owner.services.world_services.terrain().write().unwrap() = camera_terrain();
    owner.view.session_view.target = Vec3::new(410., 0., 430.);
    let mut tracking = ScriptList::new();
    tracking.append_script(script(
        "BeforeNearZero",
        vec![
            action(
                ScriptActionType::CameraLookTowardObject,
                vec![
                    Parameter::with_string(ParameterType::Unit, "FocusScout".into()),
                    Parameter::with_real(ParameterType::Real, 0.132),
                    Parameter::with_real(ParameterType::Real, 0.132),
                    Parameter::with_real(ParameterType::Real, 0.033),
                    Parameter::with_real(ParameterType::Real, 0.033),
                ],
            ),
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[31]),
        ],
        true,
    ));
    let interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), tracking));
    // Exercise an actual tracking offer before interpreting its target union.
    owner
        .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
        .unwrap();
    let cached = owner
        .view.session_view
        .camera
        .rotation_registers
        .cached_target()
        .unwrap();
    let timing = owner.view.session_view.camera.rotation;
    let frame = owner.view.session_view.camera.camera_yaw_frame;
    let mut near_zero = ScriptList::new();
    near_zero.append_script(script(
        "NearZeroAfterFreeze",
        vec![
            Box::new(ScriptAction::new(ScriptActionType::CameraModFreezeAngle)),
            action(
                ScriptActionType::CameraLookTowardWaypoint,
                vec![
                    Parameter::with_string(ParameterType::Waypoint, "LookPoint".into()),
                    Parameter::with_real(ParameterType::Real, 0.99),
                    Parameter::with_real(ParameterType::Real, 0.),
                    Parameter::with_real(ParameterType::Real, 0.),
                    Parameter::with_int(ParameterType::Boolean, 0),
                ],
            ),
        ],
        true,
    ));
    let foreign_before = peer.capture_camera_continuation().unwrap();
    let owner_interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), near_zero));
    assert_eq!(peer.capture_camera_continuation().unwrap(), foreign_before);
    assert!(!owner.view.session_view.camera.rotation_registers.is_tracking());
    assert!(
        owner
            .view.session_view
            .camera
            .rotation_registers
            .legacy_id()
            .is_none()
    );
    assert_eq!(
        owner
            .view.session_view
            .camera
            .rotation_registers
            .scalar_start()
            .unwrap_or(0.)
            .to_bits(),
        0,
        "freeze cleared the source ID, not the tracking variant"
    );
    assert_eq!(
        owner
            .view.session_view
            .camera
            .rotation_registers
            .scalar_target()
            .map(f32::to_bits),
        Some(cached.x.to_bits())
    );
    assert_eq!(owner.view.session_view.camera.camera_yaw_frame, frame);
    assert_eq!(owner.view.session_view.camera.rotation.turn_frames, 30);
    assert_eq!(owner.view.session_view.camera.rotation.time, timing.time);
    assert_eq!(
        owner
            .view.session_view
            .camera
            .rotation
            .duration_seconds()
            .to_bits(),
        timing.duration_seconds().to_bits()
    );
    let saved = owner.capture_camera_continuation().unwrap();
    let (mut receiving, _, _) = world(110.);
    receiving
        .admit_camera_continuation(GameLogic::decode_camera_continuation(&saved).unwrap())
        .unwrap();
    // This camera companion does not contain ScriptEngine state. Keep the
    // actual post-action interpreter for the source and give the restored
    // receiving world its own explicit interpreter, as required by the normal
    // checked View admission. No ambient interpreter or debug bypass is used.
    let receiving_interpreter = engine(receiving.scenario.scripting.mission_scripts.clone(), ScriptList::new());
    for _ in 0..3 {
        owner
            .headless_camera_view_offer_with_interpreter(33, Some(owner_interpreter.interpreter()))
            .unwrap();
        receiving
            .headless_camera_view_offer_with_interpreter(33, Some(receiving_interpreter.interpreter()))
            .unwrap();
        assert_eq!(
            owner.capture_camera_continuation().unwrap(),
            receiving.capture_camera_continuation().unwrap()
        );
    }
}

#[test]
fn authored_tracking_negative_multiplier_uses_original_nearest_rounding_on_live_target() {
    let (mut owner, owner_id, _) = world(110.);
    let (mut peer, peer_id, _) = world(210.);
    assert_eq!(owner_id, peer_id);
    owner.mission.script_view.visual_speed_multiplier = 5.;
    owner.view.session_view.target = Vec3::ZERO;
    let peer_before = peer.capture_camera_continuation().unwrap();
    let mut list = ScriptList::new();
    list.append_script(script(
        "TrackingNegativeMultiplier",
        vec![
            action(
                ScriptActionType::CameraLookTowardObject,
                vec![
                    Parameter::with_string(ParameterType::Unit, "FocusScout".into()),
                    Parameter::with_real(ParameterType::Real, 0.066),
                    Parameter::with_real(ParameterType::Real, 0.),
                    Parameter::with_real(ParameterType::Real, 0.),
                    Parameter::with_real(ParameterType::Real, 0.),
                ],
            ),
            ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[2]),
        ],
        true,
    ));
    let interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), list));
    assert_eq!(
        owner.mission.script_view.visual_speed_multiplier, 5.,
        "authored modifier changes the tracking endpoint, not current time"
    );
    assert_eq!(owner.view.session_view.camera.rotation.turn_frames, 2);
    assert_eq!(owner.view.session_view.camera.rotation.time.start, 5);
    assert_eq!(owner.view.session_view.camera.rotation.time.end, 2);
    assert_eq!(
        owner.view.session_view.camera.rotation_registers.legacy_id(),
        Some(owner_id.0)
    );
    assert_eq!(owner.view.session_view.camera.camera_yaw_frame, 0);
    let angle_before = owner.view.session_view.camera.camera_yaw_radians;
    let first_target = Vec3::new(100., 15., 0.);
    owner.set_fixture_object_position(owner_id, first_target);
    peer.set_fixture_object_position(peer_id, Vec3::new(0., 25., 100.));
    owner
        .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
        .unwrap();
    assert_eq!(owner.view.session_view.camera.camera_yaw_frame, 1);
    assert_eq!(
        owner
            .view.session_view
            .camera
            .rotation_registers
            .cached_target()
            .unwrap(),
        first_target
    );
    assert_ne!(
        owner.view.session_view.camera.camera_yaw_radians.to_bits(),
        angle_before.to_bits()
    );
    assert!(owner.view.session_view.camera.rotation_registers.active());
    // Original BaseType fast_float_floor under GameLogic's RC_NEAR:
    // delta=-3 * 0.5=-1.5; float(0.5+delta)=-1; subtract almost1 rounds
    // to-2, then truncation gives-2, so the first view multiplier is5-2=3.
    // The removed f64 mathematical floor path incorrectly yielded4 here.
    assert_eq!(owner.mission.script_view.visual_speed_multiplier, 3.);
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
    let second_target = Vec3::new(0., 15., 100.);
    owner.set_fixture_object_position(owner_id, second_target);
    owner
        .headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter()))
        .unwrap();
    assert_eq!(owner.view.session_view.camera.camera_yaw_frame, 2);
    assert_eq!(
        owner
            .view.session_view
            .camera
            .rotation_registers
            .cached_target()
            .unwrap(),
        second_target
    );
    assert_eq!(owner.mission.script_view.visual_speed_multiplier, 2.);
    assert!(!owner.view.session_view.camera.rotation_registers.active());
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
}

fn authored_waypoint_look(name: &str, seconds: f32) -> Box<ScriptAction> {
    action(
        ScriptActionType::CameraLookTowardWaypoint,
        vec![
            Parameter::with_string(ParameterType::Waypoint, name.into()),
            Parameter::with_real(ParameterType::Real, seconds),
            Parameter::with_real(ParameterType::Real, 0.),
            Parameter::with_real(ParameterType::Real, 0.),
            Parameter::with_int(ParameterType::Boolean, 0),
        ],
    )
}

#[test]
fn authored_look_retarget_restarts_receiving_curve_and_survives_continuation() {
    let (mut owner, _, _) = world(110.);
    let (mut peer, _, _) = world(210.);
    *owner.services.world_services.terrain().write().unwrap() = camera_terrain();
    owner.view.session_view.target = Vec3::new(100., 0., 100.);
    let peer_before = peer.capture_camera_continuation().unwrap();
    let mut first = ScriptList::new();
    first.append_script(script(
        "FirstLook",
        vec![authored_waypoint_look("CameraPoint", 0.132)],
        true,
    ));
    let interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), first));
    owner.headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter())).unwrap();
    owner.headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter())).unwrap();
    assert_eq!(owner.view.session_view.camera.camera_yaw_frame, 2);
    let start = owner.view.session_view.camera.camera_yaw_radians;
    let mut second = ScriptList::new();
    second.append_script(script(
        "RetargetLook",
        vec![authored_waypoint_look("LookPoint", 0.132)],
        true,
    ));
    owner.timing.frame += 1;
    let interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), second));
    let camera = &owner.view.session_view.camera;
    assert_eq!(camera.camera_yaw_frame, 0);
    assert_eq!(camera.rotation_registers.scalar_start().unwrap().to_bits(), start.to_bits());
    let end = camera.rotation_registers.scalar_target().unwrap();
    assert_ne!(start.to_bits(), end.to_bits());
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
    let saved = owner.capture_camera_continuation().unwrap();
    let (mut restored, _, _) = world(110.);
    restored.admit_camera_continuation(GameLogic::decode_camera_continuation(&saved).unwrap()).unwrap();
    let restored_interpreter = engine(restored.scenario.scripting.mission_scripts.clone(), ScriptList::new());
    for frame in 1..=4 {
        peer.headless_camera_view_offer(33).unwrap();
        owner.headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter())).unwrap();
        restored.headless_camera_view_offer_with_interpreter(33, Some(restored_interpreter.interpreter())).unwrap();
        let expected = start + (end - start) * (frame as f32 / 4.);
        assert!((owner.view.session_view.camera.camera_yaw_radians - expected).abs() < 0.00001);
        assert_eq!(owner.view.session_view.camera.camera_yaw_radians.to_bits(), restored.view.session_view.camera.camera_yaw_radians.to_bits());
        assert_eq!(owner.view.session_view.camera.rotation_registers.active(), frame < 4);
    }
}

#[test]
fn authored_zero_duration_look_waits_for_first_view_offer() {
    let (mut owner, _, _) = world(110.);
    let (peer, _, _) = world(210.);
    *owner.services.world_services.terrain().write().unwrap() = camera_terrain();
    owner.view.session_view.target = Vec3::new(310., 0., 330.);
    let before = owner.view.session_view.camera.camera_yaw_radians;
    let peer_before = peer.capture_camera_continuation().unwrap();
    let mut list = ScriptList::new();
    list.append_script(script("ImmediateLook", vec![authored_waypoint_look("LookPoint", 0.)], true));
    let interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), list));
    let camera = &owner.view.session_view.camera;
    let end = camera.rotation_registers.scalar_target().unwrap();
    assert_eq!(camera.camera_yaw_frame, 0);
    assert!(camera.rotation_registers.active());
    assert_eq!(camera.camera_yaw_radians.to_bits(), before.to_bits());
    owner.headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter())).unwrap();
    assert_eq!(owner.view.session_view.camera.camera_yaw_radians.to_bits(), end.to_bits());
    assert!(!owner.view.session_view.camera.rotation_registers.active());
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
}

#[test]
fn authored_path_look_changes_angles_without_restarting_path_clock() {
    let (mut owner, _, _) = world(110.);
    let (peer, _, _) = world(210.);
    *owner.services.world_services.terrain().write().unwrap() = camera_terrain();
    let mut first = ScriptList::new();
    first.append_script(script("PathBeforeLook", vec![action_move_for_modifier()], true));
    let interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), first));
    for _ in 0..3 {
        owner.headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter())).unwrap();
    }
    let motion = &owner.view.session_view.scripted.motion;
    assert!(motion.active);
    let elapsed = motion.elapsed_ms;
    let segment = motion.segment;
    let angles = motion.angles;
    let peer_before = peer.capture_camera_continuation().unwrap();
    let modifier = remaining_camera_actions(100.).into_iter()
        .find(|a| a.action_type == ScriptActionType::CameraModLookToward).unwrap();
    let mut second = ScriptList::new();
    second.append_script(script("PathLook", vec![modifier], true));
    owner.timing.frame += 1;
    let interpreter = run(&mut owner, engine(peer.scenario.scripting.mission_scripts.clone(), second));
    let motion = &owner.view.session_view.scripted.motion;
    assert!(motion.active);
    assert_eq!(motion.elapsed_ms, elapsed);
    assert_eq!(motion.segment, segment);
    assert_ne!(motion.angles, angles);
    assert!(!owner.view.session_view.camera.rotation_registers.active());
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
    owner.headless_camera_view_offer_with_interpreter(33, Some(interpreter.interpreter())).unwrap();
    assert!(owner.view.session_view.scripted.motion.elapsed_ms > elapsed);
}
