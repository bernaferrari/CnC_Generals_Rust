use super::*;

fn admit_hunt_players(world: &mut GameLogic) -> u32 {
    let player = world.get_player_mut(1).unwrap();
    player.is_human = false;
    player.alliance_team = 1;
    player.units_should_hunt = true;
    world.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
    add_enemy(world)
}

#[test]
fn skirmish_general_recruits_only_the_member_whose_script_order_ended() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, released, hunter, _) = world_with_options(&map, true, true, false);
    admit_hunt_players(&mut game);
    hunt(&mut game);
    assert!(game.host_object(released).unwrap().is_hunting());
    assert!(game.host_object(hunter).unwrap().is_hunting());
    run_action(
        &mut game,
        ScriptActionType::NamedStop,
        Parameter::with_string(ParameterType::Unit, "First".into()),
    );
    assert_eq!(
        game.host_object(released).unwrap().ai_state(),
        generals_main::game_logic::AIState::Idle
    );
    let default_team = game.default_host_team_instance_name(Some(1), Team::USA);
    assert_ne!(default_team, "HuntTeam");
    for _ in 0..60 {
        game.update_with_dt(1.0 / 30.0);
        let active = game.host_object(hunter).unwrap();
        assert!(active.is_hunting());
        assert_eq!(active.identity.team_instance_name, "HuntTeam");
    }
    assert_eq!(game.host_object(released).unwrap().identity.team_instance_name, default_team);
}

#[test]
fn hunt_scan_refreshes_goal_without_replacing_a_running_child() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut source, actor, _, _) = world_with_options(&map, true, true, false);
    let enemy_id = admit_hunt_players(&mut source);
    let victim = source
        .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    hunt(&mut source);

    let builder = SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let module = saved
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["ai_state"] = serde_json::to_value(AIState::Moving).unwrap();
    *module = serde_json::from_value(value).unwrap();
    builder.restore_from_snapshot(&saved, &mut source).unwrap();
    let (mut peer, peer_actor, _, _) = world_with_options(&map, true, true, false);
    assert_eq!(admit_hunt_players(&mut peer), enemy_id);
    assert_eq!(actor, peer_actor);
    builder.restore_from_snapshot(&saved, &mut peer).unwrap();
    for _ in 0..35 {
        source.update_with_dt(1.0 / 30.0);
        let result = builder.create_world_snapshot(&source).unwrap();
        let continuation =
            serde_json::to_value(&result.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
        if continuation["continuation"]["goals"]["object"]
            == serde_json::to_value(victim).unwrap()
        {
            break;
        }
    }

    let result = builder.create_world_snapshot(&source).unwrap();
    let continuation =
        serde_json::to_value(&result.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    let machine = &continuation["continuation"];
    assert_eq!(
        machine["ai_state"],
        serde_json::to_value(AIState::Moving).unwrap()
    );
    assert_eq!(
        machine["goals"]["object"],
        serde_json::to_value(victim).unwrap()
    );
    let peer_snapshot = builder.create_world_snapshot(&peer).unwrap();
    assert_eq!(
        serde_json::to_value(&peer_snapshot.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap(),
        serde_json::to_value(&saved.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap(),
    );
    builder.restore_from_snapshot(&result, &mut peer).unwrap();
    let restored = builder.create_world_snapshot(&peer).unwrap();
    assert_eq!(
        serde_json::to_value(&restored.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap(),
        continuation,
    );

    source.destroy_object(victim).unwrap();
    for _ in 0..35 {
        source.update_with_dt(1.0 / 30.0);
    }
    let cleared = builder.create_world_snapshot(&source).unwrap();
    let cleared =
        serde_json::to_value(&cleared.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    assert_eq!(
        cleared["continuation"]["ai_state"],
        serde_json::to_value(AIState::Moving).unwrap()
    );
    assert!(cleared["continuation"]["goals"]["object"].is_null());
}

#[test]
fn hunt_scan_retargets_a_running_attack_without_reentering_it() {
    use generals_main::game_logic::AIState;
    use generals_main::save_load::SnapshotBuilder;

    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    let enemy_id = admit_hunt_players(&mut world);
    let first = world
        .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    world.host_object_mut(first).unwrap().active_body_ledger.health.current = 10_000.0;
    hunt(&mut world);
    for _ in 0..240 {
        let unit = world.host_object(actor).unwrap();
        if unit.targeting.target == Some(first)
            && (unit.status.is_aiming_weapon || unit.status.is_firing_weapon)
        {
            break;
        }
        world.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(world.host_object(actor).unwrap().targeting.target, Some(first));
    let builder = SnapshotBuilder::new();
    let before = builder.create_world_snapshot(&world).unwrap();
    let before = serde_json::to_value(&before.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    let original_position = before["continuation"]["attack_original_victim_pos"].clone();
    assert!(!original_position.is_null());
    let near = world.host_object(actor).unwrap().get_position() + Vec3::new(5.0, 0.0, 0.0);
    let second = world
        .create_object_for_player("GroupUnit", enemy_id, near)
        .unwrap();
    world.host_object_mut(second).unwrap().active_body_ledger.health.current = 10_000.0;
    for _ in 0..120 {
        world.update_with_dt(1.0 / 30.0);
        if world.host_object(actor).unwrap().targeting.target == Some(second) {
            break;
        }
    }
    assert_eq!(world.host_object(actor).unwrap().targeting.target, Some(second));
    let after = builder.create_world_snapshot(&world).unwrap();
    let after = serde_json::to_value(&after.objects[&actor].modules.base_ai.as_ref().unwrap()).unwrap();
    let machine = &after["continuation"];
    assert_eq!(
        machine["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        machine["parent"]["state"],
        serde_json::to_value(AIState::Hunting).unwrap()
    );
    assert_eq!(machine["attack_original_victim_pos"], original_position);
}

#[test]
fn locked_hunt_parent_allows_child_attack_to_finish() {
    use generals_main::game_logic::{AIState, ObjectAudio, SessionAudio};
    use generals_main::save_load::{SnapshotBuilder, WorldSnapshot};

    fn machine(snapshot: &WorldSnapshot, id: ObjectId) -> serde_json::Value {
        let module = snapshot.objects[&id]
            .modules
            .base_ai
            .as_ref()
            .unwrap();
        serde_json::to_value(module).unwrap()["continuation"].clone()
    }

    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut source, actor, _, _) = world_with_options(&map, true, true, false);
    let enemy_id = admit_hunt_players(&mut source);
    let victim = source
        .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let target = source.host_object_mut(victim).unwrap();
    target.active_body_ledger.health.current = 10_000.0;
    target.active_body_ledger.health.maximum = 10_000.0;
    hunt(&mut source);
    for _ in 0..240 {
        let unit = source.host_object(actor).unwrap();
        if unit.targeting.target == Some(victim)
            && (unit.status.is_aiming_weapon || unit.status.is_firing_weapon)
        {
            break;
        }
        source.update_with_dt(1.0 / 30.0);
    }
    let unit = source.host_object(actor).unwrap();
    assert_eq!(unit.targeting.target, Some(victim));
    assert!(unit.status.is_aiming_weapon || unit.status.is_firing_weapon);
    let builder = SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let before = machine(&saved, actor);
    assert_eq!(
        before["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        before["parent"]["state"],
        serde_json::to_value(AIState::Hunting).unwrap()
    );
    let module = saved
        .objects
        .get_mut(&actor)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut value = serde_json::to_value(&*module).unwrap();
    value["continuation"]["locked"] = true.into();
    *module = serde_json::from_value(value).unwrap();
    let (mut receiver, receiver_id, _, _) = world_with_options(&map, true, true, false);
    let (mut peer, peer_id, _, _) = world_with_options(&map, true, true, false);
    assert_eq!(admit_hunt_players(&mut receiver), enemy_id);
    assert_eq!(admit_hunt_players(&mut peer), enemy_id);
    assert_eq!((actor, actor), (receiver_id, peer_id));
    builder
        .restore_from_snapshot(&saved, &mut receiver)
        .unwrap();
    builder.restore_from_snapshot(&saved, &mut peer).unwrap();
    receiver.destroy_object(victim).unwrap();
    receiver.update_with_dt(1.0 / 30.0);
    let after = builder.create_world_snapshot(&receiver).unwrap();
    let body = machine(&after, actor);
    assert_eq!(
        body["ai_state"],
        serde_json::to_value(AIState::Idle).unwrap()
    );
    assert_eq!(
        body["parent"]["state"],
        serde_json::to_value(AIState::Hunting).unwrap()
    );
    assert!(receiver.host_object(actor).unwrap().is_hunting());
    assert_eq!(
        machine(&builder.create_world_snapshot(&peer).unwrap(), actor),
        machine(&saved, actor)
    );
    let mut audio = SessionAudio::default();
    let frame = receiver.get_current_frame() as u32;
    receiver
        .host_object_mut(actor)
        .unwrap()
        .set_ai_state(AIState::Idle, frame, &mut ObjectAudio::queue(&mut audio));
    assert!(receiver.host_object(actor).unwrap().is_hunting());
    let (mut reloaded, reloaded_id, _, _) = world_with_options(&map, true, true, false);
    assert_eq!(admit_hunt_players(&mut reloaded), enemy_id);
    assert_eq!(reloaded_id, actor);
    builder
        .restore_from_snapshot(&after, &mut reloaded)
        .unwrap();
    assert_eq!(
        machine(&builder.create_world_snapshot(&reloaded).unwrap(), actor),
        body
    );
    let frame = reloaded.get_current_frame() as u32;
    reloaded
        .host_object_mut(actor)
        .unwrap()
        .set_ai_state(AIState::Idle, frame, &mut ObjectAudio::queue(&mut audio));
    assert!(reloaded.host_object(actor).unwrap().is_hunting());
}

#[test]
fn guard_replacement_saves_only_the_active_type_in_each_session() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, inert) = world(&map);
    let (mut peer, peer_first, _, _) = world(&map);
    assert_eq!(first, peer_first);
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    guard_area(&mut peer, "HuntTeam", "InnerPerimeter1");
    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_eq!(
        owner.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&owner).unwrap();
    let peer_saved = builder.create_world_snapshot(&peer).unwrap();
    let types = |snapshot: &generals_main::save_load::snapshot::WorldSnapshot| {
        let payload =
            serde_json::to_value(&snapshot.objects[&first].modules.base_ai.as_ref().unwrap()).unwrap();
        payload["continuation"]["guard_target_types"].clone()
    };
    assert_eq!(types(&saved), serde_json::json!(["Object", "None"]));
    assert_eq!(types(&peer_saved), serde_json::json!(["Area", "None"]));
    let (mut loaded, _, _, _) = world(&map);
    builder.restore_from_snapshot(&saved, &mut loaded).unwrap();
    assert_eq!(
        loaded.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    assert_eq!(
        types(&builder.create_world_snapshot(&loaded).unwrap()),
        serde_json::json!(["Object", "None"])
    );
}

#[test]
fn repeated_direct_guard_assignment_does_not_save_a_phantom_pending_type() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio};
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, _) = world(&map);
    let mut audio = SessionAudio::default();
    let frame = owner.get_current_frame() as u32;
    let actor = owner.host_object_mut(first).unwrap();
    actor.set_guard_position(
        Some(Vec3::new(10., 0., 20.)),
        frame,
        &mut ObjectAudio::queue(&mut audio),
    );
    actor.set_guard_position(
        Some(Vec3::new(30., 0., 40.)),
        frame,
        &mut ObjectAudio::queue(&mut audio),
    );
    let saved = generals_main::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&owner)
        .unwrap();
    let payload = serde_json::to_value(&saved.objects[&first].modules.base_ai.as_ref().unwrap()).unwrap();
    assert_eq!(
        payload["continuation"]["guard_target_types"],
        serde_json::json!(["Location", "None"])
    );
}

#[test]
fn typed_guard_continuation_retains_the_staged_target() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, _) = world(&map);
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&owner).unwrap();
    let module = saved
        .objects
        .get_mut(&first)
        .unwrap()
        .modules
        .base_ai
        .as_mut()
        .unwrap();
    let mut record = serde_json::to_value(&*module).unwrap();
    let expected = serde_json::json!(["Location", "Object"]);
    record["continuation"]["guard_target_types"] = expected.clone();
    *module = serde_json::from_value(record).unwrap();

    let decoded = generals_save::codec::decode_exact(&generals_save::codec::encode(&saved).unwrap()).unwrap();
    let (mut receiver, _, _, _) = world(&map);
    builder.restore_from_snapshot(&decoded, &mut receiver).unwrap();
    let roundtrip = builder.create_world_snapshot(&receiver).unwrap();
    let restored = serde_json::to_value(&roundtrip.objects[&first].modules.base_ai.as_ref().unwrap()).unwrap();
    assert_eq!(
        restored["continuation"]["guard_target_types"],
        expected
    );
}

#[test]
fn same_named_teams_own_independent_targets_through_retaliation_and_restore() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio, host_attack_log::AttackEvents};
    use generals_main::save_load::snapshot::{
        apply_pending_player_team_chunks, stamp_player_team_chunks,
    };
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, second, inert) = world(&map);
    let (mut peer, peer_first, peer_second, peer_inert) = world(&map);
    assert_eq!(
        (first, second, inert),
        (peer_first, peer_second, peer_inert)
    );
    for session in [&mut owner, &mut peer] {
        let mut chunks = stamp_player_team_chunks(session).unwrap();
        let teams = chunks.teams.as_mut().unwrap();
        let original = teams
            .teams
            .iter_mut()
            .find(|team| team.team_name == "HuntTeam")
            .unwrap();
        original.members = vec![first.0];
        original.common_attack_target = Some(inert.0);
        let mut other = original.clone();
        other.team_id = 99999;
        other.members = vec![second.0];
        other.common_attack_target = Some(first.0);
        teams.teams.push(other);
        teams.unique_team_id = teams.unique_team_id.max(100000);
        apply_pending_player_team_chunks(session, &chunks).unwrap();
    }
    let targets = |session: &GameLogic| {
        let mut teams: Vec<_> = stamp_player_team_chunks(session)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .filter(|team| team.team_name == "HuntTeam")
            .collect();
        teams.sort_by_key(|team| team.team_id);
        assert_eq!(teams.len(), 2);
        assert_ne!(teams[0].team_id, teams[1].team_id);
        teams
            .into_iter()
            .map(|team| (team.members.clone(), team.common_attack_target))
            .collect::<Vec<_>>()
    };
    let before = targets(&owner);
    assert!(
        before
            .iter()
            .any(|(members, target)| members == &[first.0] && *target == Some(inert.0))
    );
    assert!(
        before
            .iter()
            .any(|(members, target)| members == &[second.0] && *target == Some(first.0))
    );
    let mut audio = SessionAudio::default();
    let mut attacks = AttackEvents::default();
    let frame = owner.get_current_frame() as u32;
    owner.host_object_mut(first).unwrap().begin_guard_retaliate(
        inert,
        None,
        None,
        frame,
        &mut attacks,
        &mut ObjectAudio::queue(&mut audio),
    );
    assert!(owner.unit_command_guard_position(first, Vec3::new(10., 0., 20.)));
    let after = targets(&owner);
    assert!(
        after
            .iter()
            .any(|(members, target)| members == &[first.0] && target.is_none())
    );
    assert!(
        after
            .iter()
            .any(|(members, target)| members == &[second.0] && *target == Some(first.0))
    );
    assert_eq!(targets(&peer), before);
    let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&owner).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
    let (mut restored, _, _, _) = world(&map);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(targets(&restored), after);
    assert_eq!(targets(&peer), before);
}
