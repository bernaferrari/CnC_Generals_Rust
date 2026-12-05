use super::*;
#[test]
fn native_record_preserves_pending_snap() {
    let camera = super::super::tests::fixture();
    let mut record = with_completed_view(&camera, camera.completed_view(), None);
    assert!(!roundtrip_record(&record).unwrap().1.follow_snap_immediate);
    record.1.follow_snap_immediate = true;
    assert!(roundtrip_record(&record).unwrap().1.follow_snap_immediate);
}

#[test]
fn native_logic_pending_snap_disagreement_rejects_before_receiver_mutation() {
    let camera = super::super::tests::fixture();
    let mut native = with_completed_view(&camera, camera.completed_view(), None);
    native.1.follow_snap_immediate = true;
    let native = roundtrip_record(&native).unwrap();
    let world = crate::game_logic::GameLogic::new();
    let before = world.capture_camera_continuation().unwrap();
    let logic = crate::game_logic::GameLogic::decode_camera_continuation(&before).unwrap();
    assert!(
        native
            .validate_logic_continuation(&logic)
            .unwrap_err()
            .contains("pending follow snap")
    );
    assert_eq!(before, world.capture_camera_continuation().unwrap());
}
