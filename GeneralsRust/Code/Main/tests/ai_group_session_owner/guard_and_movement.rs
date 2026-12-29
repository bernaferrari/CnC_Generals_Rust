use super::*;

#[test]
fn enclosing_boarding_leaves_only_the_receiving_worlds_group() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, _) = world_with_transport(&map, true);
    let (mut peer, peer_first, peer_second, _) = world_with_transport(&map, true);
    assert_eq!((first, second), (peer_first, peer_second));
    hunt(&mut owner);
    hunt(&mut peer);
    let group = owner
        .ai_group_id_of(first)
        .expect("first belongs to a live team group");
    let peer_group = peer
        .ai_group_id_of(peer_first)
        .expect("peer owns its own group");
    let owner_carrier = owner
        .create_object_for_player("GroupCarrier", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    let peer_carrier = peer
        .create_object_for_player("GroupCarrier", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    assert_eq!(owner_carrier, peer_carrier);
    assert!(owner.can_unit_enter_normal_target(first, owner_carrier));
    assert!(owner.unit_command_order_enter(first, owner_carrier));
    // Suppress only this pair's collision so update_support_states performs
    // the first entry; the peer below exercises the collision route directly.
    owner
        .host_object_mut(first)
        .unwrap()
        .set_ignore_collisions_with(Some(owner_carrier));
    assert_eq!(
        owner.ai_group_id_of(first),
        Some(group),
        "ordering Enter is not boarding"
    );
    for _ in 0..120 {
        owner.update_with_dt(1.0 / 30.0);
        if owner.host_object(first).unwrap().transit.contained_by == Some(owner_carrier) {
            break;
        }
    }
    assert_eq!(
        owner.host_object(first).unwrap().transit.contained_by,
        Some(owner_carrier)
    );
    assert_eq!(owner.ai_group_id_of(first), None);
    assert_eq!(
        owner.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    assert_eq!(owner.host_object(first).unwrap().motion.navigation.formation_id, 17);
    assert_eq!(peer.ai_group_id_of(peer_first), Some(peer_group));
    assert_eq!(peer.ai_group_id_of(peer_second), Some(peer_group));
    assert_eq!(peer.host_object(peer_first).unwrap().transit.contained_by, None);

    // The second live boarding path is PhysicsBehavior::onCollide.
    assert!(peer.unit_command_order_enter(peer_first, peer_carrier));
    peer.try_physics_collide(peer_first, peer_carrier, 1.0)
        .unwrap();
    assert_eq!(
        peer.host_object(peer_first).unwrap().transit.contained_by,
        Some(peer_carrier)
    );
    assert_eq!(peer.ai_group_id_of(peer_first), None);
    assert_eq!(
        peer.ai_group_members_of(peer_second).as_deref(),
        Some(&[peer_second][..])
    );
    assert_eq!(owner.ai_group_id_of(second), Some(group));

    // A non-enclosing garrison does not remove its passenger from the world
    // or from their group (OpenContain::addToContain).
    let (mut visible, visible_first, visible_second, _) = world_with_transport(&map, true);
    hunt(&mut visible);
    let visible_group = visible.ai_group_id_of(visible_first).unwrap();
    let garrison = visible
        .create_object_for_player("GroupVisibleGarrison", 1, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();
    assert!(visible.unit_command_order_enter(visible_first, garrison));
    visible
        .try_physics_collide(visible_first, garrison, 1.0)
        .unwrap();
    assert_eq!(
        visible.host_object(visible_first).unwrap().transit.contained_by,
        Some(garrison)
    );
    assert!(!visible.host_object(visible_first).unwrap().status.masked);
    assert_eq!(visible.ai_group_id_of(visible_first), Some(visible_group));
    assert_eq!(visible.ai_group_id_of(visible_second), Some(visible_group));
    assert_eq!(owner.ai_group_id_of(second), Some(group));
}

#[test]
fn live_hijacker_ride_leaves_only_its_receiving_ai_group() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, _) = world(&map);
    let (mut peer, peer_first, peer_second, _) = world(&map);
    fn add_vehicle_owner(world: &mut GameLogic) -> u32 {
        world.get_player_mut(1).unwrap().alliance_team = 1;
        add_controller(world, Team::GLA, "VehicleOwner", true, Some(2))
    }
    let enemy_id = add_vehicle_owner(&mut owner);
    assert_eq!(add_vehicle_owner(&mut peer), enemy_id);

    let hijacker = owner
        .create_object_for_player("GLAInfantryHijacker", 1, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let peer_hijacker = peer
        .create_object_for_player("GLAInfantryHijacker", 1, Vec3::new(100.0, 0.0, 100.0))
        .unwrap();
    let vehicle = owner
        .create_object_for_player("GroupHijackVehicle", enemy_id, Vec3::new(102.0, 0.0, 100.0))
        .unwrap();
    let peer_vehicle = peer
        .create_object_for_player("GroupHijackVehicle", enemy_id, Vec3::new(102.0, 0.0, 100.0))
        .unwrap();
    assert_eq!((hijacker, vehicle), (peer_hijacker, peer_vehicle));
    for (world, actor) in [(&mut owner, hijacker), (&mut peer, peer_hijacker)] {
        world.host_object_mut(actor).unwrap().identity.team_instance_name = "HuntTeam".into();
        world.activate_team_for_host_object(actor);
        hunt(world);
        assert!(world.ai_group_id_of(actor).is_some());
    }
    assert_eq!(owner.ai_group_id_of(hijacker), owner.ai_group_id_of(first));
    assert_eq!(
        peer.ai_group_id_of(peer_hijacker),
        peer.ai_group_id_of(peer_first)
    );
    assert_eq!(owner.ai_group_id_of(first), peer.ai_group_id_of(peer_first));
    assert_eq!(
        owner.ai_group_id_of(second),
        peer.ai_group_id_of(peer_second)
    );

    assert_eq!(
        owner.object_relationship(
            owner.host_object(hijacker).unwrap(),
            owner.host_object(vehicle).unwrap(),
        ),
        game_engine::common::game_common::Relationship::Enemies,
    );
    owner.queue_command(GameCommand {
        command_type: CommandType::Hijack { target_id: vehicle },
        player_id: 1,
        command_id: 9001,
        timestamp: UNIX_EPOCH + Duration::from_secs(1),
        selected_units: vec![hijacker],
        modifier_keys: ModifierKeys::default(),
    });
    owner.process_commands();
    let ordered = owner.host_object(hijacker).expect("ordered hijacker");
    assert_eq!(
        ordered.ai_state(),
        generals_main::game_logic::AIState::SpecialAbility
    );
    assert_eq!(ordered.targeting.target, Some(vehicle));
    for _ in 0..180 {
        if owner
            .host_object(hijacker)
            .is_some_and(|actor| actor.abilities.interactions.hijacker.in_vehicle)
        {
            break;
        }
        owner.update_with_dt(1.0 / 30.0);
    }

    let rider = owner
        .host_object(hijacker)
        .expect("retained riding hijacker");
    assert!(
        rider.abilities.interactions.hijacker.in_vehicle,
        "the real Hijack ability completed"
    );
    assert_eq!(rider.ai_state(), generals_main::game_logic::AIState::Idle);
    assert!(rider.display.appearance.drawable_hidden);
    assert_eq!(owner.ai_group_id_of(hijacker), None);
    let remaining_owner_members = owner.ai_group_members_of(first).unwrap();
    assert!(remaining_owner_members.contains(&second));
    assert!(!remaining_owner_members.contains(&hijacker));
    assert!(peer.ai_group_id_of(peer_hijacker).is_some());
    assert!(!peer.host_object(peer_hijacker).unwrap().abilities.interactions.hijacker.in_vehicle);
}

#[test]
fn script_guard_exits_attack_move_in_the_receiving_world() {
    use generals_main::game_logic::{AIState, ObjectAudio, SessionAudio};
    let root = tempfile::tempdir().unwrap();
    let map = map_file_with_area(root.path(), 0);
    let (mut owner, first, _, _) = world(&map);
    let (mut peer, peer_first, _, _) = world(&map);
    assert_eq!(first, peer_first);
    let mut audio = SessionAudio::default();
    for session in [&mut owner, &mut peer] {
        let frame = session.get_current_frame() as u32;
        let actor = session.host_object_mut(first).unwrap();
        actor.set_ai_state(AIState::AttackMoving, frame, &mut ObjectAudio::queue(&mut audio));
        actor.orders.randomly_offset_mood_check = false;
    }
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    let actor = owner.host_object(first).unwrap();
    assert_eq!(actor.ai_state(), AIState::GuardingArea);
    assert!(
        actor.orders.randomly_offset_mood_check,
        "AttackMove exit enters the child Idle body"
    );
    let other = peer.host_object(first).unwrap();
    assert_eq!(other.ai_state(), AIState::AttackMoving);
    assert!(!other.orders.randomly_offset_mood_check);
}

#[test]
fn locked_attack_move_parent_allows_child_attack_to_finish() {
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
    source.get_player_mut(1).unwrap().alliance_team = 1;
    let enemy_id = add_enemy(&mut source);
    let victim = source
        .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let goal = Vec3::new(140.0, 0.0, 140.0);
    assert!(source.unit_command_attack_move_to(actor, goal).unwrap());
    assert!(source.unit_command_attack(actor, victim).unwrap());
    let builder = SnapshotBuilder::new();
    let mut saved = builder.create_world_snapshot(&source).unwrap();
    let before = machine(&saved, actor);
    assert_eq!(
        before["ai_state"],
        serde_json::to_value(AIState::Attacking).unwrap()
    );
    assert_eq!(
        before["parent"]["state"],
        serde_json::to_value(AIState::AttackMoving).unwrap()
    );
    assert_eq!(
        before["parent"]["goals"]["position"],
        serde_json::to_value(goal).unwrap()
    );
    let redirected = Vec3::new(220.0, 0.0, 140.0);
    assert!(
        source
            .unit_command_attack_move_to(actor, redirected)
            .unwrap()
    );
    let redirected_body = machine(&builder.create_world_snapshot(&source).unwrap(), actor);
    assert_eq!(
        redirected_body["parent"]["goals"]["position"],
        serde_json::to_value(redirected).unwrap()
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
    for session in [&mut receiver, &mut peer] {
        session.get_player_mut(1).unwrap().alliance_team = 1;
        assert_eq!(add_enemy(session), enemy_id);
    }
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
        serde_json::to_value(AIState::AttackMoving).unwrap()
    );
    assert_eq!(
        receiver.host_object(actor).unwrap().motion.navigation.requested_destination,
        Some(goal)
    );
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
    assert_eq!(
        receiver.host_object(actor).unwrap().ai_state(),
        AIState::AttackMoving
    );
    let (mut reloaded, reloaded_id, _, _) = world_with_options(&map, true, true, false);
    reloaded.get_player_mut(1).unwrap().alliance_team = 1;
    assert_eq!(add_enemy(&mut reloaded), enemy_id);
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
    assert_eq!(
        reloaded.host_object(actor).unwrap().ai_state(),
        AIState::AttackMoving
    );
}
