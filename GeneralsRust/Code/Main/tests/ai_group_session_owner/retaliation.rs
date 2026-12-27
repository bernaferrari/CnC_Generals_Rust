use super::*;

#[test]
fn guard_retaliate_restores_its_victim_and_anchor_in_the_receiving_session() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    fn admit_players(world: &mut GameLogic) {
        let player = world.get_player_mut(1).unwrap();
        player.is_human = true;
        player.alliance_team = 1;
        player.logical_retaliation_mode_enabled = true;
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
    }
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, victim, actor, _) = world_with_options(&map, true, true, false);
    let (mut peer, peer_victim, peer_actor, _) = world_with_options(&map, true, true, false);
    assert_eq!((victim, actor), (peer_victim, peer_actor));
    admit_players(&mut owner);
    admit_players(&mut peer);
    let attacker = owner
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(owner.try_friends_retaliate(victim, attacker) > 0);
    let unit = owner.host_object(actor).unwrap();
    assert_eq!(unit.ai_state(), AIState::GuardRetaliating);
    assert_eq!(unit.guard_retaliate_victim(), Some(attacker));
    let anchor = unit.guard_retaliate_anchor();
    assert!(anchor.is_some());
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
    builder.restore_from_snapshot(&decoded, &mut peer).unwrap();
    let restored = peer.host_object(actor).unwrap();
    assert_eq!(restored.ai_state(), AIState::GuardRetaliating);
    assert_eq!(restored.guard_retaliate_victim(), Some(attacker));
    assert_eq!(restored.guard_retaliate_anchor(), anchor);
    peer.update_with_dt(1.0 / 30.0);
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(attacker)
    );
    assert_eq!(
        owner.host_object(actor).unwrap().guard_retaliate_anchor(),
        anchor
    );

    // Invalid IDs are rejected before the running session is changed.
    let mut invalid = builder.create_world_snapshot(&peer).unwrap();
    let before = serde_json::to_value(&invalid.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    let frame = invalid.frame_number;
    let module = invalid
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["retaliate"]["victim"] = 0.into();
    *module = serde_json::from_value(value).unwrap();
    assert!(builder.restore_from_snapshot(&invalid, &mut peer).is_err());
    let after = builder.create_world_snapshot(&peer).unwrap();
    assert_eq!(after.frame_number, frame);
    assert_eq!(
        serde_json::to_value(&after.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap(),
        before
    );
    peer.reset();
    // The original machine tolerates a nemesis that no longer resolves.
    let mut missing_nemesis = builder.create_world_snapshot(&owner).unwrap();
    let absent = ObjectId(1_000_000);
    let module = missing_nemesis
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["retaliate"]["victim"] = absent.0.into();
    *module = serde_json::from_value(value).unwrap();
    let (mut missing_peer, _, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut missing_peer);
    builder
        .restore_from_snapshot(&missing_nemesis, &mut missing_peer)
        .unwrap();
    assert!(missing_peer.host_object(absent).is_none());
    assert_eq!(
        missing_peer
            .host_object(actor)
            .unwrap()
            .guard_retaliate_victim(),
        Some(absent)
    );
    let old_phase = missing_peer.host_object(actor).unwrap().guard_chase_phase();
    missing_peer.update_with_dt(1.0 / 30.0);
    // Missing nemesis makes the restored attack child complete; C++ keeps
    // the serialized nemesis ID until another target is acquired or the
    // enclosing machine exits, so the stale ID itself is not the oracle.
    let resumed = missing_peer.host_object(actor).unwrap();
    assert_eq!(resumed.ai_state(), AIState::Idle);
    assert_eq!(resumed.target, None);
    assert_ne!(resumed.guard_chase_phase(), old_phase);
    assert_eq!(
        owner.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(attacker)
    );
    assert_eq!(
        owner.host_object(actor).unwrap().guard_retaliate_anchor(),
        anchor
    );
}

#[test]
fn guard_retaliation_deadline_wrap_expires_at_zero() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, victim, actor, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = true;
    player.alliance_team = 1;
    player.logical_retaliation_mode_enabled = true;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let frames = world.host_guard_chase_unit_frames();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    // C++ stamps a deadline of zero when retaliation starts at this frame.
    snapshot.frame_number = u64::from(u32::MAX - frames + 1);
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    world
        .get_player_mut(1)
        .unwrap()
        .logical_retaliation_mode_enabled = true;
    assert!(world.try_friends_retaliate(victim, attacker) > 0);
    assert_eq!(
        world.host_object(actor).unwrap().ai_state(),
        AIState::GuardRetaliating
    );
    world.tick_guard_retaliate_states().unwrap();
    assert_ne!(
        world.host_object(actor).unwrap().ai_state(),
        AIState::GuardRetaliating
    );
}

#[test]
fn guard_keeps_parent_after_real_aggressor_hit() {
    const GUARD_ATTACK_AGGRESSOR_PHASE: generals_main::game_logic::GuardChasePhase =
        generals_main::game_logic::GuardChasePhase::Aggressor;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = false;
    player.alliance_team = 1;
    world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    world.add_ai_opponent(2, Team::GLA, generals_main::ai::AIDifficulty::Hard);
    world.set_ai_active(2, true);
    guard_position(&mut world, "HuntTeam", "OwnedWaypoint");
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(!world.skirmish_ai_auto_engage_paused(attacker));
    let health = &mut world.host_object_mut(attacker).unwrap().health;
    health.current = 10_000.0;
    health.maximum = 10_000.0;
    assert!(world.unit_command_attack(attacker, actor).unwrap());
    for _ in 0..240 {
        world.update_with_dt(1.0 / 30.0);
        let unit = world.host_object(actor).unwrap();
        if unit.health.current < 100.0 && unit.guard_chase_phase() == GUARD_ATTACK_AGGRESSOR_PHASE {
            break;
        }
    }
    let unit = world.host_object(actor).unwrap();
    assert!(unit.health.current < 100.0, "attack did not damage guard");
    assert_eq!(
        unit.guard_chase_phase(),
        GUARD_ATTACK_AGGRESSOR_PHASE,
        "guard did not react to its attacker"
    );
    assert_eq!(unit.target, Some(attacker));
    assert_eq!(
        unit.last_damage_source,
        Some(attacker),
        "consuming the Guard trigger must retain ActiveBody last DamageInfo"
    );
    let snapshot = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let value = serde_json::to_value(&snapshot.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    assert_eq!(
        value["continuation"]["parent"]["state"],
        serde_json::to_value(generals_main::game_logic::AIState::GuardingArea).unwrap()
    );
    assert!(!value["continuation"]["attack_original_victim_pos"].is_null());
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    let (mut peer, peer_actor, _, _) = world_with_options(&map, true, true, false);
    assert_eq!(peer_actor, actor);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    peer.add_player(enemy);
    generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut peer)
        .unwrap();
    let restored = peer.host_object(actor).unwrap();
    assert_eq!(restored.last_damage_source, Some(attacker));
    assert_eq!(restored.clearable_last_attacker(), None);
    let timestamp = restored.last_damage_timestamp.unwrap();
    // C++ retains a known attacker when a source-less hit arrives next frame.
    peer.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        None,
        timestamp.wrapping_add(1),
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    // An invalid cleared-attacker owner must reject the save before replacing the peer.
    let mut invalid = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    invalid.objects.get_mut(&actor).unwrap().id.0 = 0;
    let before_frame = peer.get_current_frame();
    assert!(
        generals_main::save_load::SnapshotBuilder::new()
            .restore_from_snapshot(&invalid, &mut peer)
            .is_err()
    );
    assert_eq!(peer.get_current_frame(), before_frame);
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );

    let mut invalid_snapshot = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    invalid_snapshot.audio_policy.policy.volumes.sound = f32::NAN;
    let previous_result = generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&invalid_snapshot, &mut peer);
    assert!(
        previous_result.is_err(),
        "unexpected invalid-snapshot restore result: {previous_result:?}"
    );
    assert_eq!(peer.get_current_frame(), before_frame);
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
    generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut peer)
        .unwrap();
    let next_frame = timestamp.wrapping_add(3);
    peer.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        Some(attacker),
        next_frame,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(attacker)
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    assert_eq!(
        world.host_object(actor).unwrap().last_damage_source,
        Some(attacker)
    );
}

#[test]
fn retaliation_keeps_new_attacker_pending_while_chasing() {
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, victim, actor, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = true;
    player.alliance_team = 1;
    player.logical_retaliation_mode_enabled = true;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    // Player 3 uses the same faction as the guard but is an enemy.
    let mut same_faction_enemy = Player::new(3, Team::USA, "Rival", false);
    same_faction_enemy.alliance_team = 3;
    world.add_player(same_faction_enemy);
    let original = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let new_attacker = world
        .create_object_for_player("GroupUnit", 3, Vec3::new(50.0, 0.0, 40.0))
        .unwrap();
    assert!(world.should_retaliate_against_aggressor(victim, new_attacker));
    assert!(world.try_friends_retaliate(victim, original) > 0);
    world.set_current_frame(10);
    world.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        Some(new_attacker),
        10,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
    world.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        world.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let (mut peer, _, peer_actor, _) = world_with_options(&map, true, true, false);
    assert_eq!(actor, peer_actor);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    peer.add_player(enemy);
    let mut same_faction_enemy = Player::new(3, Team::USA, "Rival", false);
    same_faction_enemy.alliance_team = 3;
    peer.add_player(same_faction_enemy);
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
    // Original Inner and Outer attack children likewise do not run the
    // Return/Idle attacker condition. Restore each into the same peer.
    for phase in ["Inner", "Outer"] {
        let module = snapshot
            .objects
            .get_mut(&actor)
            .unwrap()
            .modules
            .base_ai
            .as_mut()
            .unwrap();
        let mut value = serde_json::to_value(&*module).unwrap();
        value["continuation"]["guard"]["chase_phase"] = phase.into();
        value["continuation"]["guard"]["chase_give_up_frame"] = serde_json::Value::Null;
        *module = serde_json::from_value(value).unwrap();
        builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
        peer.tick_guard_retaliate_states().unwrap();
        assert_eq!(
            peer.host_object(actor).unwrap().guard_retaliate_victim(),
            Some(original)
        );
        assert_eq!(
            peer.host_object(actor).unwrap().clearable_last_attacker(),
            Some(new_attacker)
        );
    }
    // Once the machine is back at Return/Idle, the original transition
    // consumes the pending attacker while retaining the Body damage record.
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["guard"]["chase_phase"] = "None".into();
    value["continuation"]["guard"]["chase_give_up_frame"] = serde_json::Value::Null;
    *module = serde_json::from_value(value).unwrap();
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(new_attacker)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(new_attacker)
    );
    // C++ healing replaces LastDamageInfo and clears m_lastDamageCleared.
    peer.host_object_mut(actor).unwrap().take_damage_from_typed(
        1.0,
        Some(original),
        generals_main::game_logic::combat::DamageType::Healing,
        13,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(original)
    );
    // The C++ condition also checks isAbleToAttack before acquiring a source.
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.host_object_mut(actor).unwrap().status.weapons_jammed = true;
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    // Owner relationships do not bypass the weapon stealth gate.
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    peer.host_object_mut(new_attacker).unwrap().status.stealthed = true;
    peer.host_object_mut(new_attacker).unwrap().status.detected = false;
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );

    // Different factions can be allies: the clearable hit is consumed but
    // must not start an attack on the allied source.
    builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
    let mut ally = Player::new(4, Team::China, "Ally", false);
    ally.alliance_team = 1;
    peer.add_player(ally);
    let allied_attacker = peer
        .create_object_for_player("GroupUnit", 4, Vec3::new(55.0, 0.0, 40.0))
        .unwrap();
    peer.host_object_mut(actor).unwrap().take_damage_from(
        1.0,
        Some(allied_attacker),
        13,
        &mut generals_main::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        Some(allied_attacker)
    );
    peer.tick_guard_retaliate_states().unwrap();
    assert_eq!(
        peer.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        peer.host_object(actor).unwrap().clearable_last_attacker(),
        None
    );
    assert_eq!(
        peer.host_object(actor).unwrap().last_damage_source,
        Some(allied_attacker)
    );

    assert_eq!(
        world.host_object(actor).unwrap().guard_retaliate_victim(),
        Some(original)
    );
    assert_eq!(
        world.host_object(actor).unwrap().clearable_last_attacker(),
        Some(new_attacker)
    );
}

#[test]
fn guard_retaliation_load_restarts_the_original_chase_deadline() {
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, victim, actor, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = true;
    player.alliance_team = 1;
    player.logical_retaliation_mode_enabled = true;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(world.try_friends_retaliate(victim, attacker) > 0);
    let frames = world.host_guard_chase_unit_frames();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["guard"]["chase_give_up_frame"] = 1.into();
    *module = serde_json::from_value(value).unwrap();
    let expected = (snapshot.frame_number as u32).wrapping_add(frames);
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
    // Outer also reconstructs its deadline in C++ loadPostProcess.
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["guard"]["chase_phase"] = "Outer".into();
    *module = serde_json::from_value(value).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
}

#[test]
fn guard_aggressor_load_restarts_the_original_chase_deadline() {
    use generals_main::game_logic::GuardChasePhase;
    use generals_main::save_load::SnapshotBuilder;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    let player = world.get_player_mut(1).unwrap();
    player.is_human = false;
    player.alliance_team = 1;
    world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    world.add_player(enemy);
    guard_position(&mut world, "HuntTeam", "OwnedWaypoint");
    let attacker = world
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    world.host_object_mut(attacker).unwrap().health.current = 10_000.0;
    world.host_object_mut(actor).unwrap().last_damage_source = Some(attacker);
    for _ in 0..60 {
        world.update_with_dt(1.0 / 30.0);
        if world.host_object(actor).unwrap().guard_chase_phase() == GuardChasePhase::Aggressor {
            break;
        }
    }
    assert_eq!(
        world.host_object(actor).unwrap().guard_chase_phase(),
        GuardChasePhase::Aggressor
    );
    let frames = world.host_guard_chase_unit_frames();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["guard"]["chase_give_up_frame"] = 1.into();
    *module = serde_json::from_value(value).unwrap();
    let expected = (snapshot.frame_number as u32).wrapping_add(frames);
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
    // Outer also reconstructs its deadline in C++ loadPostProcess.
    let module = snapshot
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["guard"]["chase_phase"] = "Outer".into();
    *module = serde_json::from_value(value).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    assert_eq!(
        world
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame(),
        Some(expected)
    );
}

#[test]
fn guard_aggressor_attack_keeps_the_receiving_guard_parent() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    fn admit_players(world: &mut GameLogic) {
        let player = world.get_player_mut(1).unwrap();
        player.is_human = false;
        player.alliance_team = 1;
        world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
        let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
    }
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, actor, _, _) = world_with_options(&map, true, true, false);
    let (mut peer, peer_actor, _, _) = world_with_options(&map, true, true, false);
    assert_eq!(actor, peer_actor);
    for world in [&mut owner, &mut peer] {
        admit_players(world);
        guard_position(world, "HuntTeam", "OwnedWaypoint");
    }
    let victim = owner
        .create_object_for_player("GroupUnit", 2, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    owner.host_object_mut(victim).unwrap().health.current = 10_000.0;
    owner.host_object_mut(actor).unwrap().last_damage_source = Some(victim);
    for _ in 0..60 {
        owner.update_with_dt(1.0 / 30.0);
        if owner.host_object(actor).unwrap().target == Some(victim) {
            break;
        }
    }
    assert_eq!(owner.host_object(actor).unwrap().target, Some(victim));
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let value = serde_json::to_value(&snapshot.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    let machine = &value["continuation"];
    assert_eq!(
        machine["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        machine["parent"]["state"],
        serde_json::to_value(AIState::GuardingArea).unwrap()
    );
    assert!(
        !machine["attack_original_victim_pos"].is_null(),
        "Guard must enter the attack state, not only select its child"
    );
    let chase_phase = owner.host_object(actor).unwrap().guard_chase_phase();
    assert_ne!(
        chase_phase,
        generals_main::game_logic::GuardChasePhase::None
    );
    assert_eq!(
        peer.host_object(actor).unwrap().ai_state(),
        AIState::GuardingArea
    );
    builder
        .restore_from_snapshot(&snapshot, &mut owner)
        .unwrap();
    let (mut fresh, fresh_actor, _, _) = world_with_options(&map, true, true, false);
    admit_players(&mut fresh);
    assert_eq!(fresh_actor, actor);
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
    builder.restore_from_snapshot(&decoded, &mut fresh).unwrap();
    assert_eq!(
        fresh.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    assert!(
        fresh
            .host_object(actor)
            .unwrap()
            .guard_chase_give_up_frame()
            .is_some_and(|frame| frame > 0)
    );
    fresh.update_with_dt(1.0 / 30.0);
    assert_eq!(
        fresh.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    assert_eq!(fresh.host_object(actor).unwrap().target, Some(victim));
    assert_eq!(
        peer.host_object(actor).unwrap().guard_chase_phase(),
        generals_main::game_logic::GuardChasePhase::None
    );
    let mut invalid = builder.create_world_snapshot(&fresh).unwrap();
    let before_failed_load =
        serde_json::to_value(&invalid.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    let frame_before_failed_load = invalid.frame_number;
    let invalid_module = invalid
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut invalid_value = serde_json::to_value(&*invalid_module).unwrap();
    invalid_value["continuation"]["guard"]["chase_phase"] = "None".into();
    invalid_value["continuation"]["guard"]["chase_give_up_frame"] = 1.into();
    *invalid_module = serde_json::from_value(invalid_value).unwrap();
    assert!(builder.restore_from_snapshot(&invalid, &mut fresh).is_err());
    assert_eq!(
        fresh.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    let after_failed_load = builder.create_world_snapshot(&fresh).unwrap();
    assert_eq!(after_failed_load.frame_number, frame_before_failed_load);
    assert_eq!(
        serde_json::to_value(&after_failed_load.objects[&actor].modules.base_ai.as_ref().unwrap())
            .unwrap(),
        before_failed_load
    );
    fresh.reset();
    assert_eq!(
        owner.host_object(actor).unwrap().guard_chase_phase(),
        chase_phase
    );
    assert_eq!(
        peer.host_object(actor).unwrap().guard_chase_phase(),
        generals_main::game_logic::GuardChasePhase::None
    );
    let restored = builder.create_world_snapshot(&owner).unwrap();
    let mut expected = value;
    expected["continuation"]["guard"]["chase_give_up_frame"] = (snapshot.frame_number
        as u32)
        .wrapping_add(owner.host_guard_chase_unit_frames())
        .into();
    assert_eq!(
        serde_json::to_value(&restored.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap(),
        expected
    );
    owner.destroy_object(victim).unwrap();
    owner.update_with_dt(1.0 / 30.0);
    assert_eq!(
        owner.host_object(actor).unwrap().ai_state(),
        AIState::GuardingArea
    );
    assert_eq!(owner.host_object(actor).unwrap().target, None);
    assert_eq!(
        peer.host_object(actor).unwrap().ai_state(),
        AIState::GuardingArea
    );
}
