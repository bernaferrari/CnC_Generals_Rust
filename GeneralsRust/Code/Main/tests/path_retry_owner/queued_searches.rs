use super::*;

#[test]
fn delayed_request_runs_on_its_actor_deadline_after_save_and_interleaving() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("Retry.map");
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

    let mut original = world(&map);
    let mut restored = world(&map);
    let mut other = world(&map);
    let id = original
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let other_id = other
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    assert_eq!(id, other_id);
    original.set_current_frame(10);
    other.set_current_frame(90);
    original.host_object_mut(id).unwrap().motion.navigation.path_timestamp = 10;
    other.host_object_mut(other_id).unwrap().motion.navigation.path_timestamp = 90;
    let goal = Vec3::new(100.0, 0.0, 150.0);
    assert!(original.assign_unit_path(id, goal, &[]));
    assert!(other.assign_unit_path(other_id, Vec3::new(150.0, 0.0, 100.0), &[]));
    assert_eq!(original.host_object(id).unwrap().motion.navigation.queue_for_path_frame, 40);
    assert_eq!(
        other.host_object(other_id).unwrap().motion.navigation.queue_for_path_frame,
        120
    );
    assert!(original.snapshot_pending_host_paths().is_empty());

    // C++ queueForPath ignores an ID that is already queued. In particular,
    // retrying it must not discard FollowPath goals added to that request.
    let queued = other
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(200.0, 0.0, 100.0))
        .unwrap();
    let first = Vec3::new(200.0, 0.0, 150.0);
    let appended = Vec3::new(250.0, 0.0, 150.0);
    assert!(other.assign_unit_path(queued, first, &[Vec3::new(200.0, 0.0, 125.0)]));
    assert!(other.append_unit_waypoint(queued, appended));
    other.host_object_mut(queued).unwrap().motion.navigation.queue_for_path_frame = 90;

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.host_object(id).unwrap().motion.navigation.queue_for_path_frame, 40);

    for step in 0..30 {
        original.update_with_dt(1.0 / 30.0);
        other.update_with_dt(1.0 / 30.0);
        restored.update_with_dt(1.0 / 30.0);
        if step == 0 {
            assert_eq!(
                other
                    .host_object(queued)
                    .unwrap()
                    .movement
                    .path
                    .last()
                    .copied(),
                Some(appended)
            );
        }
        for world in [&original, &restored] {
            assert!(world.host_object(id).unwrap().motion.navigation.waiting_for_path);
            assert_eq!(world.host_object(id).unwrap().motion.navigation.queue_for_path_frame, 40);
            assert!(world.snapshot_pending_host_paths().is_empty());
        }
    }
    for world in [&mut original, &mut restored] {
        world.update_with_dt(1.0 / 30.0);
        let unit = world.host_object(id).unwrap();
        assert_eq!(unit.motion.navigation.queue_for_path_frame, 0);
        assert!(
            !unit.motion.navigation.waiting_for_path,
            "AI must enqueue and the pathfinder must run"
        );
        assert_eq!(unit.movement.path.last().copied(), Some(goal));
    }
    assert_eq!(
        original.host_object(id).unwrap().movement.path,
        restored.host_object(id).unwrap().movement.path
    );
}

#[test]
fn queued_search_uses_the_current_owners_locomotor_surfaces() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("LiveSurfaces.map");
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

    let mut ground = world(&map);
    let mut changed = world(&map);
    let start = Vec3::new(100.0, 0.0, 100.0);
    let goal = Vec3::new(100.0, 0.0, 150.0);
    let mut ids = Vec::new();
    for world in [&mut ground, &mut changed] {
        let id = world
            .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
            .unwrap();
        assert!(world.assign_unit_path(id, goal, &[]));
        assert!(world.host_object(id).unwrap().motion.navigation.waiting_for_path);
        ids.push(id);
    }
    assert_eq!(ids[0], ids[1]);
    changed.host_object_mut(ids[1]).unwrap().motion.locomotor.locomotor_surfaces =
        generals_sim::pathfinding::SURFACE_WATER;
    // C++ findPath fails on the invalid surface, then findClosestPath enters
    // tunneling from the invalid start and may reach the requested goal.
    let builder = generals_main::save_load::SnapshotBuilder::new();
    use generals_main::save_load::{ WorldSnapshot};
    let snapshot = builder.create_world_snapshot(&changed).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut restored = world(&map);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        restored.host_object(ids[1]).unwrap().motion.locomotor.locomotor_surfaces,
        generals_sim::pathfinding::SURFACE_WATER
    );
    ground.update_with_dt(1.0 / 30.0);
    changed.update_with_dt(1.0 / 30.0);
    restored.update_with_dt(1.0 / 30.0);
    let ground_unit = ground.host_object(ids[0]).unwrap();
    let water_unit = changed.host_object(ids[1]).unwrap();
    let restored_unit = restored.host_object(ids[1]).unwrap();
    assert_eq!(ground_unit.movement.path.last().copied(), Some(goal));
    assert!(
        !ground_unit.motion.blocking.retry_path,
        "ground route should not need closest-path fallback"
    );
    assert!(
        water_unit.motion.blocking.retry_path,
        "water-only mover must take the original closest-path fallback"
    );
    assert_eq!(
        water_unit.movement.path.last().copied(),
        Some(Vec3::new(105.0, 0.0, 155.0)),
        "the original closest search ends at the adjusted goal cell after tunneling"
    );
    assert_eq!(
        restored_unit.movement.path, water_unit.movement.path,
        "the queued tunneling route must survive save/load"
    );
    assert_eq!(restored_unit.motion.blocking.retry_path, water_unit.motion.blocking.retry_path);
    assert_eq!(
        water_unit.motion.locomotor.locomotor_surfaces,
        generals_sim::pathfinding::SURFACE_WATER
    );
}
