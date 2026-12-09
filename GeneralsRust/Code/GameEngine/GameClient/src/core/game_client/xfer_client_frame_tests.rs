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


#[test]
fn client_archive_resumes_receiving_named_timer_flash() {
    use crate::gui::ingame_ui::{add_named_timer, live_named_timer_draw};

    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "client_archive_resumes_receiving_named_timer_flash",
    ) {
        return;
    }

    let client = || {
        let mut client = GameClient::new().unwrap();
        let mut ui = crate::core::subsystems::InGameUISubsystem::default();
        add_named_timer(&mut ui.live_hud, "Ready", "Ready", true);
        client.set_in_game_ui_subsystem(ui);
        client
    };
    let draw = |client: &mut GameClient, frame| {
        live_named_timer_draw(&mut client.in_game_ui_subsystem_mut().unwrap().live_hud, frame)
    };
    let mut source = client();
    source.set_frame(37);
    let flashing = draw(&mut source, 37);
    let archive = source.capture_archive().unwrap();
    let same_frame = draw(&mut source, 37);
    let next_frame = draw(&mut source, 38);
    assert_eq!(flashing, same_frame);
    assert_eq!(flashing.len(), 1);
    assert_ne!(flashing, next_frame);

    let bytes = generals_save::codec::encode(&archive).unwrap();
    let saved = generals_save::codec::decode_exact(&bytes).unwrap();
    let mut receiving = client();
    let mut peer = client();
    let peer_phase = peer.capture_archive().unwrap().named_timer_flash;
    receiving.restore_from_archive(&saved).unwrap();
    assert_eq!(receiving.get_frame(), 37);
    assert_eq!(draw(&mut receiving, 37), same_frame);
    assert_eq!(draw(&mut receiving, 38), next_frame);
    assert_eq!(peer.capture_archive().unwrap().named_timer_flash, peer_phase);
}
