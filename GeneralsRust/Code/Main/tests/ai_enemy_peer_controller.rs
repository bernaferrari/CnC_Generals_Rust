//! AISkirmishPlayer::acquireEnemy counts only skirmish AI peer targets.
use game_engine::common::{
    dict::Dict,
    ini::INILoadType,
    rts::{ProductionPrerequisite, player_template::PlayerTemplateStore},
    system::DataChunkOutput,
    well_known_keys::{
        key_player_faction, key_player_is_human, key_player_is_skirmish, key_player_name,
    },
};
use generals_main::ai::AIDifficulty;
use generals_main::game_logic::{GameLogic, GameMode, KindOf, Player, Team, ThingTemplate};
use glam::Vec3;

fn selected_enemy(peer_is_skirmish: bool) -> Option<u32> {
    let mut world = GameLogic::new();
    let mut templates = PlayerTemplateStore::new_owned();
    templates.apply_source("PlayerTemplate FactionCivilian\n Side = Civilian\nEnd\nPlayerTemplate FactionAmerica\n Side = America\nEnd\n", INILoadType::Overwrite).unwrap();
    world.admit_player_template_definitions(templates).unwrap();
    world.admit_object_ini_sources([("Peer.ini".into(), "Object PeerBarracks\n KindOf = STRUCTURE FS_BARRACKS\nEnd\nObject PeerInfantry\n KindOf = INFANTRY\n Prerequisites\n Object = PeerBarracks\n End\nEnd\n".into())]).unwrap();
    world.start_new_game(GameMode::Skirmish).unwrap();
    world.clear_all_players();
    let root = tempfile::tempdir().unwrap();
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [201, 201, 1, 40_401] {
        map.write_int(value);
    }
    for _ in 0..40_401 {
        map.write_byte(0);
    }
    map.close_data_chunk();
    map.open_data_chunk("SidesList", 2);
    map.write_int(2);
    let mut neutral = Dict::new();
    neutral.set_ascii_string(key_player_name(), "");
    neutral.set_ascii_string(key_player_faction(), "FactionCivilian");
    let mut peer = Dict::new();
    peer.set_ascii_string(key_player_name(), "player2");
    peer.set_ascii_string(key_player_faction(), "FactionAmerica");
    peer.set_bool(key_player_is_human(), !peer_is_skirmish);
    peer.set_bool(key_player_is_skirmish(), peer_is_skirmish);
    for side in [neutral, peer] {
        map.write_dict(&side);
        map.write_int(0);
    }
    map.write_int(0);
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let map_path = root.path().join("peer.map");
    std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();
    let mut barracks = ThingTemplate::new("PeerBarracks");
    barracks.add_kind_of(KindOf::Structure);
    barracks.add_kind_of(KindOf::FSBarracks);
    let mut infantry = ThingTemplate::new("PeerInfantry");
    infantry.add_kind_of(KindOf::Infantry);
    let mut prerequisite = ProductionPrerequisite::new();
    prerequisite.add_unit_prereq("PeerBarracks".into(), false);
    infantry.construction.production_prerequisites.push(prerequisite);
    world.definitions.templates.insert("PeerBarracks".into(), barracks);
    world.definitions.templates.insert("PeerInfantry".into(), infantry);

    for (id, team, _position) in [
        (1, Team::USA, Vec3::ZERO),
        (2, Team::USA, Vec3::ZERO),
        (3, Team::China, Vec3::new(100.0, 0.0, 100.0)),
        (4, Team::GLA, Vec3::new(200.0, 0.0, 100.0)),
    ] {
        let mut player = Player::new(id, team, "Peer", id == 2 && !peer_is_skirmish);
        player.alliance_team = if id <= 2 { 1 } else { id as i32 };
        player = player.with_script_identity(&format!("player{id}"));
        world.add_player(player);
    }
    assert!(world.load_map(map_path.to_str().unwrap()));
    for (id, position) in [
        (1, Vec3::ZERO),
        (2, Vec3::ZERO),
        (3, Vec3::new(100.0, 0.0, 100.0)),
        (4, Vec3::new(200.0, 0.0, 100.0)),
    ] {
        world
            .create_object_for_player("PeerBarracks", id, position)
            .unwrap();
        world
            .create_object_for_player("PeerInfantry", id, position)
            .unwrap();
    }

    // C++ Player::getCurrentEnemy is the query site: it invokes the installed
    // controller's virtual getAiEnemy. A bare AI update must not acquire, so
    // install the receiving world's controllers and make the query explicitly.
    world.add_ai_opponent(1, Team::USA, AIDifficulty::Medium);
    world.relocate_host_ai_base(1, Vec3::ZERO);
    if peer_is_skirmish {
        world.add_ai_opponent(2, Team::USA, AIDifficulty::Medium);
    }
    world.query_owned_ai_enemy(1)
}

#[test]
fn only_skirmish_peer_targets_affect_enemy_scoring() {
    assert_eq!(selected_enemy(false), Some(3));
    assert_eq!(selected_enemy(true), Some(4));
}
