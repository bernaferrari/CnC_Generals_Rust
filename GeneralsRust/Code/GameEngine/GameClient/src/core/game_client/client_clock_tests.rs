use super::*;

#[test]
fn actual_presentation_shell_preserves_the_admitted_client_frame() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "actual_presentation_shell_preserves_the_admitted_client_frame",
    ) {
        return;
    }
    // The real shell service has an initialization contract even without devices.
    // A fresh standalone public shell routes to the real local player queue.
    gamelogic::commands::command_queue::get_command_queue_manager()
        .lock()
        .expect("standalone command manager")
        .initialize_player(0)
        .expect("fresh local player command queue");
    let mut client = GameClient::new().unwrap();
    client.ui_owner().set_shell_active(true);
    client.subsystem_manager.in_game_ui =
        Some(crate::core::subsystems::InGameUISubsystem::default());
    client.initialized = true;
    client.set_frame(37);
    client.update_presentation_shell(0.0, 0, 0).unwrap();
    assert_eq!(client.get_frame(), 37);
    client.update_presentation_shell(0.0, 0, 0).unwrap();
    assert_eq!(
        client.get_frame(),
        37,
        "extra presentation cannot create a new client phase"
    );
    let mut peer = GameClient::new().unwrap();
    peer.ui_owner().set_shell_active(true);
    peer.subsystem_manager.in_game_ui =
        Some(crate::core::subsystems::InGameUISubsystem::default());
    peer.initialized = true;
    peer.set_frame(900);
    peer.update_presentation_shell(0.0, 0, 0).unwrap();
    assert_eq!(peer.get_frame(), 900);
    assert_eq!(client.get_frame(), 37);
    client.set_frame(38);
    client.update_presentation_shell(0.0, 0, 0).unwrap();
    assert_eq!(client.get_frame(), 38);
    let archive = client.capture_archive().unwrap();
    let mut restored = GameClient::new().unwrap();
    restored.subsystem_manager.in_game_ui =
        Some(crate::core::subsystems::InGameUISubsystem::default());
    restored.initialized = true;
    restored.set_frame(901);
    restored.restore_from_archive(&archive).unwrap();
    assert_eq!(restored.get_frame(), 38);
    restored.update_presentation_shell(0.0, 0, 0).unwrap();
    assert_eq!(
        restored.get_frame(),
        38,
        "native post-load presentation retains saved own Client clock"
    );
    assert_eq!(peer.get_frame(), 900);
    let mut no_companion = GameClient::new().unwrap();
    no_companion.ui_owner().set_shell_active(true);
    no_companion.subsystem_manager.in_game_ui =
        Some(crate::core::subsystems::InGameUISubsystem::default());
    no_companion.initialized = true;
    no_companion.set_frame(902);
    assert_eq!(no_companion.get_frame(), 902);
    no_companion.update_presentation_shell(0.0, 0, 0).unwrap();
    assert_eq!(
        no_companion.get_frame(),
        902,
        "an omitted Client companion cannot manufacture frame0 or next Logic frame"
    );
}
