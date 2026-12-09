use super::*;
#[test]
fn native_record_preserves_cached_constraint_and_pending_snap() {
    let camera = super::super::tests::fixture();
    let mut cache = crate::presentation_frame::camera::constraints::CameraConstraints::default();
    cache
        .recalculate(Vec3::ZERO, Vec3::new(1000., 0., 800.), 37.)
        .unwrap();
    let mut record = with_completed_view(&camera, camera.completed_view(), None);
    assert!(!roundtrip_record(&record).unwrap().1.constraints.is_valid());
    record.1.follow_snap_immediate = true;
    record.1.constraints = cache;
    let restored = roundtrip_record(&record).unwrap();
    assert_eq!(restored.1.constraints, cache);
    assert!(restored.1.follow_snap_immediate);
}

#[test]
fn native_logic_constraint_disagreement_and_nonfinite_record_reject_detached() {
    let camera = super::super::tests::fixture();
    let mut cache = crate::presentation_frame::camera::constraints::CameraConstraints::default();
    cache
        .recalculate(Vec3::ZERO, Vec3::new(1000., 0., 800.), 37.)
        .unwrap();
    let mut record = with_completed_view(&camera, camera.completed_view(), None);
    record.1.constraints = cache;
    let native = roundtrip_record(&record).unwrap();
    let world = crate::game_logic::GameLogic::new();
    let before = world.capture_camera_continuation().unwrap();
    let logic = crate::game_logic::GameLogic::decode_camera_continuation(&before).unwrap();
    assert!(
        native
            .validate_logic_continuation(&logic)
            .unwrap_err()
            .contains("constraint")
    );
    let mut invalid = generals_save::codec::encode(&cache).unwrap();
    let len = invalid.len();
    invalid[len - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
    record.1.constraints = generals_save::codec::decode_exact(&invalid).unwrap();
    assert!(roundtrip_record(&record).is_err());
    assert_eq!(before, world.capture_camera_continuation().unwrap());
}
