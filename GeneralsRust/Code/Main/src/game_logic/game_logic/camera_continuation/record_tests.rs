use super::*;

#[test]
fn camera_record_is_self_contained_without_a_native_block_and_leaves_peer_unchanged() {
    let mut source = GameLogic::new();
    source.view.session_view.target = Vec3::new(31., 42., 53.);
    source.view.session_view.camera.camera_yaw_radians = 0.7;
    source.view.session_view.camera.rotation_registers.begin_scalar(
        source
            .view.session_view
            .camera
            .rotation_registers
            .scalar_start()
            .unwrap_or(0.),
        1.2,
    );
    source.view.session_view.camera.rotation_registers =
        crate::presentation_frame::camera::registers::RotationRegisters::import_v7_scalar(
            0.7,
            source
                .view.session_view
                .camera
                .rotation_registers
                .scalar_target(),
        );
    source.view.session_view.camera.rotation =
        crate::presentation_frame::camera::rotation::RotationTiming::historical(
            2.0,
            source.view.session_view.camera.rotation.ease_in(),
            source.view.session_view.camera.rotation.ease_out(),
            source.view.session_view.camera.rotation.time,
        );
    source.view.session_view.camera.camera_yaw_frame = 17;
    source
        .view.session_view
        .camera
        .native_camera
        .initialize_map(19., 380., 43., 12.);
    source
        .view.session_view
        .camera
        .native_camera
        .set_height(165., 20., 500.);
    source
        .view.session_view
        .camera
        .native_camera
        .set_adjustment_enabled(true);
    source.view.session_view.scripted.path_arrived = true;
    let peer = GameLogic::new();
    let peer_before = peer.capture_camera_continuation().unwrap();
    let current = source.capture_camera_continuation().unwrap();
    let state = GameLogic::decode_camera_continuation(&current).unwrap();
    assert!(!state.owned_follow_snap_immediate());
    let mut receiving = GameLogic::new();
    receiving.admit_camera_continuation(state).unwrap();
    assert_eq!(receiving.capture_camera_continuation().unwrap(), current);
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
    assert_eq!(
        receiving
            .view.session_view
            .camera
            .native_camera
            .basis_pitch_degrees(),
        43.
    );
    assert_eq!(
        receiving
            .view.session_view
            .camera
            .native_camera
            .basis_yaw_degrees(),
        12.
    );
    assert_eq!(receiving.view.session_view.camera.native_camera.desired(), 165.);
}

#[test]
fn camera_record_preserves_tracking_turn_hold_cache_and_actual_frame_future() {
    let mut source = GameLogic::new();
    source.view.session_view.camera.rotation.time =
        crate::presentation_frame::camera::rotation::RotationTime { start: 1, end: 3 };
    source
        .view.session_view
        .camera
        .rotation_registers
        .begin_tracking(42, 4);
    source
        .view.session_view
        .camera
        .rotation_registers
        .observe_tracking(Some(Vec3::new(80., 15., 120.)));
    // The object has disappeared; the original rotation retains its own last
    // target observation throughout the remaining turn and hold frames.
    source.view.session_view.camera.camera_yaw_radians = 0.2;
    source.view.session_view.camera.rotation =
        crate::presentation_frame::camera::rotation::RotationTiming::historical(
            0.099,
            source.view.session_view.camera.rotation.ease_in(),
            source.view.session_view.camera.rotation.ease_out(),
            source.view.session_view.camera.rotation.time,
        );
    source.view.session_view.camera.camera_yaw_frame = 2;
    source.view.session_view.scripted.script_camera_freeze_time = true;
    let bytes = source.capture_camera_continuation().unwrap();
    let state = GameLogic::decode_camera_continuation(&bytes).unwrap();
    let registers = crate::presentation_frame::camera::registers::RotationRegisters::restore(
        state.owned_rotation_registers().clone(),
    );
    assert_eq!(registers.hold_frames(), 4);
    assert_eq!(state.owned_rotation_timing().turn_frames, 3);
    let mut receiving = GameLogic::new();
    receiving.admit_camera_continuation(state).unwrap();
    for _ in 0..5 {
        source.headless_camera_view_offer(33).unwrap();
        receiving.headless_camera_view_offer(33).unwrap();
        assert_eq!(
            receiving.capture_camera_continuation().unwrap(),
            source.capture_camera_continuation().unwrap()
        );
    }
    assert_eq!(receiving.view.session_view.camera.camera_yaw_frame, 7);
    assert!(!receiving.view.session_view.camera.rotation_registers.active());
    assert!(!receiving.view.session_view.scripted.script_camera_freeze_time);
    assert_eq!(receiving.visual_speed_multiplier(), 3.);
    let tracking = &receiving.view.session_view.camera.rotation_registers;
    assert_eq!(tracking.cached_target().unwrap(), Vec3::new(80., 15., 120.));
    assert_eq!(tracking.hold_frames(), 4);
}

#[test]
fn camera_owner_reset_cancels_actual_scalar_and_tracking_flags_without_replacing_pose_hag() {
    let mut world = GameLogic::new();
    world.view.session_view.camera.camera_position = Vec3::new(15., 240., 17.);
    world
        .view.session_view
        .camera
        .native_camera
        .initialize_map(18., 350., 43., 12.);
    world
        .view.session_view
        .camera
        .native_camera
        .set_height(270., 40., 500.);
    world.view.session_view.camera.rotation_registers.begin_scalar(
        world
            .view.session_view
            .camera
            .rotation_registers
            .scalar_start()
            .unwrap_or(0.),
        0.7,
    );
    world.view.session_view.camera.camera_pitch_target = Some(1.2);
    world.view.session_view.camera.camera_zoom_target = Some(0.8);
    world.view.session_view.camera.rotation =
        crate::presentation_frame::camera::rotation::RotationTiming::milliseconds(
            99,
            0.,
            0.,
            crate::presentation_frame::camera::rotation::RotationTime { start: 1, end: 1 },
        );
    world
        .view.session_view
        .camera
        .rotation_registers
        .begin_tracking(42, 4);
    world
        .view.session_view
        .camera
        .rotation_registers
        .observe_tracking(Some(Vec3::new(80., 15., 120.)));
    let peer = GameLogic::new();
    let peer_before = peer.capture_camera_continuation().unwrap();
    let position = world.view.session_view.camera.camera_position;
    let view = world.view.session_view.camera.view_matrix;
    let projection = world.view.session_view.camera.projection_matrix;
    let hag = generals_save::codec::encode(
        &world
            .view.session_view
            .camera
            .native_camera
            .capture_continuation(),
    )
    .unwrap();
    world.reset();
    assert!(!world.view.session_view.camera.rotation_registers.active());
    assert!(world.view.session_view.camera.camera_zoom_target.is_none());
    assert!(world.view.session_view.camera.camera_pitch_target.is_none());
    assert!(world.view.session_view.camera.rotation_registers.is_tracking());
    assert_eq!(
        world.view.session_view.camera.rotation_registers.tracking_id(),
        Some(42)
    );
    assert_eq!(
        world.view.session_view.camera.rotation_registers.cached_target(),
        Some(Vec3::new(80., 15., 120.))
    );
    assert_eq!(
        world.view.session_view.camera.rotation_registers.hold_frames(),
        4
    );
    assert!(!world.view.session_view.scripted.motion.active);
    assert_eq!(world.view.session_view.camera.camera_position, position);
    assert_eq!(world.view.session_view.camera.view_matrix, view);
    assert_eq!(world.view.session_view.camera.projection_matrix, projection);
    assert_eq!(
        generals_save::codec::encode(
            &world
                .view.session_view
                .camera
                .native_camera
                .capture_continuation()
        )
        .unwrap(),
        hag
    );
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
}

#[test]
fn version_zero_camera_record_requires_target_and_rotation_timing() {
    let record = GameLogic::new()
        .capture_logic_camera_continuation()
        .unwrap();
    for field in ["target", "rotation_timing"] {
        let mut value = serde_json::to_value(&record).unwrap();
        value["owned_extras"].as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<LogicCameraContinuation>(value).is_err());
    }
}

#[path = "clip_record_tests.rs"]
mod clip_record_tests;
#[path = "constraint_record_tests.rs"]
mod constraint_record_tests;
#[path = "follow_snap_record_tests.rs"]
mod follow_snap_record_tests;
#[path = "rotation_register_record_tests.rs"]
mod rotation_register_record_tests;
#[path = "rotation_timing_record_tests.rs"]
mod rotation_timing_record_tests;
