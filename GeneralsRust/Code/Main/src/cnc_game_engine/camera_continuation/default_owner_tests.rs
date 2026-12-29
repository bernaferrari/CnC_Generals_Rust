//! Script defaults belong to the world record.
use super::*;
use crate::game_logic::GameLogic;

#[test]
fn native_view_admission_preserves_script_defaults() {
    let mut source = GameLogic::new();
    let mut native = super::tests::fixture();
    super::tests::fixture_on_owner(&mut native, &mut source);
    source.view.session_view.scripted.script_default_camera_pitch = 0.625;
    source
        .view.session_view
        .scripted
        .script_default_camera_max_height = 1.75;
    let decoded = roundtrip_record(&record_for_camera(&native, &source.view.session_view.camera)).unwrap();
    let logic =
        GameLogic::decode_camera_continuation(&source.capture_camera_continuation().unwrap())
            .unwrap();
    decoded.validate_logic_continuation(&logic).unwrap();
    let builder = crate::save_load::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    crate::save_load::snapshot::write_native_camera_continuation(&mut snapshot, decoded).unwrap();
    let mut receiving = GameLogic::new();
    builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap();
    let restored = crate::save_load::snapshot::read_native_camera_continuation(&snapshot)
        .unwrap()
        .unwrap();
    // This is the same field projection used by live native admission. Script
    // defaults belong to the Logic continuation, outside the native sidecar.
    restored
        .0
        .admit_session_camera_fields(&mut receiving.view.session_view.camera);
    assert_eq!(receiving.script_default_camera_max_height(), 1.75);
    assert_eq!(receiving.script_default_camera_pitch(), 0.625);
}
