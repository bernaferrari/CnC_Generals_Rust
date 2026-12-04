use super::*;

#[test]
fn actual_client_archive_preserves_separate_receiving_clock() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "actual_client_archive_preserves_separate_receiving_clock",
    ) {
        return;
    }
    let mut source = GameClient::new().unwrap();
    source.set_frame(37);
    let saved = source.capture_archive().unwrap();
    let mut receiving = GameClient::new().unwrap();
    receiving.set_frame(900);
    let mut peer = GameClient::new().unwrap();
    peer.set_frame(1234);
    receiving.restore_from_archive(&saved).unwrap();
    assert_eq!(receiving.get_frame(), 37);
    assert_eq!(peer.get_frame(), 1234);
    assert_eq!(receiving.capture_archive().unwrap(), saved);
}
