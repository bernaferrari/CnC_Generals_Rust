//! Client input ownership and receiving HUD behavior.
mod support;
use game_engine::common::common_services::CommonServicesScope;
use game_client_rust::core::game_client::GameClient;
use game_client_rust::gui::ingame_ui::InGameUi;

fn client(template: &str, message: &str) -> GameClient {
    let mut client = GameClient::new().expect("construct inert client");
    let mut ui = InGameUi::default();
    // Equal source IDs deliberately identify different objects in different clients.
    ui.place_build_available(Some(template.into()), Some(42));
    ui.message(message, 100);
    client.set_in_game_ui_subsystem(ui);
    client
}

#[test]
fn clients_keep_pending_input_and_messages_across_peer_reset_and_drop() {
    let _common_services = CommonServicesScope::new();
    let mut first = client("OwnerFactory", "owner");
    let mut peer = client("PeerFactory", "peer");
    first
        .in_game_ui_subsystem_mut()
        .unwrap()
        .set_input_enabled(false);
    assert!(!first.in_game_ui_subsystem().unwrap().get_input_enabled());
    assert!(peer.in_game_ui_subsystem().unwrap().get_input_enabled());
    for (client, template) in [(&first, "OwnerFactory"), (&peer, "PeerFactory")] {
        let ui = client.in_game_ui_subsystem().unwrap();
        assert_eq!(ui.pending_place(), Some((template, 42)));
    }

    peer.reset().expect("reset actual peer client");
    assert_eq!(peer.in_game_ui_subsystem().unwrap().pending_place(), None);
    drop(peer);
    let ui = first.in_game_ui_subsystem_mut().unwrap();
    assert_eq!(ui.pending_place(), Some(("OwnerFactory", 42)));
    assert!(!ui.get_input_enabled());
    ui.message("owner continues", 101);
    let lines: Vec<_> = ui.hud_messages().iter().map(|line| line.text.as_str()).collect();
    assert_eq!(lines, ["owner", "owner continues"]);
}

#[test]
fn presentation_caption_deadlines_survive_peer_reset_without_rearming_owner() {
    let _common_services = CommonServicesScope::new();
    let mut owner = client("OwnerFactory", "owner");
    let mut peer = client("PeerFactory", "peer");
    owner.apply_presentation_military_caption(Some("Owner caption"), Some(2500), 200);
    peer.apply_presentation_military_caption(Some("Peer caption"), Some(1000), 700);
    let ui = owner.in_game_ui_subsystem().unwrap();
    assert!(ui.tooltips_disabled_at(274));
    assert!(!ui.tooltips_disabled_at(275));
    let ui = peer.in_game_ui_subsystem().unwrap();
    assert!(ui.tooltips_disabled_at(729));
    assert!(!ui.tooltips_disabled_at(730));
    peer.reset().unwrap();
    drop(peer);
    // The same frozen caption with less time remaining must continue, not restart.
    owner.apply_presentation_military_caption(Some("Owner caption"), Some(1000), 245);
    let ui = owner.in_game_ui_subsystem().unwrap();
    assert!(!ui.tooltips_disabled_at(275));
}

#[test]
fn radar_draw_receipts_only_change_the_supplied_event_owner() {
    let _common_services = CommonServicesScope::new();
    use game_engine::common::system::radar::{Coord3D, RadarEventType, RadarSystem};
    use std::sync::Arc;
    let mut first = RadarSystem::new();
    let mut peer = RadarSystem::new();
    let position = Coord3D::new(0.5, 0.5, 0.0);
    first.create_event(&position, RadarEventType::Information, 1.0);
    peer.create_event(&position, RadarEventType::Information, 1.0);
    let first_view = Arc::new(first.presentation());
    let peer_view = Arc::new(peer.presentation());
    let mut ui = InGameUi::default();
    ui.set_radar_presentation(first_view.clone());
    assert_eq!(ui.admit_radar_draw(&peer_view), 0);
    assert_eq!(ui.admit_radar_draw(&first_view), 1);
    assert_eq!(ui.admit_radar_draw(&first_view), 0);
    for (owner, events) in ui.take_radar_acknowledgments() {
        peer.acknowledge_presented_events(&owner, &events);
        first.acknowledge_presented_events(&owner, &events);
    }
    assert!(first.presentation().draw_events()[0].sound_played);
    assert!(!peer.presentation().draw_events()[0].sound_played);
}
