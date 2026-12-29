use super::*;

#[test]
fn registered_movement_updates_only_its_receiving_session_position_cells() {
    use generals_main::game_logic::pathfinding::GridPos;

    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("PositionOwner.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let mut worlds = [world(&map), world(&map)];
    let mut ids = Vec::new();
    for world in &mut worlds {
        let id = world
            .create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(100.0, 0.0, 100.0))
            .unwrap();
        let actor = world.host_object_mut(id).unwrap();
        actor.motion.locomotor.cur_locomotor_name = Some("RetryWalk".into());
        actor.motion.locomotor.locomotor_surfaces = generals_sim::pathfinding::SURFACE_GROUND;
        ids.push(id);
    }
    assert_eq!(ids[0], ids[1]);
    assert!(worlds[0].set_registered_object_position(ids[0], Vec3::new(120.0, 0.0, 100.0)));
    assert_eq!(
        worlds[0].pathfinding_ground_position(GridPos::new(12, 10)),
        Some(ids[0])
    );
    assert_eq!(
        worlds[1].pathfinding_ground_position(GridPos::new(12, 10)),
        None
    );
    assert!(worlds[1].set_registered_object_position(ids[1], Vec3::new(140.0, 0.0, 100.0)));
    assert!(worlds[0].set_registered_object_position(ids[0], Vec3::new(130.0, 0.0, 100.0)));
    assert_eq!(
        worlds[0].pathfinding_ground_position(GridPos::new(12, 10)),
        None
    );
    assert_eq!(
        worlds[0].pathfinding_ground_position(GridPos::new(13, 10)),
        Some(ids[0])
    );
    assert_eq!(
        worlds[1].pathfinding_ground_position(GridPos::new(14, 10)),
        Some(ids[1])
    );
    let builder = SnapshotBuilder::new();
    let snapshot = xfer_world_snapshot(&worlds[0]);
    assert!(worlds[1].set_registered_object_position(ids[1], Vec3::new(160.0, 0.0, 100.0)));
    let mut restored = world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        restored.host_object(ids[0]).unwrap().motion.navigation.pathfind_cur_cell,
        (13, 10)
    );
    assert_eq!(
        restored.pathfinding_ground_position(GridPos::new(13, 10)),
        Some(ids[0])
    );
    assert!(restored.set_registered_object_position(ids[0], Vec3::new(150.0, 0.0, 100.0)));
    assert_eq!(
        restored.pathfinding_ground_position(GridPos::new(13, 10)),
        None
    );
    assert_eq!(
        restored.pathfinding_ground_position(GridPos::new(15, 10)),
        Some(ids[0])
    );
    assert_eq!(
        worlds[1].pathfinding_ground_position(GridPos::new(16, 10)),
        Some(ids[1])
    );
}

#[test]
fn small_boundary_crossing_waits_for_qualifying_position_reaction_in_each_world() {
    use generals_main::game_logic::pathfinding::GridPos;

    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("PositionThreshold.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let mut worlds = [world(&map), world(&map)];
    let ids: Vec<_> = worlds.iter_mut().map(|world| {
        let id = world.create_object_for_player(
            "RetryWalker", MOVEMENT_OWNER, Vec3::new(90.0, 0.0, 100.0),
        ).unwrap();
        let object = world.host_object_mut(id).unwrap();
        object.motion.locomotor.cur_locomotor_name = Some("RetryWalk".into());
        object.motion.locomotor.locomotor_surfaces = generals_sim::pathfinding::SURFACE_GROUND;
        assert!(world.set_registered_object_position(id, Vec3::new(99.997, 0.0, 100.0)));
        id
    }).collect();
    assert_eq!(ids[0], ids[1]);
    assert!(worlds[0].set_registered_object_position(ids[0], Vec3::new(100.003, 0.0, 100.0)));
    assert_eq!(worlds[0].pathfinding_ground_position(GridPos::new(9, 10)), Some(ids[0]));
    assert_eq!(worlds[0].pathfinding_ground_position(GridPos::new(10, 10)), None);
    assert!(worlds[0].set_registered_object_position(ids[0], Vec3::new(100.02, 0.0, 100.0)));
    assert_eq!(worlds[0].pathfinding_ground_position(GridPos::new(9, 10)), None);
    assert_eq!(worlds[0].pathfinding_ground_position(GridPos::new(10, 10)), Some(ids[0]));
    assert_eq!(worlds[1].pathfinding_ground_position(GridPos::new(9, 10)), Some(ids[1]));
    assert_eq!(worlds[1].pathfinding_ground_position(GridPos::new(10, 10)), None);
}

#[test]
fn rapid_retry_uses_the_original_unsigned_frame_comparison() {
    let mut unit = Object::new(ThingTemplate::new("Retry"), ObjectId(1), Team::USA);
    unit.motion.navigation.path_timestamp = 1;
    assert!(unit.begin_request_move_path(Vec3::X, 2));
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 0);
    assert!(!unit.begin_request_move_path(Vec3::X, 3));
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 33);
}

fn xfer_world_snapshot(world: &GameLogic) -> generals_main::save_load::WorldSnapshot {
    use generals_main::save_load::{ WorldSnapshot};
    let snapshot = SnapshotBuilder::new().create_world_snapshot(world).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let loaded = WorldSnapshot::from_bytes(&bytes).unwrap();
    loaded
}

#[test]
fn collision_unstack_uses_each_worlds_receiver_ignore_after_snapshot() {
    // AIUpdate.cpp:1551-1560 adjusts each idle object's position with that
    // object's own checkDestination receiver before issuing its move.
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("CollisionDestination.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let position = Vec3::new(100.0, 0.0, 100.0);
    let mut worlds = [world(&map), world(&map)];
    let mut ids = Vec::new();
    for world in &mut worlds {
        // Same-owner walkers separate through crowd steering. Distinct
        // controllers exercise the explicit collision unstack orders here.
        const OTHER_OWNER: u32 = 5;
        use game_engine::common::game_common::Relationship;
        world.add_player(Player::new(OTHER_OWNER, Team::China, "Other", true));
        world.get_player_mut(OTHER_OWNER).unwrap().set_map_relationship(MOVEMENT_OWNER, Relationship::Allies);
        world.get_player_mut(MOVEMENT_OWNER).unwrap().set_map_relationship(OTHER_OWNER, Relationship::Allies);
        let first = world.create_object_for_player("RetryWalker", MOVEMENT_OWNER, position).unwrap();
        let second = world.create_object_for_player("RetryWalker", OTHER_OWNER, position).unwrap();
        let reserving = world.create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(150.0, 0.0, 100.0)).unwrap();
        world.host_object_mut(reserving).unwrap().motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(reserving, position, &[]));
        for id in [first, second] {
            world.host_object_mut(id).unwrap().motion.locomotor.ultra_accurate = true;
        }
        ids.push((first, second, reserving));
    }
    assert_eq!(ids[0], ids[1]);
    worlds[0].host_object_mut(ids[0].0).unwrap().motion.blocking.ignored_obstacle_id = Some(ids[0].2);
    let builder = SnapshotBuilder::new();
    let snapshot = xfer_world_snapshot(&worlds[0]);
    let mut restored = world(&map);
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();

    let [owner, peer] = &mut worlds;
    for (receiver, ignored) in [(owner, true), (&mut restored, true), (peer, false)] {
        receiver.try_physics_collide(ids[0].0, ids[0].1, 1.0).unwrap();
        let first_goal = receiver.host_object(ids[0].0).unwrap().motion.navigation.requested_destination
            .expect("unstack must issue the first receiver's move");
        let second_goal = receiver.host_object(ids[0].1).unwrap().motion.navigation.requested_destination
            .expect("unstack must issue the second receiver's move");
        assert_eq!(first_goal == position, ignored);
        assert_ne!(second_goal, position, "the second receiver must not inherit the first receiver's ignore");
    }
}

#[test]
fn idle_victim_reserves_its_cell_before_queued_attack_fallback() {
    // AIStates.cpp:1311-1356 updates an idle unit's goal during object
    // updates; GameLogic.cpp:3698-3744 drains paths only afterwards.
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("IdleVictimReservation.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let goal = Vec3::new(155.0, 0.0, 105.0);
    let mut world = world(&map);
    let attacker = world.create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(105.0, 0.0, 105.0)).unwrap();
    let victim = world.create_object_for_player("RetryWalker", MOVEMENT_OWNER, goal).unwrap();
    let reserved = world.create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(200.0, 0.0, 100.0)).unwrap();
    world.host_object_mut(reserved).unwrap().motion.navigation.is_final_goal = true;
    assert!(world.assign_unit_path_exact(reserved, goal, &[]));
    world.host_object_mut(attacker).unwrap().motion.blocking.ignored_obstacle_id = Some(reserved);
    assert!(world.request_attack_path(attacker, Some(victim), goal).unwrap());
    let cell = generals_main::game_logic::pathfinding::GridPos::new(15, 10);
    assert_eq!(world.pathfinding_ground_goal(cell), Some(reserved));
    world.update_with_dt(1.0 / 30.0);
    assert_eq!(world.pathfinding_ground_goal(cell), Some(victim));
    let actor = world.host_object(attacker).unwrap();
    assert!(!actor.motion.navigation.waiting_for_path);
    assert!(!actor.motion.navigation.is_attack_path);
    assert_eq!(actor.motion.blocking.ignored_obstacle_id, Some(victim));
    assert_eq!(actor.motion.navigation.requested_destination, Some(Vec3::new(165.0, 0.0, 105.0)));
}

#[test]
fn possible_destination_uses_restored_world_relationships_and_goal_reservations() {
    use game_engine::common::game_common::Relationship;
    use generals_main::game_logic::pathfinding::GridPos;
    use generals_main::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
    use game_engine::common::{
        common_services::{CommonServices, with_common_services},
        dict::Dict,
        ini::INILoadType,
        rts::player_template::PlayerTemplateStore,
        well_known_keys::{
            key_player_display_name, key_player_faction, key_player_is_human, key_player_name,
            key_team_is_singleton, key_team_name, key_team_owner,
        },
    };

    fn receiving_world(map: &std::path::Path) -> GameLogic {
        let mut world = GameLogic::new();
        let mut locomotors = LocomotorStore::new_owned();
        locomotors.apply_source("Locomotor RetryWalk\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n").unwrap();
        world.admit_locomotor_definitions(locomotors).unwrap();
        world.admit_object_ini_sources([(
            "RetryWalk.ini".into(),
            "Object RetryWalker\n KindOf = SELECTABLE INFANTRY\n Locomotor = SET_NORMAL RetryWalk\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into(),
        )]).unwrap();
        let mut players = PlayerTemplateStore::new_owned();
        players.apply_source(
            "PlayerTemplate FactionCivilian\n Side = Civilian\nEnd\n\
             PlayerTemplate FactionAmerica\n Side = America\nEnd\n\
             PlayerTemplate FactionChina\n Side = China\nEnd\n",
            INILoadType::Overwrite,
        ).unwrap();
        world.admit_player_template_definitions(players).unwrap();
        world.start_new_game(GameMode::SinglePlayer).unwrap();
        assert!(world.load_map(map.to_str().unwrap()));
        world
    }

    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("DestinationRestore.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("SidesList", 2);
    let map_author = std::sync::Arc::new(CommonServices::new());
    with_common_services(&map_author, || {
        data.write_int(3);
        for (name, faction, human) in [
            ("", "FactionCivilian", false),
            ("Owner", "FactionAmerica", true),
            ("Other", "FactionChina", false),
        ] {
            let mut side = Dict::new();
            side.set_ascii_string(key_player_name(), name);
            side.set_ascii_string(key_player_faction(), faction);
            side.set_unicode_string(key_player_display_name(), name);
            side.set_bool(key_player_is_human(), human);
            data.write_dict(&side);
            data.write_int(0);
        }
        data.write_int(2);
        for (name, owner) in [("SourceRoster", "Owner"), ("TargetRoster", "Other")] {
            let mut team = Dict::new();
            team.set_ascii_string(key_team_name(), name);
            team.set_ascii_string(key_team_owner(), owner);
            team.set_bool(key_team_is_singleton(), false);
            data.write_dict(&team);
        }
    });
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();

    let goal = Vec3::new(150.0, 0.0, 100.0);
    let mut worlds = [receiving_world(&map), receiving_world(&map)];
    let mut ids = Vec::new();
    for (index, world) in worlds.iter_mut().enumerate() {
        world.get_player_mut(1).unwrap().set_map_relationship(
            2,
            if index == 0 { Relationship::Allies } else { Relationship::Enemies },
        );
        let mover = world.create_object_for_player("RetryWalker", 1, Vec3::new(60.0, 0.0, 100.0)).unwrap();
        let target = world.create_object_for_player("RetryWalker", 2, Vec3::new(80.0, 0.0, 100.0)).unwrap();
        world.host_object_mut(target).unwrap().motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(target, goal, &[]));
        assert_eq!(world.pathfinding_ground_goal(GridPos::new(15, 10)), Some(target));
        ids.push((mover, target));
    }
    assert_eq!(ids[0], ids[1]);
    let observe = |world: &GameLogic, mover| {
        let mut destination = goal;
        assert!(world.adjust_to_possible_destination(mover, &mut destination));
        destination == goal
    };
    assert!(!observe(&worlds[0], ids[0].0));
    assert!(observe(&worlds[1], ids[1].0));

    let mut saves = SaveFileManager::with_save_directory(directory.path());
    saves.init().unwrap();
    let info = SaveGameInfo {
        pristine_map_name: None,
        filename: "destination".into(),
        display_name: "Destination ownership".into(),
        description: String::new(),
        map_name: map.to_string_lossy().into_owned(),
        campaign_side: None,
        mission_number: None,
        save_date: std::time::UNIX_EPOCH + std::time::Duration::from_secs(1),
        game_version: env!("CARGO_PKG_VERSION").into(),
        play_time: std::time::Duration::ZERO,
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    };
    saves.save_game("destination-a", &worlds[0], &info).unwrap();
    saves.save_game("destination-b", &worlds[1], &info).unwrap();
    let mut restored = [receiving_world(&map), receiving_world(&map)];
    saves.load_game("destination-a", &mut restored[0]).unwrap();
    saves.load_game("destination-b", &mut restored[1]).unwrap();
    for index in [0, 1, 0, 1] {
        let expected = if index == 0 { Relationship::Allies } else { Relationship::Enemies };
        assert_eq!(restored[index].player_relationship(1, 2), expected);
        assert_eq!(
            restored[index].object_relationship(
                restored[index].host_object(ids[index].0).unwrap(),
                restored[index].host_object(ids[index].1).unwrap(),
            ),
            expected,
        );
        assert_eq!(restored[index].pathfinding_ground_goal(GridPos::new(15, 10)), Some(ids[index].1));
        assert_eq!(observe(&restored[index], ids[index].0), index == 1);
        assert_eq!(observe(&worlds[index], ids[index].0), index == 1);
    }
}

#[test]
fn ground_goal_lifecycle_uses_live_geometry_in_each_world() {
    use generals_main::game_logic::pathfinding::GridPos;
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("GoalLiveGeometry.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let mut owner = world(&map);
    let mut peer = world(&map);
    owner
        .definitions.templates
        .get_mut("RetryWalker")
        .unwrap()
        .geometry.geometry_info
        .major_radius = 20.0;
    let start = Vec3::new(100.0, 0.0, 100.0);
    let goal = Vec3::new(150.0, 0.0, 100.0);
    let id = owner
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(id, peer_id);
    for world in [&mut owner, &mut peer] {
        let unit = world.host_object_mut(id).unwrap();
        unit.display.selection_radius = 1.0;
        unit.motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(id, goal, &[]));
    }
    let edge = GridPos::new(13, 8);
    let center = GridPos::new(15, 10);
    assert_eq!(
        owner.pathfinding_ground_goal(edge),
        Some(id),
        "live wide shape must register its complete footprint"
    );
    assert_eq!(
        peer.pathfinding_ground_goal(edge),
        None,
        "the peer has a narrow shape"
    );
    assert_eq!(peer.pathfinding_ground_goal(center), Some(id));

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let mut restored = world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let (x, y) = restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell;
    assert_eq!(
        restored.pathfinding_ground_goal(GridPos::new(x - 2, y - 2)),
        Some(id),
        "load must register the live wide footprint"
    );

    owner
        .definitions.templates
        .get_mut("RetryWalker")
        .unwrap()
        .geometry.geometry_info
        .major_radius = 1.0;
    let other = owner
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    owner.host_object_mut(other).unwrap().motion.navigation.is_final_goal = true;
    assert!(owner.assign_unit_path_exact(other, goal, &[]));
    assert_eq!(owner.pathfinding_ground_goal(center), Some(other));
    assert!(owner.unit_command_tighten_to(id, Vec3::new(190.0, 0.0, 190.0)));
    assert_eq!(
        owner.pathfinding_ground_goal(edge),
        None,
        "removal must clear the live footprint"
    );
    assert_eq!(
        owner.pathfinding_ground_goal(center),
        Some(other),
        "removal must keep the newer owner's cell"
    );
    assert_eq!(
        peer.pathfinding_ground_goal(center),
        Some(id),
        "the peer world must remain unchanged"
    );
    restored.destroy_object(id).unwrap();
    restored.update_with_dt(1.0 / 30.0);
    assert!(
        restored.host_object(id).is_none(),
        "the actor must reach physical retirement"
    );
    assert_eq!(
        restored.pathfinding_ground_goal(GridPos::new(x - 2, y - 2)),
        None,
        "physical retirement must clear the live footprint"
    );
}

#[test]
fn aircraft_goal_lifecycle_uses_live_geometry_in_each_world() {
    use generals_main::game_logic::pathfinding::GridPos;
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("AircraftGoalLiveGeometry.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let mut owner = aircraft_world(&map);
    let mut peer = aircraft_world(&map);
    owner
        .definitions.templates
        .get_mut("RetryFlyer")
        .unwrap()
        .geometry.geometry_info
        .major_radius = 20.0;
    let start = Vec3::new(100.0, 0.0, 100.0);
    let goal = Vec3::new(150.0, 0.0, 100.0);
    let id = owner
        .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, start)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(id, peer_id);
    for world in [&mut owner, &mut peer] {
        let unit = world.host_object_mut(id).unwrap();
        unit.display.selection_radius = 1.0;
        unit.motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(id, goal, &[]));
    }
    let edge = GridPos::new(13, 8);
    let center = GridPos::new(15, 10);
    assert_eq!(
        owner.pathfinding_aircraft_goal(edge),
        Some(id),
        "the wide live shape must register all aircraft cells"
    );
    assert_eq!(
        peer.pathfinding_aircraft_goal(edge),
        None,
        "the peer has a smaller shape"
    );
    assert_eq!(peer.pathfinding_aircraft_goal(center), Some(id));
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let mut restored = aircraft_world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let (x, y) = restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell;
    assert_eq!(
        restored.pathfinding_aircraft_goal(GridPos::new(x - 2, y - 2)),
        Some(id),
        "load must register the live aircraft footprint"
    );
    assert!(owner.unit_command_tighten_to(id, Vec3::new(190.0, 0.0, 190.0)));
    assert_eq!(
        owner.pathfinding_aircraft_goal(edge),
        None,
        "removal must clear the live aircraft footprint"
    );
    assert_eq!(
        peer.pathfinding_aircraft_goal(center),
        Some(id),
        "the peer world must remain unchanged"
    );
    restored.destroy_object(id).unwrap();
    restored.update_with_dt(1.0 / 30.0);
    assert!(
        restored.host_object(id).is_none(),
        "the aircraft must reach physical retirement"
    );
    assert_eq!(
        restored.pathfinding_aircraft_goal(GridPos::new(x - 2, y - 2)),
        None,
        "physical retirement must clear the live aircraft footprint"
    );
}

#[test]
fn off_grid_ground_goal_releases_the_edge_before_and_after_save() {
    use generals_main::game_logic::pathfinding::GridPos;
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("OffGridGoal.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let mut owner = world(&map);
    let mut peer = world(&map);
    for world in [&mut owner, &mut peer] {
        world
            .definitions.templates
            .get_mut("RetryWalker")
            .unwrap()
            .geometry.geometry_info
            .major_radius = 20.0;
    }
    let start = Vec3::new(100.0, 0.0, 100.0);
    let goal = Vec3::new(-10.0, 0.0, 50.0);
    let id = owner
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(id, peer_id);
    for world in [&mut owner, &mut peer] {
        world.host_object_mut(id).unwrap().motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(id, goal, &[]));
        assert_eq!(world.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, (-1, 5));
    }
    let edge = GridPos::new(0, 3);
    assert_eq!(owner.pathfinding_ground_goal(edge), Some(id));
    let builder = SnapshotBuilder::new();
    let active = builder.create_world_snapshot(&owner).unwrap();
    let mut restored = world(&map);
    restored
        .definitions.templates
        .get_mut("RetryWalker")
        .unwrap()
        .geometry.geometry_info
        .major_radius = 20.0;
    builder
        .restore_from_snapshot(&active, &mut restored)
        .unwrap();
    for session in [&mut owner, &mut restored] {
        assert_eq!(session.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, (-1, 5));
        assert_eq!(session.pathfinding_ground_goal(edge), Some(id));
        assert!(session.unit_command_tighten_to(id, Vec3::new(190.0, 0.0, 190.0)));
        assert_eq!(
            session.host_object(id).unwrap().motion.navigation.pathfind_goal_cell,
            (-1, -1)
        );
        assert_eq!(session.pathfinding_ground_goal(edge), None);
    }
    let cleared = builder.create_world_snapshot(&owner).unwrap();
    builder
        .restore_from_snapshot(&cleared, &mut restored)
        .unwrap();
    assert_eq!(restored.pathfinding_ground_goal(edge), None);
    assert_eq!(peer.pathfinding_ground_goal(edge), Some(id));
    peer.reset();
    assert_eq!(peer.pathfinding_ground_goal(edge), None);
}

#[test]
fn possible_destination_uses_the_receiving_worlds_wide_unit_footprint() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("WideDestination.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();

    let mut owner = world(&map);
    let mut peer = world(&map);
    let shape = generals_main::game_logic::HostGeometryInfo {
        major_radius: 6.0,
        ..Default::default()
    };
    for world in [&mut owner, &mut peer] {
        world
            .definitions.templates
            .get_mut("RetryWalker")
            .unwrap()
            .geometry.geometry_info = shape;
    }
    let start = Vec3::new(30.0, 0.0, 30.0);
    let owner_id = owner
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(owner_id, peer_id);
    // Model a stale selection cache while the live Thing geometry remains 6.
    owner.host_object_mut(owner_id).unwrap().display.selection_radius = 1.0;
    peer.host_object_mut(peer_id).unwrap().display.selection_radius = 1.0;
    let (width, height, mut mask) = owner.snapshot_pathfinding_passability();
    for (x, y) in [(5, 6), (7, 5)] {
        mask[(y * width + x) as usize] = true;
    }
    assert!(owner.restore_pathfinding_passability(width, height, &mask));
    let original = Vec3::new(60.0, 0.0, 60.0);
    let mut owner_dest = original;
    let mut peer_dest = original;
    assert!(owner.adjust_to_possible_destination(owner_id, &mut owner_dest));
    assert!(peer.adjust_to_possible_destination(peer_id, &mut peer_dest));
    assert_eq!(
        (
            (owner_dest.x / 10.0).floor() as i32,
            (owner_dest.z / 10.0).floor() as i32
        ),
        (7, 7)
    );
    assert_eq!(
        peer_dest, original,
        "another session's blockers changed the destination"
    );
}

#[test]
fn possible_destination_interleaves_receiver_policies_across_worlds_and_restore() {
    // AIPathfind.cpp:4900-4955 derives each query's ignored ID and aircraft
    // policy from its receiver, rather than from the previous query.
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("InterleavedDestinations.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();

    let goal = Vec3::new(150.0, 0.0, 100.0);
    let mut worlds = [aircraft_world(&map), aircraft_world(&map)];
    let mut ids = Vec::new();
    for world in &mut worlds {
        let ground = world.create_object_for_player("RetryGroundUnit", MOVEMENT_OWNER, Vec3::new(60.0, 0.0, 100.0)).unwrap();
        let ignored = world.create_object_for_player("RetryGroundUnit", MOVEMENT_OWNER, Vec3::new(70.0, 0.0, 100.0)).unwrap();
        let aircraft = world.create_object_for_player("RetryFlyer", MOVEMENT_OWNER, Vec3::new(80.0, 0.0, 100.0)).unwrap();
        let reservation = world.create_object_for_player("RetryGroundUnit", MOVEMENT_OWNER, Vec3::new(90.0, 0.0, 100.0)).unwrap();
        world.host_object_mut(reservation).unwrap().motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(reservation, goal, &[]));
        mark_unit_moving(world, reservation);
        world.host_object_mut(ignored).unwrap().motion.blocking.ignored_obstacle_id = Some(reservation);
        ids.push((ground, ignored, aircraft, reservation));
    }
    assert_eq!(ids[0], ids[1]);
    let (ground, ignored, aircraft, _) = ids[0];
    let saved = xfer_world_snapshot(&worlds[0]);
    let mut restored = aircraft_world(&map);
    SnapshotBuilder::new().restore_from_snapshot(&saved, &mut restored).unwrap();
    let query = |world: &GameLogic, object, expected| {
        let mut destination = goal;
        assert!(world.adjust_to_possible_destination(object, &mut destination));
        assert_eq!(destination == goal, expected);
    };
    query(&worlds[0], ground, false);
    query(&worlds[1], aircraft, true);
    query(&restored, ignored, true);
    query(&worlds[1], ground, false);
    query(&worlds[0], ignored, true);
    query(&restored, aircraft, true);
    query(&restored, ground, false);
}

#[test]
fn possible_destination_uses_the_receiving_actors_own_goal() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("DestinationReceiver.map");
    let mut data = DataChunkOutput::new();
    data.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        data.write_int(value);
    }
    for _ in 0..1681 {
        data.write_byte(0);
    }
    data.close_data_chunk();
    data.open_data_chunk("ObjectsList", 3);
    data.close_data_chunk();
    std::fs::write(&map, data.into_ckmp_bytes()).unwrap();
    let mut owner = world(&map);
    let mut peer = world(&map);
    let start = Vec3::new(100.0, 0.0, 100.0);
    let goal = Vec3::new(150.0, 0.0, 100.0);
    let a = owner
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let b = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(a, b);
    for world in [&mut owner, &mut peer] {
        world.host_object_mut(a).unwrap().motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(a, goal, &[]));
    }
    let other = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    peer.host_object_mut(other).unwrap().motion.navigation.is_final_goal = true;
    assert!(peer.assign_unit_path_exact(other, goal, &[]));
    let mut owner_dest = goal;
    let mut peer_dest = goal;
    assert!(owner.adjust_to_possible_destination(a, &mut owner_dest));
    assert!(peer.adjust_to_possible_destination(b, &mut peer_dest));
    assert_eq!(
        owner_dest, goal,
        "the receiving actor must recognize its own registered goal"
    );
    assert_ne!(
        peer_dest, goal,
        "another actor's goal in the peer world must remain occupied"
    );
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let mut restored = world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    peer.reset();
    for world in [&owner, &restored] {
        let mut after_load = goal;
        assert!(world.adjust_to_possible_destination(a, &mut after_load));
        assert_eq!(
            after_load, goal,
            "save/load or a peer reset changed the receiver's own goal"
        );
    }
}
