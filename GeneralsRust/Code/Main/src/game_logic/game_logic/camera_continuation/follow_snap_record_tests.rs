use super::*;

#[test]
fn camera_record_restores_pending_follow_snap() {
    let mut source = GameLogic::new();
    assert!(!source.view.session_view.camera.camera_follow_snap_immediate);
    source.view.session_view.camera.camera_follow_snap_immediate = true;
    let saved = source.capture_camera_continuation().unwrap();
    let candidate = GameLogic::decode_camera_continuation(&saved).unwrap();
    assert!(candidate.owned_follow_snap_immediate());
    let peer = GameLogic::new();
    let peer_before = peer.capture_camera_continuation().unwrap();
    let mut receiving = GameLogic::new();
    receiving.admit_camera_continuation(candidate).unwrap();
    assert!(receiving.view.session_view.camera.camera_follow_snap_immediate);
    assert_eq!(receiving.capture_camera_continuation().unwrap(), saved);
    assert_eq!(peer.capture_camera_continuation().unwrap(), peer_before);
}
