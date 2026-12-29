//! Receiving observer / linked Side list transfer before Team create callbacks.
use super::*;
fn build_world(first: &str) -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(
        Player::new(7, Team::USA, "BuildOwner", false).with_script_identity("BuildOwner"),
    );
    world.behavior.ai_manager.ai_players.insert(
        7,
        crate::ai::AIPlayer::new(7, Team::USA, crate::ai::AIDifficulty::Medium),
    );
    let mut dict = Dict::new();
    dict.set_ascii_string(key_player_name(), "BuildOwner");
    world.definitions.player_setup.prepared_map_sides.add_side(&dict);
    for name in ["FirstBuilding", "SecondBuilding"] {
        let mut template = ThingTemplate::new(name);
        template.add_kind_of(KindOf::Structure).set_health(100.0);
        world.definitions.templates.insert(name.into(), template);
    }
    for (index, name) in [first, "SecondBuilding"].into_iter().enumerate() {
        let mut entry = generals_sim::build_list::BuildListInfo::new();
        entry.set_template_name(name.into());
        entry.set_building_name(format!("Authored{index}").into());
        entry.set_script(format!("Complete{index}").into());
        entry.set_num_rebuilds(if index == 0 { u32::MAX } else { 2 });
        entry.set_health(73 + index as i32);
        entry.set_unsellable(index == 0);
        world
            .definitions.player_setup.prepared_map_sides
            .get_side_info_mut(0)
            .unwrap()
            .add_to_build_list(entry, index as i32);
    }
    world.transfer_side_build_lists_to_players();
    world
}
#[test]
fn receiving_side_lists_keep_order_owner_and_ai_save_continuation() {
    let (mut owner, mut peer) = (build_world("FirstBuilding"), build_world("SecondBuilding"));
    assert!(
        owner
            .definitions.player_setup.prepared_map_sides
            .get_side_info(0)
            .unwrap()
            .get_build_list()
            .is_none()
    );
    let rows = &owner.get_player(7).unwrap().map_side.build_list;
    assert_eq!(
        rows.iter()
            .map(|entry| entry.template.as_str())
            .collect::<Vec<_>>(),
        ["FirstBuilding", "SecondBuilding"]
    );
    assert_eq!(rows[0].num_rebuilds, u32::MAX);
    assert_eq!(rows[0].completion.script, "Complete0");
    assert_eq!(rows[1].completion.health_percent, 74);
    assert_eq!(
        peer.get_player(7).unwrap().map_side.build_list[0].template,
        "SecondBuilding"
    );
    assert_eq!(
        owner.behavior.ai_manager.ai_players[&7].building_queue[0].template_name,
        "FirstBuilding"
    );
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    let mut restored = build_world("SecondBuilding");
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(
        restored.behavior.ai_manager.ai_players[&7].building_queue[0].template_name,
        "FirstBuilding"
    );
    peer.reset();
    assert_eq!(
        owner.get_player(7).unwrap().map_side.build_list[0].template,
        "FirstBuilding"
    );
}
#[test]
fn staged_observer_grants_rank_one_sciences_without_a_published_world() {
    use game_engine::common::ini::ini_rank::RankInfo;

    fn admit(science: i32) -> GameLogic {
        let mut world = GameLogic::new();
        let mut rank = RankInfo::new();
        rank.sciences_granted = vec![science, science];
        {
            let rows = world.services.world_services.common().ini.rank_handle();
            let mut rows = rows.write();
            rows.init();
            rows.add_rank(rank).unwrap();
        }
        // SavedSkirmishAdmission constructs this observer before the restored
        // world is live. No install_services or ambient match is available.
        world.install_replay_observer_side();
        world
    }

    let first = admit(701);
    let second = admit(702);
    let id = first.replay_observer_player_id().unwrap();
    assert_eq!(second.replay_observer_player_id(), Some(id));
    for (world, acquired, foreign) in [(&first, 701, 702), (&second, 702, 701)] {
        let roster = world.services.world_services.players().read().unwrap();
        let player = roster.get_player(id as i32).unwrap().read().unwrap();
        assert_eq!(player.get_sciences().iter().filter(|&&s| s == acquired).count(), 1);
        assert!(!player.has_science(foreign));
    }
}

#[test]
fn receiving_replay_observer_keeps_local_identity_through_peer_reset_and_restore() {
    let mut owner = GameLogic::new();
    let mut peer = GameLogic::new();
    owner.rules.match_rules.game_mode = GameMode::Replay;
    peer.rules.match_rules.game_mode = GameMode::Replay;
    owner.install_replay_observer_side();
    peer.install_replay_observer_side();
    let id = owner.replay_observer_player_id().unwrap();
    assert_eq!(peer.replay_observer_player_id(), Some(id));
    owner.apply_replay_observer_as_local_player();
    assert_eq!(owner.local_player_id(), Some(id));
    assert!(owner.get_player(id).unwrap().is_observer);
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    let mut restored = GameLogic::new();
    restored.install_replay_observer_side();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(restored.replay_observer_player_id(), Some(id));
    assert_eq!(restored.local_player_id(), Some(id));
    assert_eq!(
        restored.get_player(id).unwrap().map_side.map_player_name,
        "ReplayObserver"
    );
    peer.reset();
    assert_eq!(owner.local_player_id(), Some(id));
}
