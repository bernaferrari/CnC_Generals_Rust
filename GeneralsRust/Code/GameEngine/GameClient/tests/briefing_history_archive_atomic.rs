use game_client_rust::core::game_client::{GameClient, GameClientDrawableArchive};

fn add_briefing(client: &mut GameClient, text: &str) {
    client.with_ui_effects(None, |effects| {
        effects.with_diplomacy(|owner| owner.update_briefing_text(text, false));
    });
}

/// Publish a Common + Core world for this test thread; `GameClient::new`
/// builds its View/menus against the receiving services (no process bag).
fn bind_world() -> game_engine::common::common_services::CommonServicesScope {
    let scope = game_engine::common::common_services::CommonServicesScope::new();
    let core = gamelogic::system::engine_stores::new_world_services();
    gamelogic::system::engine_stores::install_services(core);
    scope
}

fn history(client: &GameClient) -> Vec<String> {
    client.diplomacy().briefing_text_list().to_vec()
}

#[test]
fn public_archive_briefing_history_waits_for_drawable_validation() {
    let _world = bind_world();
    let mut source = GameClient::new().unwrap();
    add_briefing(&mut source, "SCRIPT:SourceOne");
    add_briefing(&mut source, "SCRIPT:SourceTwo");
    let archive = source.capture_archive().unwrap();

    let mut receiver = GameClient::new().unwrap();
    let mut peer = GameClient::new().unwrap();
    add_briefing(&mut receiver, "SCRIPT:KeepOnFailure");
    add_briefing(&mut peer, "SCRIPT:PeerOnly");

    let mut invalid = archive.clone();
    invalid.drawables.push(GameClientDrawableArchive {
        template_name: String::new(),
        object_id: 0,
        drawable: Default::default(),
    });
    assert!(receiver.restore_from_archive(&invalid).is_err());
    assert_eq!(history(&receiver), ["SCRIPT:KeepOnFailure"]);
    assert_eq!(history(&peer), ["SCRIPT:PeerOnly"]);

    receiver.restore_from_archive(&archive).unwrap();
    assert_eq!(history(&receiver), ["SCRIPT:SourceOne", "SCRIPT:SourceTwo"]);
    assert_eq!(history(&peer), ["SCRIPT:PeerOnly"]);
}
