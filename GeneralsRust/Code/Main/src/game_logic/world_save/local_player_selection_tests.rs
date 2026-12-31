//! The local view is one receiving-session identity, independent of human roster size.
use super::*;

#[test]
fn local_player_selection_is_single_world_owned_and_survives_receiving_restore() {
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

    let mut saved_world = GameLogic::new();
    saved_world.add_player(
        Player::new(7, Team::USA, "same display", true).with_script_identity("player7"),
    );
    saved_world.add_player(
        Player::new(19, Team::China, "same display", true).with_script_identity("player19"),
    );
    // C++ newGame chooses the first human unless a later explicit local
    // override is authored. The override is a world selection, not a Player
    // wire field.
    assert_eq!(saved_world.local_player_id(), Some(7));
    assert!(saved_world.select_local_player(Some(19)));
    assert_eq!(saved_world.local_player_id(), Some(19));
    assert!(!saved_world.select_local_player(Some(999)));
    assert_eq!(saved_world.local_player_id(), Some(19));
    assert_eq!(usize::from(saved_world.local_player_id().is_some()), 1);

    let mut peer = GameLogic::new();
    peer.add_player(
        Player::new(7, Team::USA, "same display", true).with_script_identity("player7"),
    );
    peer.add_player(
        Player::new(19, Team::China, "same display", false).with_script_identity("player19"),
    );
    assert_eq!(peer.local_player_id(), Some(7));
    assert_eq!(saved_world.local_player_id(), Some(19));

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&saved_world).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&encoded).unwrap();

    // The receiving world owns local identity across restore. Saved local
    // view state is intentionally absent from PlayerSnapshot.
    builder.restore_from_snapshot(&decoded, &mut peer).unwrap();
    assert_eq!(peer.local_player_id(), Some(7));
    assert_eq!(usize::from(peer.local_player_id().is_some()), 1);

    peer.reset();
    assert_eq!(peer.local_player_id(), None);
    assert_eq!(saved_world.local_player_id(), Some(19));
}

#[test]
fn shared_faction_queries_follow_player_slots_before_and_after_restore() {
    use crate::save_load::SnapshotBuilder;

    // PlayerList.cpp walks the fixed roster from the lowest slot. The first
    // human still owns the local view, independently of traversal order.
    let mut source = GameLogic::new();
    for id in [7, 3, 5, 1, 6, 0, 2, 4] {
        let name = format!("player{id}");
        source.add_player(Player::new(id, Team::USA, &name, true).with_script_identity(&name));
    }
    assert_eq!(source.local_player_id(), Some(7));
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    for world in [&mut source, &mut restored] {
        assert_eq!(
            world.get_players().keys().copied().collect::<Vec<_>>(),
            (0..8).collect::<Vec<_>>()
        );
        assert_eq!(world.get_player_by_team(Team::USA).unwrap().id, 0);
        world
            .get_player_mut_by_team(Team::USA)
            .unwrap()
            .resources
            .supplies = 1234;
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 1234);
    }
}
