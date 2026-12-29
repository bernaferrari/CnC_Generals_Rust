use super::*;

fn tighten_map(directory: &std::path::Path) -> std::path::PathBuf {
    let map = directory.join("Tighten.map");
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
    map
}

#[test]
fn tighten_continuation_is_actor_owned_and_survives_pending_save() {
    let directory = tempfile::tempdir().unwrap();
    let map = tighten_map(directory.path());
    let start = Vec3::new(100.0, 0.0, 100.0);
    let builder = SnapshotBuilder::new();
    let mut original = world(&map);
    let mut restored = world(&map);
    let mut peer = world(&map);
    let id = original
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(id, peer_id);
    original.host_object_mut(id).unwrap().motion.navigation.pathfind_goal_cell = (3, 3);
    assert!(original.unit_command_tighten_to(id, Vec3::new(100.0, 0.0, 150.0)));
    assert!(original.host_object(id).unwrap().motion.navigation.waiting_for_path);
    assert!(
        original.host_object(id).unwrap().motion.navigation.is_approach_path,
        "C++ tighten starts with requestApproachPath"
    );
    assert_eq!(
        original.host_object(id).unwrap().motion.navigation.pathfind_goal_cell,
        (-1, -1)
    );
    assert!(!original.host_object(id).unwrap().adjust_destinations());
    assert!(original.host_object(id).unwrap().motion.navigation.is_final_goal);
    assert!(peer.host_object(peer_id).unwrap().adjust_destinations());

    // Reject duplicate final-goal receivers before mutating the peer.
    let mut malformed = builder.create_world_snapshot(&original).unwrap();
    let ai = malformed.lifecycle_records.ai_teams.as_mut().unwrap();
    assert!(ai.goal_layers.is_empty());
    assert!(ai.pending_quick_goals.is_empty());
    let final_goals = &mut ai.final_goals;
    assert_eq!(final_goals.as_slice(), [id.0]);
    final_goals.push(id.0);
    peer.set_current_frame(7);
    assert!(
        builder
            .restore_from_snapshot(&malformed, &mut peer)
            .is_err()
    );
    assert_eq!(peer.get_current_frame(), 7);
    assert!(peer.host_object(peer_id).unwrap().adjust_destinations());
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();

    for world in [&mut original, &mut restored] {
        world.update_with_dt(1.0 / 30.0);
        let actor = world.host_object(id).unwrap();
        assert!(!actor.motion.navigation.waiting_for_path);
        assert!(!actor.movement.path.is_empty());
        assert!(
            !actor.adjust_destinations(),
            "C++ waits for the following AI update"
        );
    }
    assert_eq!(
        original.host_object(id).unwrap().movement.path,
        restored.host_object(id).unwrap().movement.path
    );
    let between_frames = builder.create_world_snapshot(&original).unwrap();
    let mut boundary_restore = world(&map);
    builder
        .restore_from_snapshot(&between_frames, &mut boundary_restore)
        .unwrap();
    assert!(
        !boundary_restore
            .host_object(id)
            .unwrap()
            .adjust_destinations()
    );
    peer.update_with_dt(1.0 / 30.0);
    assert!(peer.host_object(peer_id).unwrap().adjust_destinations());
    for world in [&mut original, &mut restored, &mut boundary_restore] {
        world.update_with_dt(1.0 / 30.0);
        assert!(
            world.host_object(id).unwrap().adjust_destinations(),
            "C++ enables adjustment in the tighten-state update"
        );
    }
}

#[test]
fn tighten_path_throttle_survives_save() {
    let directory = tempfile::tempdir().unwrap();
    let map = tighten_map(directory.path());
    let start = Vec3::new(100.0, 0.0, 100.0);
    let builder = SnapshotBuilder::new();
    let mut throttled = world(&map);
    let throttled_id = throttled
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    throttled.set_current_frame(10);
    throttled
        .host_object_mut(throttled_id)
        .unwrap()
        .motion.navigation.path_timestamp = 10;
    assert!(throttled.unit_command_tighten_to(throttled_id, Vec3::new(100.0, 0.0, 150.0)));
    let actor = throttled.host_object(throttled_id).unwrap();
    assert!(actor.motion.navigation.is_approach_path);
    assert_eq!(
        actor.motion.navigation.queue_for_path_frame, 70,
        "C++ approach retries wait two seconds"
    );
    assert!(throttled.snapshot_pending_host_paths().is_empty());
    let delayed_save = builder.create_world_snapshot(&throttled).unwrap();
    let mut delayed_restore = world(&map);
    builder
        .restore_from_snapshot(&delayed_save, &mut delayed_restore)
        .unwrap();
    let actor = delayed_restore.host_object(throttled_id).unwrap();
    assert!(actor.motion.navigation.is_approach_path);
    assert_eq!(actor.motion.navigation.queue_for_path_frame, 70);
    for world in [&mut throttled, &mut delayed_restore] {
        world.set_current_frame(70);
        world.update_with_dt(1.0 / 30.0);
        let actor = world.host_object(throttled_id).unwrap();
        assert!(!actor.motion.navigation.waiting_for_path);
        assert!(actor.motion.navigation.is_approach_path);
        assert!(!actor.movement.path.is_empty());
    }
    assert_eq!(
        throttled.host_object(throttled_id).unwrap().movement.path,
        delayed_restore
            .host_object(throttled_id)
            .unwrap()
            .movement
            .path
    );
}

#[test]
fn aircraft_tighten_queues_approach_and_retries_on_quick_path() {
    let directory = tempfile::tempdir().unwrap();
    let map = tighten_map(directory.path());
    let start = Vec3::new(100.0, 0.0, 100.0);
    // requestApproachPath queues even when this actor can later take a quick
    // flying path. The switch happens when doPathfind resolves the actor.
    let mut flying = world(&map);
    let flying_id = flying
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    let aircraft = flying.host_object_mut(flying_id).unwrap();
    aircraft.identity.object_type = generals_main::game_logic::ObjectType::Aircraft;
    aircraft.motion.locomotor.locomotor_surfaces = generals_sim::pathfinding::SURFACE_AIR;
    assert!(flying.unit_command_tighten_to(flying_id, Vec3::new(100.0, 0.0, 150.0)));
    let aircraft = flying.host_object(flying_id).unwrap();
    assert!(aircraft.motion.navigation.waiting_for_path && aircraft.motion.navigation.is_approach_path);
    assert_eq!(flying.snapshot_pending_host_paths().len(), 1);
    flying.update_with_dt(1.0 / 30.0);
    let aircraft = flying.host_object(flying_id).unwrap();
    assert!(!aircraft.motion.navigation.waiting_for_path);
    assert!(!aircraft.motion.navigation.is_approach_path);
    assert!(!aircraft.movement.path.is_empty());

    // The aircraft's ordinary request uses the immediate quick-path route.
    flying.set_current_frame(100);
    flying
        .host_object_mut(flying_id)
        .unwrap()
        .motion.blocking.is_blocked_and_stuck = true;
    flying.update_with_dt(1.0 / 30.0);
    assert_eq!(
        flying.host_object(flying_id).unwrap().ai_state(),
        AIState::Moving
    );
    flying
        .host_object_mut(flying_id)
        .unwrap()
        .motion.blocking.is_blocked_and_stuck = true;
    flying.update_with_dt(1.0 / 30.0);
    assert_ne!(
        flying.host_object(flying_id).unwrap().ai_state(),
        AIState::Moving
    );
}

#[test]
fn disabled_tighten_retains_its_request_kind_across_save() {
    let directory = tempfile::tempdir().unwrap();
    let map = tighten_map(directory.path());
    let start = Vec3::new(100.0, 0.0, 100.0);
    let builder = SnapshotBuilder::new();
    // A disabled unit retains the request kind until it can move, including
    // across save/load; waking it must not turn the approach into a move.
    let mut disabled = world(&map);
    let disabled_id = disabled
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    disabled
        .host_object_mut(disabled_id)
        .unwrap()
        .set_status_disabled_emp(true);
    let ignored_obstacle = disabled
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, Vec3::new(250.0, 0.0, 250.0))
        .unwrap();
    disabled
        .host_object_mut(disabled_id)
        .unwrap()
        .motion.blocking.ignored_obstacle_id = Some(ignored_obstacle);
    assert!(disabled.unit_command_tighten_to(disabled_id, Vec3::new(100.0, 0.0, 150.0)));
    let actor = disabled.host_object(disabled_id).unwrap();
    assert!(actor.motion.navigation.pending_move.is_some() && actor.motion.navigation.is_approach_path);
    let disabled_save = builder.create_world_snapshot(&disabled).unwrap();
    let mut disabled_restore = world(&map);
    builder
        .restore_from_snapshot(&disabled_save, &mut disabled_restore)
        .unwrap();
    for world in [&mut disabled, &mut disabled_restore] {
        world
            .host_object_mut(disabled_id)
            .unwrap()
            .set_status_disabled_emp(false);
        world.update_with_dt(1.0 / 30.0);
        let actor = world.host_object(disabled_id).unwrap();
        assert!(actor.motion.navigation.is_approach_path);
        assert_eq!(actor.motion.blocking.ignored_obstacle_id, Some(ignored_obstacle));
        assert!(!actor.motion.navigation.waiting_for_path && !actor.movement.path.is_empty());
    }
    assert_eq!(
        disabled.host_object(disabled_id).unwrap().movement.path,
        disabled_restore
            .host_object(disabled_id)
            .unwrap()
            .movement
            .path
    );
}

#[test]
fn ordinary_move_replaces_pending_tighten_state() {
    let directory = tempfile::tempdir().unwrap();
    let map = tighten_map(directory.path());
    let start = Vec3::new(100.0, 0.0, 100.0);
    // A new ordinary move replaces the pending tighten state, even though
    // both commands project to the host's Moving state.
    let mut interrupted = world(&map);
    let interrupted_id = interrupted
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert!(interrupted.unit_command_tighten_to(interrupted_id, Vec3::new(100.0, 0.0, 150.0)));
    // An ultra-accurate move keeps adjustment disabled; a stale tighten
    // continuation would incorrectly enable it after the replacement.
    interrupted
        .host_object_mut(interrupted_id)
        .unwrap()
        .motion.locomotor.ultra_accurate = true;
    assert!(interrupted.unit_command_move_to(interrupted_id, Vec3::new(150.0, 0.0, 100.0)));
    let adjustment_after_order = interrupted
        .host_object(interrupted_id)
        .unwrap()
        .adjust_destinations();
    assert!(!adjustment_after_order);
    for _ in 0..2 {
        interrupted.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(
        interrupted
            .host_object(interrupted_id)
            .unwrap()
            .adjust_destinations(),
        adjustment_after_order
    );
}

#[test]
fn tighten_blocked_retry_and_lock_are_owned_and_survive_restore() {
    let directory = tempfile::tempdir().unwrap();
    let map = tighten_map(directory.path());
    let start = Vec3::new(100.0, 0.0, 100.0);
    let builder = SnapshotBuilder::new();
    let mut peer = world(&map);
    let peer_id = peer
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();

    // The tighten state owns one blocked retry. It is independent of a
    // same-ID peer and survives a save between the first and second block.
    let mut stuck = world(&map);
    let stuck_id = stuck
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert_eq!(stuck_id, peer_id);
    assert!(stuck.unit_command_tighten_to(stuck_id, Vec3::new(100.0, 0.0, 300.0)));
    stuck.update_with_dt(1.0 / 30.0);
    assert!(!stuck.host_object(stuck_id).unwrap().motion.navigation.waiting_for_path);
    assert!(stuck.host_object(stuck_id).unwrap().motion.navigation.is_approach_path);
    stuck.set_current_frame(100);
    stuck.host_object_mut(stuck_id).unwrap().motion.blocking.num_frames_blocked = 61;
    stuck.update_with_dt(1.0 / 30.0);
    assert!(
        stuck.host_object(stuck_id).unwrap().motion.navigation.is_approach_path,
        "blocked frames without isBlockedAndStuck do not consume the retry"
    );
    stuck
        .host_object_mut(stuck_id)
        .unwrap()
        .motion.blocking.is_blocked_and_stuck = true;
    stuck.update_with_dt(1.0 / 30.0);
    assert!(
        !stuck.host_object(stuck_id).unwrap().motion.navigation.is_approach_path,
        "the first stuck retry uses requestPath, not requestApproachPath"
    );
    let saved = builder.create_world_snapshot(&stuck).unwrap();
    // Restore a locked live actor using the same serialized machine state
    // that the production save/load boundary consumes.
    let mut locked_save = builder.create_world_snapshot(&stuck).unwrap();
    {
        let module = locked_save
            .objects
            .get_mut(&stuck_id)
            .unwrap()
            .modules
            .base_ai
            .as_mut()
            .expect("the test must lock the saved live AI machine");
        let mut value = serde_json::to_value(&*module).unwrap();
        value["continuation"]["locked"] = true.into();
        *module = serde_json::from_value(value).unwrap();
    }
    let mut locked = world(&map);
    builder
        .restore_from_snapshot(&locked_save, &mut locked)
        .unwrap();
    let mut lock_peer = world(&map);
    builder
        .restore_from_snapshot(&saved, &mut lock_peer)
        .unwrap();
    {
        use generals_main::game_logic::{ObjectAudio, SessionAudio};
        let mut audio = SessionAudio::default();
        let frame = locked.get_frame();
        let actor = locked.host_object_mut(stuck_id).unwrap();
        actor.set_ai_state(AIState::Idle, frame, &mut ObjectAudio::queue(&mut audio));
        assert_eq!(
            actor.ai_state(),
            AIState::Moving,
            "an external state change remains locked"
        );
    }
    for _ in 0..35 {
        if !locked.host_object(stuck_id).unwrap().motion.navigation.waiting_for_path {
            break;
        }
        locked.update_with_dt(1.0 / 30.0);
    }
    assert!(!locked.host_object(stuck_id).unwrap().motion.navigation.waiting_for_path);
    locked
        .host_object_mut(stuck_id)
        .unwrap()
        .motion.blocking.is_blocked_and_stuck = true;
    locked.update_with_dt(1.0 / 30.0);
    assert_eq!(
        locked.host_object(stuck_id).unwrap().ai_state(),
        AIState::Idle,
        "the state's own failure transitions even when external changes are locked"
    );
    assert_eq!(
        lock_peer.host_object(stuck_id).unwrap().ai_state(),
        AIState::Moving
    );
    let locked_after = builder.create_world_snapshot(&locked).unwrap();
    let mut locked_reloaded = world(&map);
    builder
        .restore_from_snapshot(&locked_after, &mut locked_reloaded)
        .unwrap();
    {
        use generals_main::game_logic::{ObjectAudio, SessionAudio};
        let mut audio = SessionAudio::default();
        let frame = locked_reloaded.get_frame();
        let actor = locked_reloaded.host_object_mut(stuck_id).unwrap();
        actor.set_ai_state(AIState::Moving, frame, &mut ObjectAudio::queue(&mut audio));
        assert_eq!(
            actor.ai_state(),
            AIState::Idle,
            "the lock survives the internal transition and reload"
        );
    }
    let mut stuck_restored = world(&map);
    builder
        .restore_from_snapshot(&saved, &mut stuck_restored)
        .unwrap();
    for receiver in [&mut stuck, &mut stuck_restored] {
        let actor = receiver.host_object_mut(stuck_id).unwrap();
        actor.motion.navigation.waiting_for_path = false;
        actor.motion.blocking.is_blocked_and_stuck = true;
        receiver.update_with_dt(1.0 / 30.0);
        assert_ne!(
            receiver.host_object(stuck_id).unwrap().ai_state(),
            AIState::Moving,
            "the second blocked retry fails the tighten state"
        );
    }
    assert!(peer.host_object(peer_id).unwrap().adjust_destinations());

    // A retry cannot belong to an idle root. Reject it while the candidate
    // is detached, without changing either live same-ID session.
    assert_eq!(peer.host_object(peer_id).unwrap().ai_state(), AIState::Idle);
    let mut malformed = builder.create_world_snapshot(&peer).unwrap();
    {
        let module = malformed
            .objects
            .get_mut(&peer_id)
            .unwrap()
            .modules
            .base_ai
            .as_mut()
            .expect("the malformed snapshot must contain the actor's AI owner");
        let mut value = serde_json::to_value(&*module).unwrap();
        value["continuation"]["tighten_repath_available"] = true.into();
        *module = serde_json::from_value(value).unwrap();
    }
    let receiver_frame = lock_peer.get_current_frame();
    let receiver_position = lock_peer.host_object(stuck_id).unwrap().get_position();
    let receiver_state = lock_peer.host_object(stuck_id).unwrap().ai_state();
    let peer_frame = peer.get_current_frame();
    let peer_position = peer.host_object(peer_id).unwrap().get_position();
    let receiver_before = serde_json::to_value(
        &builder.create_world_snapshot(&lock_peer).unwrap().objects[&stuck_id],
    )
    .unwrap();
    let peer_before =
        serde_json::to_value(&builder.create_world_snapshot(&peer).unwrap().objects[&peer_id])
            .unwrap();
    assert!(
        builder
            .restore_from_snapshot(&malformed, &mut lock_peer)
            .is_err()
    );
    assert_eq!(lock_peer.get_current_frame(), receiver_frame);
    assert_eq!(
        lock_peer.host_object(stuck_id).unwrap().get_position(),
        receiver_position
    );
    assert_eq!(
        lock_peer.host_object(stuck_id).unwrap().ai_state(),
        receiver_state
    );
    assert_eq!(peer.get_current_frame(), peer_frame);
    assert_eq!(
        peer.host_object(peer_id).unwrap().get_position(),
        peer_position
    );
    assert_eq!(peer.host_object(peer_id).unwrap().ai_state(), AIState::Idle);
    assert_eq!(
        serde_json::to_value(
            &builder.create_world_snapshot(&lock_peer).unwrap().objects[&stuck_id]
        )
        .unwrap(),
        receiver_before
    );
    assert_eq!(
        serde_json::to_value(&builder.create_world_snapshot(&peer).unwrap().objects[&peer_id])
            .unwrap(),
        peer_before
    );
}

#[test]
fn temporary_ai_move_over_tighten_state_can_be_restored() {
    let directory = tempfile::tempdir().unwrap();
    let map = tighten_map(directory.path());
    let start = Vec3::new(100.0, 0.0, 100.0);
    let builder = SnapshotBuilder::new();
    // An AI temporary move suspends the active tighten state; that valid
    // owned continuation must still be accepted by save/load.
    let mut overlay = world(&map);
    let overlay_id = overlay
        .create_object_for_player("RetryWalker", MOVEMENT_OWNER, start)
        .unwrap();
    assert!(overlay.unit_command_tighten_to(overlay_id, Vec3::new(100.0, 0.0, 300.0)));
    overlay.update_with_dt(1.0 / 30.0);
    overlay
        .host_object_mut(overlay_id)
        .unwrap()
        .orders.last_command_source =
        game_engine::common::system::game_common::CommandSourceType::FromAI as u32;
    assert!(overlay.private_move_to_position(overlay_id, Vec3::new(150.0, 0.0, 250.0)));
    let overlay_save = builder.create_world_snapshot(&overlay).unwrap();
    let has_overlay = overlay_save.objects[&overlay_id]
        .modules
        .base_ai
        .as_ref()
        .and_then(|module| serde_json::to_value(module).ok())
        .and_then(|v| {
            v.get("continuation")
                .and_then(|v| v.get("temporary_move"))
                .map(|v| !v.is_null())
        })
        .unwrap_or(false);
    assert!(
        has_overlay,
        "the real AI move must create the temporary overlay"
    );
    let mut overlay_restored = world(&map);
    builder
        .restore_from_snapshot(&overlay_save, &mut overlay_restored)
        .unwrap();
    assert_eq!(
        overlay_restored.host_object(overlay_id).unwrap().ai_state(),
        AIState::Moving
    );
    let mut older_format = builder.create_world_snapshot(&overlay).unwrap();
    {
        let module = older_format
            .objects
            .get_mut(&overlay_id)
            .unwrap()
            .modules
            .base_ai
            .as_mut()
            .unwrap();
        let mut value = serde_json::to_value(&*module).unwrap();
        assert!(
            value["continuation"]
                .as_object_mut()
                .unwrap()
                .remove("tighten_repath_available")
                .is_some()
        );
        *module = serde_json::from_value(value).unwrap();
    }
    let mut older_restored = world(&map);
    builder
        .restore_from_snapshot(&older_format, &mut older_restored)
        .unwrap();
}
