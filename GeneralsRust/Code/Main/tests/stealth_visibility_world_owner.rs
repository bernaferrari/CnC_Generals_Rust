#[path = "common/player_slots.rs"]
mod player_slots;

use game_engine::common::system::DataChunkOutput;
use game_engine::common::game_common::Relationship;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use generals_main::game_logic::ScriptInterpreter;
use generals_main::game_logic::{GameLogic, GameMode, Player, Team};

fn minimal_map(root: &std::path::Path) -> std::path::PathBuf {
    let mut output = DataChunkOutput::new();
    output.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        output.write_int(value);
    }
    for _ in 0..1681 {
        output.write_byte(0);
    }
    output.close_data_chunk();
    output.open_data_chunk("ObjectsList", 3);
    output.close_data_chunk();
    let path = root.join("StealthVisibilityOwner.map");
    std::fs::write(&path, output.into_ckmp_bytes()).unwrap();
    path
}

fn world(map: &std::path::Path, faction: Team) -> (GameLogic, u32, u32) {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "StealthVisibilityOwner.ini".into(),
            "Object VisibilityTarget\n KindOf = VEHICLE SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = StealthUpdate StealthTag\n StealthDelay = 0\n InnateStealth = No\n End\nEnd\n\
             Object VisibilityDetector\n KindOf = VEHICLE SELECTABLE\n VisionRange = 500\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n".into(),
        )])
        .unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(map.to_str().unwrap()));
    let [viewer, target] = player_slots::free_player_ids(&world);
    let mut local = Player::new(viewer, Team::USA, "Viewer", true);
    let mut enemy = Player::new(target, faction, "Target", false);
    local.set_map_relationship(target, Relationship::Enemies);
    enemy.set_map_relationship(viewer, Relationship::Enemies);
    world.add_player(local);
    world.add_player(enemy);
    assert!(world.select_local_player(Some(viewer)));
    (world, viewer, target)
}

fn reveal_all(world: &mut GameLogic, side: &str) {
    let mut action = ScriptAction::new(ScriptActionType::MapRevealAllPerm);
    action
        .add_parameter(Parameter::with_string(ParameterType::Side, side.to_owned()))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "StealthVisibilityOwner".into();
    script.is_one_shot = true;
    script.delay_evaluation_seconds = 0;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = generals_main::game_logic::detached_script_interpreter();
    engine
        .install_script_list(0, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    world
        .advance_script_frame_with(&engine)
        .unwrap();
}

#[test]
fn live_visibility_keeps_same_id_cloak_and_detection_separate_between_worlds() {
    let owner_root = tempfile::tempdir().unwrap();
    let peer_root = tempfile::tempdir().unwrap();
    let owner_map = minimal_map(owner_root.path());
    let peer_map = minimal_map(peer_root.path());
    let target_position = glam::Vec3::new(100.0, 0.0, 100.0);
    let detector_position = target_position + glam::Vec3::X;
    let (mut owner, viewer, enemy) = world(&owner_map, Team::China);
    let (mut peer, peer_viewer, peer_enemy) = world(&peer_map, Team::China);

    let owner_target = owner
        .create_object_for_player("VisibilityTarget", enemy, target_position)
        .unwrap();
    let peer_target = peer
        .create_object_for_player("VisibilityTarget", peer_enemy, target_position)
        .unwrap();
    assert_eq!(
        owner_target, peer_target,
        "sessions reuse the target ObjectId"
    );

    // Keep the local player active in the owner match without granting it a
    // detector. Victory processing otherwise eliminates its empty force.
    owner
        .create_object_for_player("VisibilityDetector", viewer, detector_position)
        .unwrap();
    // Give the peer a real receiving detector; Main's detector scan writes the
    // peer target's canonical Object status without a parallel registry.
    let detector = peer
        .create_object_for_player("VisibilityDetector", peer_viewer, detector_position)
        .unwrap();
    peer.host_object_mut(detector)
        .unwrap()
        .set_detector_state(true, 500.0, 1);
    reveal_all(&mut owner, "<Local Player>");
    reveal_all(&mut peer, "<Local Player>");
    owner.update_with_dt(1.0 / 30.0);
    peer.update_with_dt(1.0 / 30.0);
    assert!(peer.get_visible_objects(peer_viewer).contains(&peer_target));
    for world in [&mut owner, &mut peer] {
        let frame = world.get_frame();
        world.host_object_mut(owner_target).unwrap().apply_grant_stealth(frame);
        world
            .host_object_mut(owner_target)
            .unwrap()
            .set_status_detected(false);
    }
    let frame = peer.get_frame();
    peer.host_object_mut(detector)
        .unwrap()
        .sensors.detector.next_scan_frame = frame;
    peer.update_stealth_and_detection().unwrap();
    assert!(!peer.host_object(peer_target).unwrap().status.detected);
    peer.update_stealth_and_detection().unwrap();
    assert!(peer.host_object(peer_target).unwrap().status.detected);
    // Publish the shroud observation through the regular world update.
    peer.update_with_dt(1.0 / 30.0);
    assert!(peer.host_object(peer_target).unwrap().status.detected);

    assert!(
        owner.get_player(viewer).unwrap().is_alive,
        "viewer must still be active"
    );
    assert_ne!(
        owner.player_relationship(enemy, viewer),
        Relationship::Allies
    );
    let owner_object = owner.host_object(owner_target).unwrap();
    assert!(owner_object.status.stealthed);
    assert!(!owner_object.status.detected);
    assert!(!owner_object.status.disguised);
    let owner_visible = owner.get_visible_objects(viewer);
    let peer_visible = peer.get_visible_objects(peer_viewer);
    assert!(!owner_visible.contains(&owner_target));
    assert!(peer_visible.contains(&peer_target));
}

#[test]
fn same_faction_visibility_uses_exact_player_relationships() {
    let root = tempfile::tempdir().unwrap();
    let map = minimal_map(root.path());
    let (mut world, viewer, enemy) = world(&map, Team::USA);
    let [ally] = player_slots::free_player_ids(&world);
    let mut allied = Player::new(ally, Team::USA, "Ally", false).with_script_identity("Ally");
    allied.set_map_relationship(enemy, Relationship::Allies);
    world.add_player(allied);
    world
        .get_player_mut(enemy)
        .unwrap()
        .set_map_relationship(ally, Relationship::Allies);

    let target = world
        .create_object_for_player("VisibilityTarget", enemy, glam::Vec3::ZERO)
        .unwrap();
    reveal_all(&mut world, "<Local Player>");
    reveal_all(&mut world, "Ally");
    world.update_with_dt(1.0 / 30.0);
    let target_object = world.host_object_mut(target).unwrap();
    target_object.set_status_stealthed(true);
    target_object.set_status_detected(false);

    assert_eq!(world.get_player(viewer).unwrap().team, Team::USA);
    assert_eq!(world.get_player(enemy).unwrap().team, Team::USA);
    assert_ne!(
        world.get_player(viewer).unwrap().id,
        world.get_player(enemy).unwrap().id
    );
    assert_eq!(
        world.player_relationship(enemy, viewer),
        Relationship::Enemies
    );
    assert_eq!(world.player_relationship(enemy, ally), Relationship::Allies);
    assert!(!world.get_visible_objects(viewer).contains(&target));
    assert!(world.get_visible_objects(ally).contains(&target));
}
