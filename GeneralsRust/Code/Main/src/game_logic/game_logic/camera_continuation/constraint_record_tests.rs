use super::*;
#[test]
fn camera_record_restores_constraint_cache() {
    let mut world = GameLogic::new();
    world
        .session_view
        .camera
        .constraints
        .recalculate(Vec3::ZERO, Vec3::new(1000., 0., 900.), 37.)
        .unwrap();
    world.session_view.camera.camera_follow_snap_immediate = true;
    let bytes = world.capture_camera_continuation().unwrap();
    let saved = GameLogic::decode_camera_continuation(&bytes).unwrap();
    assert_eq!(
        saved.owned_constraints(),
        world.session_view.camera.constraints
    );
    let mut receiver = GameLogic::new();
    receiver.admit_camera_continuation(saved).unwrap();
    assert_eq!(receiver.capture_camera_continuation().unwrap(), bytes);
    let mut bad = world.capture_logic_camera_continuation().unwrap();
    let mut bytes = bincode_legacy::serialize(&bad.owned_extras.constraints).unwrap();
    let len = bytes.len();
    bytes[len - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
    bad.owned_extras.constraints = bincode_legacy::deserialize(&bytes).unwrap();
    assert!(bad.validate_archive().is_err());
}

#[test]
fn finite_scale_overflow_is_rejected_by_receiving_admission_before_mutation() {
    let source = GameLogic::new();
    let mut detached = source.capture_logic_camera_continuation().unwrap();
    detached.script_default_camera_max_height = f32::MAX;
    detached.pending_camera_focus = Some(Vec3::new(400., 500., 600.));
    detached.owned_extras.camera_settings = None;
    detached.validate_archive().unwrap();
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
            .validate_camera_continuation_admission(&detached)
            .is_err()
    );
    assert!(
        receiver
            .admit_camera_continuation(detached)
            .unwrap_err()
            .contains("nonfinite effective camera default maximum")
    );
    assert_eq!(before, receiver.capture_camera_continuation().unwrap());
    assert_eq!(peer_before, peer.capture_camera_continuation().unwrap());
}

#[test]
fn snapshot_builder_camera_scale_overflow_preflight_keeps_entire_persisted_owner_and_peer() {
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
    incoming_camera.script_default_camera_max_height = f32::MAX;
    incoming_camera.owned_extras.camera_settings = None;
    let mut before = builder.create_world_snapshot(&receiver).unwrap();
    let mut peer_before = builder.create_world_snapshot(&peer).unwrap();
    assert!(
        builder
            .restore_from_snapshot(&incoming, &mut receiver)
            .unwrap_err()
            .to_string()
            .contains("nonfinite effective camera default maximum")
    );
    let mut after = builder.create_world_snapshot(&receiver).unwrap();
    after.timestamp = before.timestamp;
    let mut peer_after = builder.create_world_snapshot(&peer).unwrap();
    peer_after.timestamp = peer_before.timestamp;
    // Each capture allocates a new timer HashMap. Compare every key/value bit
    // before removing its arbitrary iteration order from the full byte check.
    for (before, after) in [
        (&mut before, &mut after),
        (&mut peer_before, &mut peer_after),
    ] {
        let timer_bits = |timers: &std::collections::BTreeMap<String, f32>| {
            timers
                .iter()
                .map(|(key, value)| (key.clone(), value.to_bits()))
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        assert_eq!(
            timer_bits(&before.global_ai_state.global_timers),
            timer_bits(&after.global_ai_state.global_timers)
        );
        before.global_ai_state.global_timers.clear();
        after.global_ai_state.global_timers.clear();
    }
    assert_eq!(
        bincode_legacy::serialize(&after).unwrap(),
        bincode_legacy::serialize(&before).unwrap()
    );
    assert_eq!(
        bincode_legacy::serialize(&peer_after).unwrap(),
        bincode_legacy::serialize(&peer_before).unwrap()
    );
}
