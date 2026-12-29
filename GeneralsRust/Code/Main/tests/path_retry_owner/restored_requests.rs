use super::*;

#[test]
fn loading_ground_ai_rebuilds_idle_and_moving_goals_in_receiving_session() {
    use generals_main::game_logic::pathfinding::{GridPos, PathfindingGrid};
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("GroundRestore.map");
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

    let mut source = world(&map);
    let mut peer = world(&map);
    let idle_pos = Vec3::new(100.0, 0.0, 100.0);
    let moving_pos = Vec3::new(200.0, 0.0, 100.0);
    let mut ids = Vec::new();
    for world in [&mut source, &mut peer] {
        let idle = world
            .create_object_for_player("RetryWalker", MOVEMENT_OWNER, idle_pos)
            .unwrap();
        let moving = world
            .create_object_for_player("RetryWideWalker", MOVEMENT_OWNER, moving_pos)
            .unwrap();
        ids.push((idle, moving));
    }
    assert_eq!(ids[0], ids[1]);
    let (idle, moving) = ids[0];
    assert!(PathfindingGrid::is_doing_ground_movement_full(
        source.host_object(idle).unwrap()
    ));
    assert_eq!(
        PathfindingGrid::radius_and_center(
            source.host_object(moving).unwrap().display.selection_radius,
            10.0
        ),
        (1, false)
    );
    source.host_object_mut(moving).unwrap().motion.navigation.is_final_goal = true;
    assert!(source.assign_unit_path(moving, Vec3::new(250.0, 0.0, 150.0), &[]));
    for _ in 0..3 {
        source.update_with_dt(1.0 / 30.0);
    }
    mark_unit_moving(&mut source, moving);
    let saved = source.host_object(moving).unwrap().motion.navigation.pathfind_goal_cell;
    assert!(saved.0 >= 0 && saved.1 >= 0);
    assert!(!source.host_object(idle).unwrap().host_ai_is_moving());
    {
        let actor = source.host_object_mut(idle).unwrap();
        actor.motion.navigation.pathfind_goal_layer = 2;
        actor.motion.navigation.pathfind_goal_on_ground = false;
    }
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();

    let idle_actor = restored.host_object(idle).unwrap();
    assert_eq!(idle_actor.motion.navigation.pathfind_goal_cell, (10, 10));
    assert_eq!(idle_actor.motion.navigation.pathfind_goal_layer, 1);
    assert!(idle_actor.motion.navigation.pathfind_goal_on_ground);
    assert_eq!(
        restored.pathfinding_ground_goal(GridPos::new(10, 10)),
        Some(idle)
    );
    let moving_actor = restored.host_object(moving).unwrap();
    assert!(moving_actor.host_ai_is_moving());
    assert_eq!(moving_actor.motion.navigation.pathfind_goal_cell, saved, "load must not shift a wide footprint");
    assert_eq!(
        moving_actor.motion.navigation.pathfind_goal_layer,
        moving_actor.motion.pathfind_layer
    );
    assert_eq!(
        restored.pathfinding_ground_goal(GridPos::new(saved.0, saved.1)),
        Some(moving)
    );
    assert_eq!(peer.pathfinding_ground_goal(GridPos::new(10, 10)), None);
}

#[test]
fn current_and_destination_layers_survive_snapshot_independently_per_session() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("ObjectLayer.map");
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

    let mut source = world(&map);
    let mut peer = world(&map);
    let position = Vec3::new(100.0, 0.0, 100.0);
    let id = source
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, position)
        .unwrap();
    assert_eq!(
        peer.create_object_for_player("RetryWalker", MOVEMENT_OWNER, position)
            .unwrap(),
        id
    );
    {
        let actor = source.host_object_mut(id).unwrap();
        actor.motion.pathfind_layer = 3;
        actor.motion.navigation.pathfind_goal_layer = 2;
        actor.motion.navigation.pathfind_goal_on_ground = false;
    }
    peer.host_object_mut(id).unwrap().motion.pathfind_layer = 4;
    // A moving AI with no saved goal leaves both layer fields unchanged during
    // C++ loadPostProcess; idle AI instead registers its current layer.
    mark_unit_moving(&mut source, id);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let actor = restored.host_object(id).unwrap();
    assert_eq!(actor.motion.pathfind_layer, 3);
    assert_eq!(actor.motion.navigation.pathfind_goal_layer, 2);
    assert!(!actor.motion.navigation.pathfind_goal_on_ground);
    assert_eq!(peer.host_object(id).unwrap().motion.pathfind_layer, 4);

    let mut invalid_layer = builder.create_world_snapshot(&source).unwrap();
    let layer = &mut invalid_layer.objects.get_mut(&id).unwrap().lifecycle.current_layer;
    assert_eq!(*layer, Some(3));
    *layer = Some(u8::MAX);
    restored.set_current_frame(7);
    assert!(builder.restore_from_snapshot(&invalid_layer, &mut restored).is_err());
    assert_eq!(restored.get_current_frame(), 7);
    assert_eq!(restored.host_object(id).unwrap().motion.pathfind_layer, 3);

    let mut ground = snapshot;
    ground.objects.get_mut(&id).unwrap().lifecycle.current_layer = None;
    let mut ground_restored = world(&map);
    builder.restore_from_snapshot(&ground, &mut ground_restored).unwrap();
    let actor = ground_restored.host_object(id).unwrap();
    assert_eq!(actor.motion.pathfind_layer, 1);
    assert_eq!(actor.motion.navigation.pathfind_goal_layer, 2);
}

#[test]
fn loading_moving_wide_aircraft_preserves_exact_saved_footprint() {
    use generals_main::game_logic::pathfinding::{GridPos, PathfindingGrid};

    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("WideAircraft.map");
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

    let mut source = aircraft_world(&map);
    let mut peer = aircraft_world(&map);
    let position = Vec3::new(100.0, 0.0, 100.0);
    let id = source
        .create_object_for_player("RetryWideFlyer", MOVEMENT_OWNER, position)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryWideFlyer", MOVEMENT_OWNER, position)
        .unwrap();
    assert_eq!(id, peer_id);
    let (radius, centered) =
        PathfindingGrid::radius_and_center(source.host_object(id).unwrap().display.selection_radius, 10.0);
    assert_eq!((radius, centered), (1, false));
    source.host_object_mut(id).unwrap().motion.navigation.is_final_goal = true;
    assert!(source.assign_unit_path(id, Vec3::new(150.0, 0.0, 150.0), &[]));
    for _ in 0..2 {
        source.update_with_dt(1.0 / 30.0);
    }
    mark_unit_moving(&mut source, id);
    let saved = source.host_object(id).unwrap().motion.navigation.pathfind_goal_cell;
    assert!(saved.0 >= 0 && saved.1 >= 0);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = aircraft_world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert!(restored.host_object(id).unwrap().host_ai_is_moving());
    assert_eq!(restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, saved);
    assert_eq!(source.pathfinding_aircraft_goal(GridPos::new(saved.0, saved.1)), Some(id));
    // Check both edges and the surrounding empty cells. Recomputing the
    // footprint from the cell center shifts a wide aircraft by one cell.
    for x in saved.0 - 2..=saved.0 + 2 {
        for y in saved.1 - 2..=saved.1 + 2 {
            let cell = GridPos::new(x, y);
            assert_eq!(restored.pathfinding_aircraft_goal(cell), source.pathfinding_aircraft_goal(cell));
            assert_eq!(peer.pathfinding_aircraft_goal(cell), None);
        }
    }
}

#[test]
fn loading_idle_aircraft_does_not_invent_a_goal_before_its_first_tick() {
    use generals_main::game_logic::pathfinding::GridPos;

    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("IdleAircraft.map");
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

    let mut source = aircraft_world(&map);
    let mut peer = aircraft_world(&map);
    let position = Vec3::new(100.0, 0.0, 100.0);
    let id = source
        .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, position)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, position)
        .unwrap();
    assert_eq!(id, peer_id);
    let actor = source.host_object(id).unwrap();
    assert!(actor.has_ai_update_interface());
    assert!(!actor.host_ai_is_moving());
    assert!(generals_main::game_logic::pathfinding::PathfindingGrid::is_aircraft_that_adjusts_destination(actor));
    assert_eq!(actor.motion.navigation.pathfind_goal_cell, (-1, -1));
    let cell = GridPos::new(10, 10);
    assert_eq!(peer.pathfinding_aircraft_goal(cell), None);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = aircraft_world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, (-1, -1));
    assert_eq!(source.pathfinding_aircraft_goal(cell), None);
    assert_eq!(restored.pathfinding_aircraft_goal(cell), None);
    assert_eq!(peer.pathfinding_aircraft_goal(cell), None);
}

#[test]
fn aircraft_goal_overwrite_survives_rebuild_without_reviving_previous_owner() {
    use generals_main::game_logic::pathfinding::GridPos;
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("GoalOrder.map");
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
    let mut ids = Vec::new();
    for world in [&mut owner, &mut peer] {
        let low = world
            .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, Vec3::new(100.0, 0.0, 100.0))
            .unwrap();
        let high = world
            .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, Vec3::new(110.0, 0.0, 100.0))
            .unwrap();
        let ground_a = world
            .create_object_for_player("RetryGroundUnit", MOVEMENT_OWNER, Vec3::new(250.0, 0.0, 250.0))
            .unwrap();
        let ground_b = world
            .create_object_for_player("RetryGroundUnit", MOVEMENT_OWNER, Vec3::new(260.0, 0.0, 250.0))
            .unwrap();
        ids.push((low, high, ground_a, ground_b));
    }
    assert_eq!(ids[0], ids[1]);
    let (low, high, ground_a, ground_b) = ids[0];
    let goal = Vec3::new(150.0, 0.0, 150.0);
    for (world, order) in [(&mut owner, [high, low]), (&mut peer, [low, high])] {
        for id in order {
            world.host_object_mut(id).unwrap().motion.navigation.is_final_goal = true;
            assert!(world.assign_unit_path(id, goal, &[]));
            for _ in 0..2 {
                world.update_with_dt(1.0 / 30.0);
            }
        }
    }
    let (x, y) = owner.host_object(low).unwrap().motion.navigation.pathfind_goal_cell;
    assert_eq!(owner.host_object(high).unwrap().motion.navigation.pathfind_goal_cell, (x, y));
    let cell = GridPos::new(x, y);
    assert_eq!(owner.pathfinding_aircraft_goal(cell), Some(low));
    assert_eq!(peer.pathfinding_aircraft_goal(cell), Some(high));
    for world in [&mut owner, &mut peer] {
        mark_unit_moving(world, low);
        mark_unit_moving(world, high);
    }

    // The last claimant wins, even with identical object IDs and positions.
    // Replaying the object list in either order would lose one of these cases.
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let mut restored = aircraft_world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert!(restored.host_object(low).unwrap().host_ai_is_moving());
    assert_eq!(restored.pathfinding_aircraft_goal(cell), Some(low));
    let peer_snapshot = builder.create_world_snapshot(&peer).unwrap();
    let mut restored_peer = aircraft_world(&map);
    builder
        .restore_from_snapshot(&peer_snapshot, &mut restored_peer)
        .unwrap();
    assert_eq!(restored_peer.pathfinding_aircraft_goal(cell), Some(high));
    assert_eq!(peer.pathfinding_aircraft_goal(cell), Some(high));

    assert!(owner.assign_unit_path(ground_a, Vec3::new(300.0, 0.0, 250.0), &[]));
    for _ in 0..3 {
        owner.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(
        owner.pathfinding_aircraft_goal(cell),
        Some(low),
        "rebuild changed registration order"
    );
    assert!(owner.unit_command_tighten_to(low, Vec3::new(190.0, 0.0, 190.0)));
    assert_eq!(owner.pathfinding_aircraft_goal(cell), None);
    assert!(owner.assign_unit_path(ground_b, Vec3::new(300.0, 0.0, 260.0), &[]));
    for _ in 0..3 {
        owner.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(
        owner.pathfinding_aircraft_goal(cell),
        None,
        "overwritten owner returned"
    );
    assert_eq!(peer.pathfinding_aircraft_goal(cell), Some(high));
    peer.destroy_object(high).unwrap();
    for _ in 0..2 {
        peer.update_with_dt(1.0 / 30.0);
    }
    assert!(peer.host_object(high).is_none());
    assert_eq!(peer.pathfinding_aircraft_goal(cell), None);
    peer.reset();
    assert_eq!(peer.pathfinding_aircraft_goal(cell), None);
    assert_eq!(owner.pathfinding_aircraft_goal(cell), None);
}

#[test]
fn removed_ground_goal_does_not_return_when_occupancy_is_rebuilt() {
    use generals_main::game_logic::pathfinding::GridPos;
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("GroundGoal.map");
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
    let id = owner
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(id, peer_id);
    for world in [&mut owner, &mut peer] {
        let unit = world.host_object_mut(id).unwrap();
        unit.display.selection_radius = 2.0;
        unit.motion.navigation.is_final_goal = true;
        assert!(world.assign_unit_path_exact(id, goal, &[]));
    }
    let (x, y) = owner.host_object(id).unwrap().motion.navigation.pathfind_goal_cell;
    let cell = GridPos::new(x, y);
    assert_eq!(owner.pathfinding_ground_goal(cell), Some(id));
    owner.override_world_size(500.0, 500.0);
    assert_eq!(
        owner.pathfinding_ground_goal(cell),
        Some(id),
        "grid replacement lost the registered goal"
    );
    assert_eq!(
        peer.pathfinding_ground_goal(cell),
        Some(id),
        "grid replacement affected another session"
    );
    assert!(owner.unit_command_tighten_to(id, Vec3::new(150.0, 0.0, 150.0)));
    assert_eq!(owner.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, (-1, -1));
    assert_eq!(
        owner.host_object(id).unwrap().movement.path.last(),
        Some(&goal)
    );
    assert_eq!(
        owner.pathfinding_ground_goal(cell),
        None,
        "old path retained a removed goal"
    );
    assert_eq!(
        peer.pathfinding_ground_goal(cell),
        Some(id),
        "other session lost its goal"
    );
    assert!(peer.load_map(map.to_str().unwrap()));
    assert_eq!(
        peer.pathfinding_ground_goal(cell),
        None,
        "map replacement retained a retired actor's goal"
    );

    let mut layered = world(&map);
    let layered_id = layered
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let actor = layered.host_object_mut(layered_id).unwrap();
    actor.motion.navigation.pathfind_goal_cell = (15, 10);
    actor.motion.pathfind_layer = 2;
    actor.motion.navigation.pathfind_goal_layer = 2;
    actor.motion.navigation.pathfind_goal_on_ground = false;
    mark_unit_moving(&mut layered, layered_id);
    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&layered).unwrap();
    let mut restored = world(&map);
    builder
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    let actor = restored.host_object(layered_id).unwrap();
    assert_eq!(actor.motion.navigation.pathfind_goal_cell, (15, 10));
    assert_eq!(actor.motion.navigation.pathfind_goal_layer, 2);
    assert!(!actor.motion.navigation.pathfind_goal_on_ground);

    let mut malformed = builder.create_world_snapshot(&layered).unwrap();
    let ai = malformed
        .lifecycle_records
        .ai_teams
        .as_mut()
        .unwrap();
    assert_eq!(ai.goal_layers.len(), 1);
    ai.goal_layers[0].layer = 0;
    restored.set_current_frame(7);
    assert!(
        builder
            .restore_from_snapshot(&malformed, &mut restored)
            .is_err()
    );
    assert_eq!(restored.get_current_frame(), 7);
    assert!(layered.unit_command_tighten_to(layered_id, Vec3::new(160.0, 0.0, 160.0)));
    let actor = layered.host_object(layered_id).unwrap();
    assert_eq!(actor.motion.navigation.pathfind_goal_cell, (-1, -1));
    assert_eq!(
        actor.motion.navigation.pathfind_goal_layer, 2,
        "C++ retains destination layer after removeGoal"
    );
    let removed = builder.create_world_snapshot(&layered).unwrap();
    let mut removed_restored = world(&map);
    builder
        .restore_from_snapshot(&removed, &mut removed_restored)
        .unwrap();
    let actor = removed_restored.host_object(layered_id).unwrap();
    assert_eq!(actor.motion.navigation.pathfind_goal_cell, (-1, -1));
    assert_eq!(actor.motion.navigation.pathfind_goal_layer, 2);
}

#[test]
fn aircraft_registered_goal_is_owned_by_its_session_and_survives_save() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("AircraftGoal.map");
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
    let start = Vec3::new(100.0, 0.0, 100.0);
    let id = owner
        .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, start)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(id, peer_id);
    for world in [&mut owner, &mut peer] {
        let unit = world.host_object_mut(id).unwrap();
        unit.motion.navigation.is_final_goal = true;
    }
    assert!(owner.assign_unit_path(id, Vec3::new(100.0, 0.0, 150.0), &[]));
    assert!(peer.assign_unit_path(id, Vec3::new(150.0, 0.0, 100.0), &[]));
    let builder = SnapshotBuilder::new();
    let pending = builder.create_world_snapshot(&owner).unwrap();
    let ai = pending.lifecycle_records.ai_teams.as_ref().unwrap();
    assert!(ai.goal_layers.is_empty());
    assert_eq!(ai.pending_quick_goals, [id.0]);
    let mut invalid = builder.create_world_snapshot(&owner).unwrap();
    let ai = invalid.lifecycle_records.ai_teams.as_mut().unwrap();
    ai.pending_quick_goals.push(id.0);
    let mut rejected = aircraft_world(&map);
    rejected.set_current_frame(7);
    assert!(
        builder
            .restore_from_snapshot(&invalid, &mut rejected)
            .is_err()
    );
    assert_eq!(rejected.get_current_frame(), 7);
    let mut pending_restored = aircraft_world(&map);
    builder
        .restore_from_snapshot(&pending, &mut pending_restored)
        .unwrap();
    for _ in 0..2 {
        owner.update_with_dt(1.0 / 30.0);
        peer.update_with_dt(1.0 / 30.0);
        pending_restored.update_with_dt(1.0 / 30.0);
    }
    let goal = owner.host_object(id).unwrap().motion.navigation.pathfind_goal_cell;
    let peer_goal = peer.host_object(id).unwrap().motion.navigation.pathfind_goal_cell;
    let actor = owner.host_object(id).unwrap();
    assert_ne!(
        goal,
        (-1, -1),
        "aircraft goal: disabled={} waiting={} path={:?} loco={:?} appearance={:?} surfaces={} final={} adjusts={}",
        actor.is_disabled(),
        actor.motion.navigation.waiting_for_path,
        actor.movement.path,
        actor.motion.locomotor.cur_locomotor_name,
        actor.motion.locomotor.loco_appearance,
        actor.motion.locomotor.locomotor_surfaces,
        actor.motion.navigation.is_final_goal,
        actor.adjust_destinations()
    );
    assert_ne!(goal, peer_goal);
    assert_eq!(
        pending_restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell,
        goal
    );
    let goal_pos = generals_main::game_logic::pathfinding::GridPos::new(goal.0, goal.1);
    assert_eq!(owner.pathfinding_aircraft_goal(goal_pos), Some(id));

    mark_unit_moving(&mut owner, id);
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let mut restored = aircraft_world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert!(restored.host_object(id).unwrap().host_ai_is_moving());
    assert_eq!(restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, goal);
    assert_eq!(restored.pathfinding_aircraft_goal(goal_pos), Some(id));
    for world in [&owner, &restored] {
        let mut own_goal = Vec3::new(100.0, 0.0, 150.0);
        assert!(world.adjust_to_possible_destination(id, &mut own_goal));
        assert_eq!(
            own_goal,
            Vec3::new(100.0, 0.0, 150.0),
            "aircraft must recognize its own goal after restore"
        );
    }
    assert!(owner.unit_command_tighten_to(id, Vec3::new(150.0, 0.0, 150.0)));
    assert_eq!(owner.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, (-1, -1));
    assert_ne!(
        owner.pathfinding_aircraft_goal(goal_pos),
        Some(id),
        "rebuild resurrected the removed claim"
    );
    assert_eq!(peer.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, peer_goal);
    assert_eq!(restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, goal);

    let mut cancelled = aircraft_world(&map);
    let cancelled_id = cancelled
        .create_object_for_player("RetryFlyer", MOVEMENT_OWNER, start)
        .unwrap();
    cancelled
        .host_object_mut(cancelled_id)
        .unwrap()
        .motion.navigation.is_final_goal = true;
    assert!(cancelled.assign_unit_path(cancelled_id, Vec3::new(100.0, 0.0, 150.0), &[]));
    assert!(cancelled.unit_command_stop(cancelled_id).unwrap());
    for _ in 0..2 {
        cancelled.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(
        cancelled
            .host_object(cancelled_id)
            .unwrap()
            .motion.navigation.pathfind_goal_cell,
        (-1, -1)
    );
}
