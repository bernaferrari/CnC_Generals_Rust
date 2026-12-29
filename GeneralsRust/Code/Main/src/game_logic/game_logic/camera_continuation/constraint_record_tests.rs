use super::*;
#[test]
fn camera_record_restores_constraint_cache() {
    let mut world = GameLogic::new();
    world
        .view.session_view
        .camera
        .constraints
        .recalculate(Vec3::ZERO, Vec3::new(1000., 0., 900.), 37.)
        .unwrap();
    world.view.session_view.camera.camera_follow_snap_immediate = true;
    let bytes = world.capture_camera_continuation().unwrap();
    let saved = GameLogic::decode_camera_continuation(&bytes).unwrap();
    assert_eq!(
        saved.owned_constraints(),
        world.view.session_view.camera.constraints
    );
    let mut receiver = GameLogic::new();
    receiver.admit_camera_continuation(saved).unwrap();
    assert_eq!(receiver.capture_camera_continuation().unwrap(), bytes);
    let mut bad = world.capture_logic_camera_continuation().unwrap();
    let mut bytes = generals_save::codec::encode(&bad.owned_extras.constraints).unwrap();
    let len = bytes.len();
    bytes[len - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
    bad.owned_extras.constraints = generals_save::codec::decode_exact(&bytes).unwrap();
    assert!(bad.validate_archive().is_err());
}

fn invalidate_height_bounds(record: &mut LogicCameraContinuation) {
    let mut settings = serde_json::to_value(record.owned_extras.camera_settings).unwrap();
    settings["effective_max"] = serde_json::json!(-1.0);
    record.owned_extras.camera_settings = serde_json::from_value(settings).unwrap();
}

#[test]
fn invalid_captured_height_bounds_are_rejected_before_mutation() {
    let source = GameLogic::new();
    let mut detached = source.capture_logic_camera_continuation().unwrap();
    detached.pending_camera_focus = Some(Vec3::new(400., 500., 600.));
    invalidate_height_bounds(&mut detached);
    assert!(detached.validate_archive().is_err());
    let mut receiver = GameLogic::new();
    let peer = GameLogic::new();
    receiver
        .admit_camera_application_rules(
            crate::presentation_frame::camera::settings::CameraContentRules {
                min_camera_height: 100.,
                max_camera_height: 300.,
                ..Default::default()
            },
        )
        .unwrap();
    let before = receiver.capture_camera_continuation().unwrap();
    let peer_before = peer.capture_camera_continuation().unwrap();
    assert!(
        receiver
            .admit_camera_continuation(detached)
            .unwrap_err()
            .contains("invalid captured camera HAG bounds")
    );
    assert_eq!(before, receiver.capture_camera_continuation().unwrap());
    assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());
}

#[test]
fn snapshot_builder_camera_bounds_preflight_keeps_entire_persisted_owner_and_peer() {
    let source = GameLogic::new();
    let mut receiver = GameLogic::new();
    let peer = GameLogic::new();
    let rules = crate::presentation_frame::camera::settings::CameraContentRules {
        min_camera_height: 100.,
        max_camera_height: 300.,
        ..Default::default()
    };
    receiver.admit_camera_application_rules(rules).unwrap();
    receiver.set_current_frame(123); // Distinct real state exposes a late-only preflight.

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut incoming = builder.create_world_snapshot(&source).unwrap();
    let incoming_camera = &mut incoming.camera_continuation.as_mut().unwrap().logic;
    invalidate_height_bounds(incoming_camera);
    let before = builder.create_world_snapshot(&receiver).unwrap();
    let peer_before = builder.create_world_snapshot(&peer).unwrap();
    assert!(
        builder
            .restore_from_snapshot(&incoming, &mut receiver)
            .unwrap_err()
            .to_string()
            .contains("invalid captured camera HAG bounds")
    );
    let mut after = builder.create_world_snapshot(&receiver).unwrap();
    after.timestamp = before.timestamp;
    let mut peer_after = builder.create_world_snapshot(&peer).unwrap();
    peer_after.timestamp = peer_before.timestamp;
    assert_eq!(
        generals_save::codec::encode(&after).unwrap(),
        generals_save::codec::encode(&before).unwrap()
    );
    assert_eq!(
        generals_save::codec::encode(&peer_after).unwrap(),
        generals_save::codec::encode(&peer_before).unwrap()
    );
}
