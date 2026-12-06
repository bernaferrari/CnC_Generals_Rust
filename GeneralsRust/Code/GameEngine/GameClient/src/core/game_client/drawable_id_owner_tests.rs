use super::*;

fn register(client: &mut GameClient) -> DrawableId {
    client
        .register_drawable(Box::new(BasicDrawable::new(DrawableId::INVALID)))
        .unwrap()
}

#[test]
fn actual_registration_uses_only_the_receiving_clients_counter() {
    crate::test_support::ensure_ambient_host();
    let mut first = GameClient::new().unwrap();
    let mut peer = GameClient::new().unwrap();
    assert_eq!(register(&mut first), DrawableId(1));
    assert_eq!(register(&mut peer), DrawableId(1));
    for id in 2..=17 {
        assert_eq!(register(&mut peer), DrawableId(id));
    }
    peer.invalidate_presentation_drawable_world();
    assert_eq!(register(&mut first), DrawableId(2));
    assert_eq!(register(&mut peer), DrawableId(18));
    assert!(first.find_drawable_by_id(DrawableId(1)).is_some());
    assert!(peer.find_drawable_by_id(DrawableId(1)).is_none());
    drop(peer);
    assert_eq!(register(&mut first), DrawableId(3));
}

#[test]
fn detached_empty_save_and_failed_load_cannot_change_running_allocation() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "detached_empty_save_and_failed_load_cannot_change_running_allocation",
    ) {
        return;
    }
    let mut running = GameClient::new().unwrap();
    assert_eq!(register(&mut running), DrawableId(1));
    // GameStateMap.cpp writes GameClient's counter even when its roster is empty.
    // Neither capture nor restore reserves IDs in the running client.
    let mut empty = GameClient::new().unwrap();
    let retired = register(&mut empty);
    empty.destroy_drawable(retired).unwrap();
    let archive = empty.capture_archive().unwrap();
    assert!(archive.drawables.is_empty());
    assert_eq!(archive.next_drawable_id, 2);
    let mut candidate = GameClient::new().unwrap();
    candidate.restore_from_archive(&archive).unwrap();
    assert_eq!(register(&mut candidate), DrawableId(2));
    assert_eq!(register(&mut candidate), DrawableId(3));

    let mut malformed = GameClient::new().unwrap();
    assert!(malformed.restore_from_archive(&invalid_drawable_archive()).is_err());
    drop(malformed);
    drop(candidate);
    assert_eq!(register(&mut running), DrawableId(2));
}

#[test]
fn allocation_preserves_cpp_unsigned_increment() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    client.set_drawable_id_counter(u32::MAX);
    assert_eq!(client.alloc_drawable_id(), DrawableId(u32::MAX));
    assert_eq!(client.get_drawable_id_counter(), 0);
    assert_eq!(client.alloc_drawable_id(), DrawableId(1));
    assert_eq!(client.alloc_drawable_id(), DrawableId(2));
}

#[test]
fn detached_client_constructor_and_player_changes_do_not_publish_input_identity() {
    crate::test_support::ensure_ambient_host();
    let mut running = Box::new(GameClient::new().unwrap());
    running.set_local_player_id(7);
    assert_eq!(running.local_player_id(), 7);
    let mut candidate = GameClient::new().unwrap();
    assert_eq!(candidate.local_player_id(), 0);
    candidate.set_local_player_id(3);
    assert_eq!(candidate.local_player_id(), 3);
    assert_eq!(running.local_player_id(), 7);
    drop(candidate);
    assert_eq!(running.local_player_id(), 7);
    running.set_local_player_id(11);
    assert_eq!(running.local_player_id(), 11);

    // Translators read the id through their own client's UI, never a peer's.
    let mut a = GameClient::new().unwrap();
    let mut b = GameClient::new().unwrap();
    a.set_in_game_ui_subsystem(Default::default());
    b.set_in_game_ui_subsystem(Default::default());
    a.set_local_player_id(4);
    b.set_local_player_id(5);
    let seen = |client: &mut GameClient| {
        let ui = client.subsystem_manager.in_game_ui.as_mut().unwrap();
        crate::message_stream::ReceivingUi::new(ui, 0, 0).local_player_id()
    };
    assert_eq!(seen(&mut a), 4);
    assert_eq!(seen(&mut b), 5);
    a.set_local_player_id(9);
    assert_eq!(seen(&mut a), 9);
    assert_eq!(seen(&mut b), 5);
}

#[test]
fn tactical_view_and_letterbox_are_owned_per_client() {
    crate::test_support::ensure_ambient_host();
    let mut a = GameClient::new().unwrap();
    let mut b = GameClient::new().unwrap();
    a.get_view_mut(|view| view.set_display_letter_boxed(true));
    assert!(a.get_view(|view| view.is_display_letter_boxed()));
    assert!(!b.get_view(|view| view.is_display_letter_boxed()));
    b.get_view_mut(|view| view.set_display_letter_boxed(true));
    a.get_view_mut(|view| view.set_display_letter_boxed(false));
    assert!(!a.get_view(|view| view.is_display_letter_boxed()));
    assert!(b.get_view(|view| view.is_display_letter_boxed()));
}
