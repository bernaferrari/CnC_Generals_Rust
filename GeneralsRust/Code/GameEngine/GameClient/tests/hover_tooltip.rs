//! The host tells a client what its cursor rests on.

use game_client_rust::core::game_client::GameClient;
use game_client_rust::gui::ingame_ui::{Hover, InGameUi, Tooltip};

fn client() -> GameClient {
    let mut client = GameClient::new().unwrap();
    client.init_input_subsystems().unwrap();
    client.set_in_game_ui_subsystem(InGameUi::default());
    client
}

fn tooltip(client: &GameClient) -> &str {
    &client.input_mouse().unwrap().cursor_tooltip_state().tooltip_text
}

fn hovered(client: &GameClient) -> u32 {
    client.in_game_ui_subsystem().unwrap().hovered_object_id()
}

#[test]
fn a_hover_reaches_the_mouse_of_its_own_client_only() {
    let _services = game_engine::common::common_services::CommonServicesScope::new();
    let mut owner = client();
    let mut peer = client();
    peer.input_mouse_mut()
        .unwrap()
        .set_cursor_tooltip("peer retained".into(), Some(0), None, None);

    let ranger = Tooltip { text: "Ranger".into(), color: Some([0, 0, 255, 255]) };
    owner.show_hover(Some(Hover { object_id: 7, tooltip: Some(ranger) }));
    assert_eq!((hovered(&owner), tooltip(&owner)), (7, "Ranger"));

    // Scenery is hovered without a text.
    owner.show_hover(Some(Hover { object_id: 8, tooltip: None }));
    assert_eq!((hovered(&owner), tooltip(&owner)), (8, ""));

    owner.show_hover(None);
    assert_eq!((hovered(&owner), tooltip(&owner)), (0, ""));
    assert_eq!((hovered(&peer), tooltip(&peer)), (0, "peer retained"));
}
