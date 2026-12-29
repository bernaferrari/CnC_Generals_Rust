use super::*;
use crate::presentation_frame::camera::registers::RotationRegisters;

fn fixture() -> NativeCameraContinuation {
    let mut state = super::super::tests::fixture();
    let mut owner = crate::game_logic::GameLogic::new();
    super::super::tests::fixture_on_owner(&mut state, &mut owner);
    record_for_camera(&state, &owner.view.session_view.camera)
}

#[test]
fn native_record_preserves_complete_rotation_register_state() {
    let record = fixture();
    let decoded = roundtrip_record(&record).unwrap();
    assert_eq!(decoded.1.rotation_registers, record.1.rotation_registers);
    assert_eq!(decoded.1.rotation_timing, record.1.rotation_timing);
}

#[test]
fn native_record_preserves_signed_enabled_fps_limiter() {
    let mut record = fixture();
    for pair in [(true, -17), (true, 27), (false, 45)] {
        record.1.fps_limiter = pair;
        assert_eq!(roundtrip_record(&record).unwrap().1.fps_limiter, pair);
    }
}

#[test]
fn native_record_rejects_mismatched_projection_and_timing() {
    let receiver = crate::game_logic::GameLogic::new();
    let before = receiver.capture_camera_continuation().unwrap();
    let mut record = fixture();
    let mut wrong = RotationRegisters::default();
    wrong.begin_scalar(1.25, 2.5);
    record.1.rotation_registers = wrong.capture();
    assert!(roundtrip_record(&record).is_err());
    let mut record = fixture();
    record.1.rotation_timing.turn_frames = 0;
    assert!(roundtrip_record(&record).is_err());
    assert_eq!(receiver.capture_camera_continuation().unwrap(), before);
}
