use super::*;
#[test]
fn canonical_same_id_follow_resets_tether_and_stop_observes_new_script_lock() {
    let mut a = crate::game_logic::GameLogic::new();
    let mut peer = crate::game_logic::GameLogic::new();
    let id = crate::game_logic::ObjectId(42);
    a.set_camera_tether_object(id, true, 9.);
    peer.set_camera_tether_object(id, true, 7.);
    a.apply_session_control_op(crate::game_logic::SessionControlOp::SetCameraFollow {
        id: Some(id),
    })
    .unwrap();
    assert_eq!(a.camera_follow_object_id(), Some(id));
    assert_eq!(a.peek_camera_tether_play(), None);
    assert!(a.view.session_view.camera.camera_follow_snap_immediate);
    // A newly authored lock must be clearable even if the old frozen observation
    // was None. No residual ID gate participates in this receiving operation.
    a.set_camera_tether_object(id, false, 3.);
    a.apply_session_control_op(crate::game_logic::SessionControlOp::SetCameraFollow { id: None })
        .unwrap();
    assert_eq!(a.camera_follow_object_id(), None);
    assert_eq!(a.peek_camera_tether_play(), None);
    assert!(a.view.session_view.camera.camera_follow_snap_immediate);
    assert_eq!(peer.camera_follow_object_id(), Some(id));
    assert_eq!(peer.peek_camera_tether_play(), Some(7.));
}
#[test]
fn native_view_admission_preserves_the_logic_follow_target() {
    let mut camera = fixture();
    let mut world = crate::game_logic::GameLogic::new();
    let id = crate::game_logic::ObjectId(42);
    fixture_on_owner(&mut camera, &mut world);
    world.set_camera_tether_object(id, false, 9.);
    let native = roundtrip_record(&record_for_camera(&camera, &world.view.session_view.camera)).unwrap();
    native.0.admit_session_camera_fields(&mut world.view.session_view.camera);
    assert_eq!(world.camera_follow_object_id(), Some(id));
    assert_eq!(world.peek_camera_tether_play(), Some(9.));
}
