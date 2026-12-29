use game_engine::common::{ini::ini_locomotor::LocomotorStore, system::DataChunkOutput};
use generals_main::game_logic::{
    GameLogic, GameMode, KindOf, ObjectId, Player, Team, ThingTemplate,
};
use generals_main::save_load::WorldSnapshot;
use glam::Vec3;
use std::path::Path;

#[path = "common/player_slots.rs"]
mod player_slots;

const WAYPOINT_OWNER: &str = "WaypointOwner";

fn admit_owner(world: &mut GameLogic) -> u32 {
    let [owner] = player_slots::free_player_ids(world);
    world.add_player(
        Player::new(owner, Team::USA, "Owner", true).with_script_identity(WAYPOINT_OWNER),
    );
    owner
}

fn assert_walker_owner(world: &GameLogic, unit: ObjectId, owner: u32) {
    assert_eq!(
        world.host_object(unit).unwrap().owner_player_id,
        Some(owner)
    );
    assert_eq!(
        world.get_player(owner).unwrap().map_side.map_player_name,
        WAYPOINT_OWNER
    );
}

fn write_waypoint_map(map: &Path) {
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
    std::fs::write(map, data.into_ckmp_bytes()).unwrap();
}

fn walker_world(map: &Path) -> (GameLogic, u32) {
    let mut world = GameLogic::new();
    let mut locomotors = LocomotorStore::new_owned();
    locomotors
        .apply_source(
            "Locomotor WaypointWalk
 Surfaces = GROUND
 Speed = 30
 Acceleration = 60
 TurnRate = 360
 Appearance = TWO_LEGS
End
",
        )
        .unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world
        .admit_object_ini_sources([(
            "WaypointWalk.ini".into(),
            "Object WaypointWalker
 KindOf = SELECTABLE INFANTRY
 Locomotor = SET_NORMAL WaypointWalk
 Body = ActiveBody Body
 MaxHealth = 100
 InitialHealth = 100
 End
 Behavior = AIUpdateInterface Brain
 End
End
"
            .into(),
        )])
        .unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(map.to_str().unwrap()));
    let owner = admit_owner(&mut world);
    (world, owner)
}

fn world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    let owner = admit_owner(&mut world);
    let mut template = ThingTemplate::new("WaypointInfantry");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    world.definitions.templates.insert("WaypointInfantry".into(), template);
    let unit = world
        .create_object_for_player("WaypointInfantry", owner, Vec3::ZERO)
        .expect("unit");
    (world, unit)
}

#[test]
fn appending_waypoints_keeps_the_current_movement_target_in_each_world() {
    let (mut first, first_id) = world();
    let (mut second, second_id) = world();
    assert_eq!(first_id, second_id);
    let first_goal = Vec3::new(80.0, 0.0, 0.0);
    let second_goal = Vec3::new(0.0, 0.0, 90.0);
    assert!(first.append_unit_waypoint(first_id, first_goal));
    assert!(second.append_unit_waypoint(second_id, second_goal));
    let first_target = first
        .host_object(first_id)
        .unwrap()
        .movement
        .target_position;
    let second_target = second
        .host_object(second_id)
        .unwrap()
        .movement
        .target_position;
    assert!(first_target.is_some());
    assert!(second_target.is_some());
    assert_eq!(
        first.host_object(first_id).unwrap().movement.path.last(),
        Some(&first_goal)
    );
    assert_eq!(
        second.host_object(second_id).unwrap().movement.path.last(),
        Some(&second_goal)
    );
    let first_path = first.host_object(first_id).unwrap().movement.path.clone();
    let appended_goal = Vec3::new(160.0, 0.0, 0.0);
    assert!(first.append_unit_waypoint(first_id, appended_goal));
    let updated_path = &first.host_object(first_id).unwrap().movement.path;
    assert!(updated_path.coords().starts_with(&first_path.coords()));
    assert_eq!(updated_path.last(), Some(&appended_goal));
    assert_eq!(
        first
            .host_object(first_id)
            .unwrap()
            .movement
            .target_position,
        first_target
    );
    assert_eq!(
        second
            .host_object(second_id)
            .unwrap()
            .movement
            .target_position,
        second_target
    );
}

#[test]
fn appending_to_an_unpathed_move_queues_after_the_active_goal() {
    let (mut world, id) = world();
    let current_goal = Vec3::new(80.0, 0.0, 0.0);
    let next_goal = Vec3::new(160.0, 0.0, 0.0);
    world.host_object_mut(id).unwrap().movement.target_position = Some(current_goal);

    assert!(world.append_unit_waypoint(id, next_goal));
    let movement = &world.host_object(id).unwrap().movement;
    assert_eq!(movement.target_position, Some(current_goal));
    assert_eq!(
        movement.path[movement.path.cursor_ordinal(&movement.path_cursor)],
        current_goal
    );
    assert_eq!(movement.path.last(), Some(&next_goal));
}

#[test]
fn first_waypoint_starts_on_the_first_path_segment() {
    let (mut world, id) = world();
    assert!(world.append_unit_waypoint(id, Vec3::new(80.0, 0.0, 0.0)));
    let movement = &world.host_object(id).unwrap().movement;
    assert_eq!(
        movement
            .path
            .get(movement.path.cursor_ordinal(&movement.path_cursor))
            .copied(),
        movement.target_position
    );
}

#[test]
fn appending_after_a_cell_center_keeps_the_requested_turn() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("CellCenterWaypoint.map");
    write_waypoint_map(&map);
    let (mut world, owner) = walker_world(&map);
    let id = world
        .create_object_for_player("WaypointWalker", owner, Vec3::new(105.0, 0.0, 105.0))
        .unwrap();
    // This click coincides with the last A* node. There is no separate
    // off-center correction node to identify it as a requested destination.
    let turn = Vec3::new(105.0, 0.0, 155.0);
    let end = Vec3::new(155.0, 0.0, 155.0);
    assert!(world.append_unit_waypoint(id, turn));
    assert!(world.append_unit_waypoint(id, end));
    let mut closest = f32::INFINITY;
    for _ in 0..300 {
        world.update();
        let position = world.host_object(id).unwrap().get_position();
        closest = closest.min(position.distance(turn));
        if position.distance(end) < 15.0 {
            assert!(closest < 15.0, "bypassed the requested turn by {closest}");
            return;
        }
    }
    panic!("walker did not finish both legs of the order");
}

#[test]
fn append_while_waiting_survives_the_pending_path_result() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("QueuedWaypoint.map");
    write_waypoint_map(&map);
    let make_world = || walker_world(&map);
    let (mut world, owner) = make_world();
    let (mut restored, _) = make_world();
    let id = world
        .create_object_for_player("WaypointWalker", owner, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let intermediate = Vec3::new(100.0, 0.0, 125.0);
    let first = Vec3::new(100.0, 0.0, 150.0);
    let second = Vec3::new(150.0, 0.0, 150.0);
    let third = Vec3::new(150.0, 0.0, 200.0);
    assert!(world.assign_unit_path(id, first, &[intermediate]));
    assert!(world.host_object(id).unwrap().motion.navigation.waiting_for_path);
    let builder = generals_main::save_load::SnapshotBuilder::new();
    assert!(world.append_unit_waypoint(id, second));
    assert!(world.append_unit_waypoint(id, third));
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&bytes).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_walker_owner(&restored, id, owner);
    let pending = restored.snapshot_pending_host_paths();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].unit_id, id);
    assert_eq!(pending[0].destination, first);
    assert_eq!(pending[0].waypoints, [intermediate]);
    assert_eq!(pending[0].follow_path_appends, [second, third]);
    world.update_with_dt(1.0 / 30.0);
    restored.update_with_dt(1.0 / 30.0);
    let unit = world.host_object(id).unwrap();
    let peer = restored.host_object(id).unwrap();
    assert_eq!(
        unit.movement.path, peer.movement.path,
        "pending append survives restore"
    );
    assert!(!unit.motion.navigation.waiting_for_path, "the queued search must run");
    assert_eq!(unit.movement.path.last().copied(), Some(third));
    assert!(
        unit.movement
            .path
            .iter()
            .any(|point| point.distance(first) < 0.1)
    );
    assert!(
        unit.movement
            .path
            .iter()
            .any(|point| point.distance(second) < 0.1)
    );
    let mut reached = [false; 3];
    for _ in 0..600 {
        world.update_with_dt(1.0 / 30.0);
        restored.update_with_dt(1.0 / 30.0);
        let unit = world.host_object(id).unwrap();
        let peer = restored.host_object(id).unwrap();
        assert_eq!(unit.get_position(), peer.get_position());
        for (index, goal) in [first, second, third].into_iter().enumerate() {
            if unit.get_position().distance(goal) < 15.0 {
                if index > 0 {
                    assert!(
                        reached[index - 1],
                        "reached goal {index} before its predecessor"
                    );
                }
                reached[index] = true;
            }
        }
        if reached[2] {
            break;
        }
    }
    assert_eq!(reached, [true; 3]);

    // A stop invalidates the actor's queued request; the pathfinder still
    // visits the queued ID but must not reissue its appended goals.
    let (mut stopped, stopped_owner) = make_world();
    let stopped_id = stopped
        .create_object_for_player(
            "WaypointWalker",
            stopped_owner,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    assert!(stopped.assign_unit_path(stopped_id, first, &[intermediate]));
    assert!(stopped.host_object(stopped_id).unwrap().motion.navigation.waiting_for_path);
    assert!(stopped.append_unit_waypoint(stopped_id, second));
    let other_id = stopped
        .create_object_for_player(
            "WaypointWalker",
            stopped_owner,
            Vec3::new(200.0, 0.0, 100.0),
        )
        .unwrap();
    let other_first = Vec3::new(200.0, 0.0, 150.0);
    let other_intermediate = Vec3::new(200.0, 0.0, 125.0);
    let other_second = Vec3::new(250.0, 0.0, 150.0);
    assert!(stopped.assign_unit_path(other_id, other_first, &[other_intermediate]));
    assert!(stopped.append_unit_waypoint(other_id, other_second));
    assert!(stopped.private_stop(stopped_id));
    let snapshot = builder.create_world_snapshot(&stopped).unwrap();
    let (mut stopped_restored, _) = make_world();
    builder
        .restore_from_snapshot(&snapshot, &mut stopped_restored)
        .unwrap();
    for receiver in [&mut stopped, &mut stopped_restored] {
        receiver.update_with_dt(1.0 / 30.0);
        let unit = receiver.host_object(stopped_id).unwrap();
        assert!(!unit.motion.navigation.waiting_for_path);
        assert!(
            unit.movement.target_position.is_none(),
            "stopped order resumed"
        );
        assert!(unit.movement.path.is_empty(), "stopped route was recreated");
        let other = receiver.host_object(other_id).unwrap();
        assert_eq!(other.movement.path.last().copied(), Some(other_second));
    }

    let (mut resetting, reset_owner) = make_world();
    let (mut peer, peer_owner) = make_world();
    for (receiver, receiver_owner) in [(&mut resetting, reset_owner), (&mut peer, peer_owner)] {
        let id = receiver
            .create_object_for_player(
                "WaypointWalker",
                receiver_owner,
                Vec3::new(100.0, 0.0, 100.0),
            )
            .unwrap();
        assert!(receiver.assign_unit_path(id, first, &[intermediate]));
        assert!(receiver.append_unit_waypoint(id, second));
        assert_eq!(receiver.snapshot_pending_host_paths().len(), 1);
    }
    resetting.reset();
    assert!(
        resetting.snapshot_pending_host_paths().is_empty(),
        "reset left an old path request"
    );
    assert_eq!(
        peer.snapshot_pending_host_paths().len(),
        1,
        "reset cleared another session"
    );
    let peer_id = peer.snapshot_pending_host_paths()[0].unit_id;
    peer.update_with_dt(1.0 / 30.0);
    assert_eq!(
        peer.host_object(peer_id)
            .unwrap()
            .movement
            .path
            .last()
            .copied(),
        Some(second),
        "the peer must still complete its pending path"
    );

    // A replacement load must retire the receiver's old queue, then admit
    // the saved requests in their original order, including same-ID entries.
    let (mut source, source_owner) = make_world();
    let (mut fresh, _) = make_world();
    let (mut untouched_peer, untouched_owner) = make_world();
    let a = source
        .create_object_for_player("WaypointWalker", source_owner, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let b = source
        .create_object_for_player("WaypointWalker", source_owner, Vec3::new(200.0, 0.0, 100.0))
        .unwrap();
    assert!(source.assign_unit_path(b, other_first, &[other_intermediate]));
    assert!(source.assign_unit_path(a, first, &[intermediate]));
    assert!(source.append_unit_waypoint(b, other_second));
    assert!(source.append_unit_waypoint(a, second));
    let saved_queue = source.snapshot_pending_host_paths();
    assert_eq!(
        saved_queue.iter().map(|q| q.unit_id).collect::<Vec<_>>(),
        vec![b, a]
    );
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let peer_unit = untouched_peer
        .create_object_for_player(
            "WaypointWalker",
            untouched_owner,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    assert!(untouched_peer.assign_unit_path(peer_unit, first, &[intermediate]));
    let obsolete = source
        .create_object_for_player("WaypointWalker", source_owner, Vec3::new(300.0, 0.0, 100.0))
        .unwrap();
    assert!(source.assign_unit_path(
        obsolete,
        Vec3::new(300.0, 0.0, 150.0),
        &[Vec3::new(300.0, 0.0, 125.0)]
    ));
    assert_eq!(source.snapshot_pending_host_paths().len(), 3);
    let sound_vol = saved.audio_policy.policy.volumes.sound;
    saved.audio_policy.policy.volumes.sound = f32::NAN;
    assert!(builder.restore_from_snapshot(&saved, &mut source).is_err());
    assert_eq!(
        source.snapshot_pending_host_paths().len(),
        3,
        "failed load changed the queue"
    );
    saved.audio_policy.policy.volumes.sound = sound_vol;
    let ai = saved.lifecycle_records.ai_teams.as_mut().unwrap();
    assert!(ai.pending_quick_goals.is_empty());
    let pending_order = &mut ai.pending_order;
    assert_eq!(pending_order.as_slice(), [b.0, a.0]);
    pending_order[1] = b.0;
    assert!(builder.restore_from_snapshot(&saved, &mut source).is_err());
    assert_eq!(
        source.snapshot_pending_host_paths().len(),
        3,
        "invalid queue changed the receiver"
    );
    let ai = saved.lifecycle_records.ai_teams.as_mut().unwrap();
    ai.pending_order[1] = a.0;
    builder.restore_from_snapshot(&saved, &mut source).unwrap();
    builder.restore_from_snapshot(&saved, &mut fresh).unwrap();
    for receiver in [&source, &fresh] {
        let queue = receiver.snapshot_pending_host_paths();
        assert_eq!(
            queue.iter().map(|q| q.unit_id).collect::<Vec<_>>(),
            vec![b, a]
        );
        for (actual, expected) in queue.iter().zip(&saved_queue) {
            assert_eq!(actual.destination, expected.destination);
            assert_eq!(actual.follow_path_appends, expected.follow_path_appends);
        }
    }
    assert_eq!(untouched_peer.snapshot_pending_host_paths().len(), 1);
    source.update_with_dt(1.0 / 30.0);
    fresh.update_with_dt(1.0 / 30.0);
    for (id, expected_goal) in [(b, other_second), (a, second)] {
        let original = source.host_object(id).unwrap();
        let restored = fresh.host_object(id).unwrap();
        assert_eq!(original.movement.path, restored.movement.path);
        assert_eq!(original.movement.path.last().copied(), Some(expected_goal));
    }

    let (mut empty_receiver, empty_owner) = make_world();
    let prior = empty_receiver
        .create_object_for_player("WaypointWalker", empty_owner, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    assert!(empty_receiver.assign_unit_path(prior, first, &[intermediate]));
    let empty = builder.create_world_snapshot(&make_world().0).unwrap();
    builder
        .restore_from_snapshot(&empty, &mut empty_receiver)
        .unwrap();
    assert!(
        empty_receiver.snapshot_pending_host_paths().is_empty(),
        "empty snapshot retained an old request"
    );
}

#[test]
fn waypoints_are_traversed_in_order_by_the_owning_world() {
    let directory = tempfile::tempdir().unwrap();
    let map = directory.path().join("WaypointWalk.map");
    write_waypoint_map(&map);
    let make_world = || walker_world(&map);
    let (mut world, owner) = make_world();
    let (mut restored, _) = make_world();
    let (mut reloaded, _) = make_world();
    let id = world
        .create_object_for_player("WaypointWalker", owner, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let first = Vec3::new(100.0, 0.0, 150.0);
    let second = Vec3::new(150.0, 0.0, 150.0);
    assert!(world.append_unit_waypoint(id, first));
    assert!(world.append_unit_waypoint(id, second));

    for _ in 0..5 {
        world.update_with_dt(1.0 / 30.0);
    }
    let builder = generals_main::save_load::SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&world)
        .expect("capture route");
    let bytes = snapshot.to_bytes().expect("write route");
    let snapshot = WorldSnapshot::from_bytes(&bytes).expect("read route");
    let unit = world.host_object(id).unwrap();
    let saved_motion = (
        unit.get_position(),
        unit.movement.velocity,
        unit.movement.target_position,
        unit.movement
            .path
            .cursor_ordinal(&unit.movement.path_cursor),
    );
    let mut expected = Vec::new();
    for _ in 0..10 {
        let timing = world.update_with_dt(1.0 / 30.0);
        let unit = world.host_object(id).expect("unit survives");
        expected.push((
            timing.frame,
            timing.steps_run,
            unit.get_position(),
            unit.movement.target_position,
            unit.movement
                .path
                .cursor_ordinal(&unit.movement.path_cursor),
        ));
    }
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore route");
    assert_walker_owner(&restored, id, owner);
    let unit = restored.host_object(id).unwrap();
    assert_eq!(
        (
            unit.get_position(),
            unit.movement.velocity,
            unit.movement.target_position,
            unit.movement
                .path
                .cursor_ordinal(&unit.movement.path_cursor)
        ),
        saved_motion,
        "restore must preserve motion before stepping"
    );
    for &expected_step in &expected {
        let timing = restored.update_with_dt(1.0 / 30.0);
        let unit = restored.host_object(id).expect("restored unit survives");
        assert_eq!(
            (
                timing.frame,
                timing.steps_run,
                unit.get_position(),
                unit.movement.target_position,
                unit.movement
                    .path
                    .cursor_ordinal(&unit.movement.path_cursor),
            ),
            expected_step,
            "saved route must continue with the same movement state"
        );
    }

    builder
        .restore_from_snapshot(&snapshot, &mut reloaded)
        .expect("prepare active session");
    for _ in 0..10 {
        reloaded.update_with_dt(1.0 / 30.0);
    }
    builder
        .restore_from_snapshot(&snapshot, &mut reloaded)
        .expect("reload active session");
    assert_walker_owner(&reloaded, id, owner);
    let mut after_reload = builder.create_world_snapshot(&reloaded).unwrap();
    assert_eq!(
        after_reload.logic_rng_seed_words,
        snapshot.logic_rng_seed_words
    );
    for expected_step in expected {
        let timing = reloaded.update_with_dt(1.0 / 30.0);
        let unit = reloaded.host_object(id).expect("reloaded unit survives");
        assert_eq!(
            (
                timing.frame,
                timing.steps_run,
                unit.get_position(),
                unit.movement.target_position,
                unit.movement
                    .path
                    .cursor_ordinal(&unit.movement.path_cursor)
            ),
            expected_step,
            "reloading an advanced session must preserve route continuation"
        );
    }

    let before_rejection = (
        reloaded.get_frame(),
        reloaded.host_object(id).unwrap().get_position(),
        reloaded.host_object(id).unwrap().movement.target_position,
    );
    let peer_before = restored.host_object(id).unwrap().get_position();
    after_reload.audio_policy.policy.volumes.sound = f32::NAN;
    assert!(
        builder
            .restore_from_snapshot(&after_reload, &mut reloaded)
            .is_err()
    );
    assert_eq!(
        (
            reloaded.get_frame(),
            reloaded.host_object(id).unwrap().get_position(),
            reloaded.host_object(id).unwrap().movement.target_position,
        ),
        before_rejection,
        "invalid snapshot must fail before changing the receiving timeline"
    );
    assert_eq!(
        restored.host_object(id).unwrap().get_position(),
        peer_before
    );

    reloaded.reset();
    reloaded.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(reloaded.load_map(map.to_str().unwrap()));
    let restarted_owner = admit_owner(&mut reloaded);
    let restarted = reloaded
        .create_object_for_player(
            "WaypointWalker",
            restarted_owner,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    assert!(reloaded.append_unit_waypoint(restarted, first));
    for _ in 0..10 {
        reloaded.update_with_dt(1.0 / 30.0);
    }
    assert!(
        reloaded
            .host_object(restarted)
            .unwrap()
            .get_position()
            .distance(Vec3::new(100.0, 0.0, 100.0))
            > 0.1,
        "reset must not postpone the restarted world's recurring movement pass"
    );

    let mut reached_first = false;
    let mut reached_second = false;
    for _ in 0..600 {
        world.update_with_dt(1.0 / 30.0);
        restored.update_with_dt(1.0 / 30.0);
        let unit = world.host_object(id).expect("unit survives");
        let peer = restored.host_object(id).expect("restored unit survives");
        assert_eq!(
            (
                unit.get_position(),
                unit.movement.velocity,
                unit.movement.target_position,
                unit.movement
                    .path
                    .cursor_ordinal(&unit.movement.path_cursor)
            ),
            (
                peer.get_position(),
                peer.movement.velocity,
                peer.movement.target_position,
                peer.movement
                    .path
                    .cursor_ordinal(&peer.movement.path_cursor)
            ),
            "freshly restored session must continue the same route"
        );
        let position = unit.get_position();
        if position.distance(first) < 15.0 {
            reached_first = true;
        }
        if position.distance(second) < 15.0 {
            reached_second = true;
            assert!(
                reached_first,
                "reached second goal before first: {position:?}"
            );
            break;
        }
    }
    let object = world.host_object(id).unwrap();
    assert!(
        reached_first && reached_second,
        "first={reached_first}, second={reached_second}, pos={:?}, target={:?}, path={:?}, index={}",
        object.get_position(),
        object.movement.target_position,
        object.movement.path,
        object
            .movement
            .path
            .cursor_ordinal(&object.movement.path_cursor)
    );
}
