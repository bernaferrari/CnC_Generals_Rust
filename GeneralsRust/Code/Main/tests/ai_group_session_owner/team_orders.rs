use super::*;

#[test]
fn armed_group_fixture_survives_match_initialization_and_accepts_attack() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, actor, _, _) = world_with_options(&map, true, true, false);
    world.get_player_mut(1).unwrap().alliance_team = 1;
    let enemy_id = add_enemy(&mut world);
    let victim = world
        .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    assert!(world.host_object(actor).unwrap().armament.weapon.is_some());
    assert!(world.host_object(victim).unwrap().is_alive());
    assert!(world.unit_command_attack(actor, victim).unwrap());
}

#[test]
fn ordinary_free_will_vehicle_spawn_moves_in_its_own_world() {
    use generals_main::save_load::SnapshotBuilder;

    fn session(path: &std::path::Path) -> (GameLogic, ObjectId) {
        let (mut game, _, _, _) = world(path);
        let parent = game
            .create_object_for_player("FreeVehicleNest", 1, Vec3::new(130.0, 0.0, 130.0))
            .unwrap();
        for _ in 0..32 {
            game.update_with_dt(1.0 / 30.0);
            if game.host_objects().registered_values().any(|unit| unit.work.producer_id == Some(parent)) {
                break;
            }
        }
        let child = SnapshotBuilder::new().create_world_snapshot(&game)
            .unwrap()
            .objects[&parent].spawn_behavior.as_deref()
            .unwrap()
            .children[0]
            .child_id;
        (game, child)
    }

    let directory = tempfile::tempdir().unwrap();
    let path = map_file(directory.path());
    let (mut owner, child) = session(&path);
    let (peer, peer_child) = session(&path);
    assert_eq!(child, peer_child);
    let initial = owner.host_object(child).unwrap().get_position();
    assert!(!owner.host_object(child).unwrap().status.disabled.held);
    assert!(!peer.host_object(peer_child).unwrap().status.disabled.held);
    for _ in 0..120 {
        owner.update_with_dt(1.0 / 30.0);
    }
    assert!(
        owner.host_object(child).unwrap().get_position().distance(initial) > 20.0,
        "the authored exit path must carry the child out of the structure"
    );
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::Move {
                destination: Vec3::new(260.0, 0.0, 130.0),
            },
            player_id: 1,
            command_id: 1,
            timestamp: UNIX_EPOCH,
            selected_units: vec![child],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    for _ in 0..240 {
        owner.update_with_dt(1.0 / 30.0);
    }
    assert!(owner.host_object(child).unwrap().get_position().distance(initial) > 1.0);
    assert!(owner.host_object(child).unwrap().get_position().distance(Vec3::new(260.0, 0.0, 130.0)) < 12.0,
        "vehicle failed to reach commanded destination: {:?}", owner.host_object(child).unwrap().get_position());
    assert_eq!(peer.host_object(peer_child).unwrap().get_position(), initial);
}

#[test]
fn team_attack_orders_only_spawned_slaves_without_free_will() {
    use generals_main::save_load::SnapshotBuilder;

    fn setup(path: &std::path::Path) -> (GameLogic, ObjectId, ObjectId, ObjectId, Vec<ObjectId>) {
        let (mut game, _, _, _) = world(path);
        let enemy_id = add_enemy(&mut game);
        let mut children = Vec::new();
        let mut parents = Vec::new();
        for name in ["LockedSpawn", "FreeSpawn"] {
            let parent = game
                .create_object_for_player(name, 1, Vec3::new(50.0, 0.0, 40.0))
                .unwrap();
            game.host_object_mut(parent).unwrap().identity.team_instance_name = "HuntTeam".into();
            game.activate_team_for_host_object(parent);
            parents.push(parent);
            for _ in 0..32 {
                game.update_with_dt(1.0 / 30.0);
                if game.host_objects().registered_values().any(|unit| unit.work.producer_id == Some(parent)) {
                    break;
                }
            }
            let snapshot = SnapshotBuilder::new().create_world_snapshot(&game).unwrap();
            let child = snapshot.objects[&parent].spawn_behavior.as_deref().unwrap()
                .children[0].child_id;
            assert!(!game.host_object(child).unwrap().status.disabled.held);
            children.push(child);
        }
        let target = game
            .create_object_for_player("GroupUnit", enemy_id, Vec3::new(100.0, 0.0, 40.0))
            .unwrap();
        game.host_object_mut(target).unwrap().identity.name = "SpawnOrderTarget".into();
        (game, target, children[0], children[1], parents)
    }

    let root = tempfile::tempdir().unwrap();
    let path = map_file(root.path());
    let (mut owner, target, locked, free, parents) = setup(&path);
    let (peer, peer_target, peer_locked, peer_free, peer_parents) = setup(&path);
    assert_eq!(
        (target, locked, free),
        (peer_target, peer_locked, peer_free)
    );
    run_action_with_parameters(
        &mut owner,
        ScriptActionType::TeamAttackNamed,
        [
            Parameter::with_string(ParameterType::Team, "HuntTeam".into()),
            Parameter::with_string(ParameterType::Unit, "SpawnOrderTarget".into()),
        ],
    );
    assert_eq!(owner.host_object(locked).unwrap().targeting.target, Some(target));
    assert_eq!(owner.host_object(free).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(locked).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(free).unwrap().targeting.target, None);
    assert_eq!(parents, peer_parents);
    let ground = Vec3::new(90.0, 0.0, 60.0);
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackPosition {
                location: Some(ground),
                max_shots: 3,
            },
            player_id: 1,
            command_id: 1,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(
        owner.host_object(locked).unwrap().targeting.target_location,
        Some(ground)
    );
    assert_eq!(owner.host_object(free).unwrap().targeting.target_location, None);
    assert_eq!(peer.host_object(locked).unwrap().targeting.target_location, None);
    assert_eq!(owner.host_object(locked).unwrap().armament.firing.max_shots_to_fire, 3);
    assert!(!owner.host_object(locked).unwrap().targeting.force_attack);
    let parent_position = owner.host_object(parents[0]).unwrap().get_position();
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackPosition {
                location: None,
                max_shots: 7,
            },
            player_id: 1,
            command_id: 2,
            timestamp: UNIX_EPOCH,
            selected_units: vec![parents[0]],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(
        owner.host_object(locked).unwrap().targeting.target_location,
        Some(parent_position)
    );
    assert_eq!(owner.host_object(locked).unwrap().armament.firing.max_shots_to_fire, 7);
    let snapshot = generals_main::save_load::SnapshotBuilder::new()
        .create_world_snapshot(&owner)
        .unwrap();
    let (mut restored, _, _, _, _) = setup(&path);
    generals_main::save_load::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    generals_main::command_executor::CommandExecutor::new(&mut restored, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackObject { target_id: target },
            player_id: 1,
            command_id: 3,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(restored.host_object(locked).unwrap().targeting.target, Some(target));
    assert!(restored.host_object(locked).unwrap().targeting.force_attack);
    assert_eq!(restored.host_object(free).unwrap().targeting.target, None);
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::ForceAttackObject { target_id: target },
            player_id: 1,
            command_id: 3,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(owner.host_object(locked).unwrap().targeting.target, Some(target));
    assert!(owner.host_object(locked).unwrap().targeting.force_attack);
    assert_eq!(owner.host_object(free).unwrap().targeting.target, None);

    // aiForceAttackObject is an aiDoCommand operation before it is an attack
    // state entry. ForbidPlayerCommands rejects only the player-source slave
    // order; the same locked roster entry remains script-admittable.
    owner.host_object_mut(locked).unwrap().targeting.target = None;
    owner.host_object_mut(locked).unwrap().set_force_attack(false);
    owner.host_object_mut(locked).unwrap().orders.forbid_player_commands = true;
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::ForceAttackObject { target_id: target },
            player_id: 1,
            command_id: 4,
            timestamp: UNIX_EPOCH,
            selected_units: parents.clone(),
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(owner.host_object(locked).unwrap().targeting.target, None);
    run_action_with_parameters(
        &mut owner,
        ScriptActionType::TeamAttackNamed,
        [
            Parameter::with_string(ParameterType::Team, "HuntTeam".into()),
            Parameter::with_string(ParameterType::Unit, "SpawnOrderTarget".into()),
        ],
    );
    assert_eq!(owner.host_object(locked).unwrap().targeting.target, Some(target));
    assert!(owner.host_object(locked).unwrap().targeting.force_attack);
    assert_eq!(peer.host_object(locked).unwrap().targeting.target, None);
    assert_eq!(peer.host_object(free).unwrap().targeting.target, None);
}

#[test]
fn attack_own_position_forwards_the_containers_position_to_its_passenger() {
    use generals_main::game_logic::Weapon;
    fn setup(path: &std::path::Path) -> (GameLogic, ObjectId, ObjectId) {
        let (mut game, passenger, _, _) = world_with_transport(path, true);
        let garrison = game
            .create_object_for_player("GroupVisibleGarrison", 1, Vec3::new(42.0, 0.0, 40.0))
            .unwrap();
        assert!(game.unit_command_order_enter(passenger, garrison));
        game.try_physics_collide(passenger, garrison, 1.0).unwrap();
        let unit = game.host_object_mut(passenger).unwrap();
        assert_eq!(unit.transit.contained_by, Some(garrison));
        unit.armament.weapon = Some(Weapon {
            damage: 10.0,
            range: 200.0,
            ..Weapon::default()
        });
        unit.set_force_attack(true);
        (game, garrison, passenger)
    }
    let root = tempfile::tempdir().unwrap();
    let path = map_file(root.path());
    let (mut owner, garrison, passenger) = setup(&path);
    let (peer, peer_garrison, peer_passenger) = setup(&path);
    assert_eq!((garrison, passenger), (peer_garrison, peer_passenger));
    let position = owner.host_object(garrison).unwrap().get_position();
    assert_ne!(
        owner.host_object(passenger).unwrap().get_position(),
        position
    );
    generals_main::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_command(GameCommand {
            command_type: CommandType::AttackPosition {
                location: None,
                max_shots: 4,
            },
            player_id: 1,
            command_id: 1,
            timestamp: UNIX_EPOCH,
            selected_units: vec![garrison],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert_eq!(
        owner.host_object(passenger).unwrap().targeting.target_location,
        Some(position)
    );
    assert_eq!(owner.host_object(passenger).unwrap().armament.firing.max_shots_to_fire, 4);
    assert!(!owner.host_object(passenger).unwrap().targeting.force_attack);
    assert_eq!(peer.host_object(passenger).unwrap().targeting.target_location, None);
}

#[test]
fn team_hunt_membership_named_leave_retirement_and_reset_are_session_owned() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, inert) = world(&map);
    let (mut peer, peer_first, peer_second, peer_inert) = world(&map);
    assert_eq!(
        (first, second, inert),
        (peer_first, peer_second, peer_inert)
    );
    hunt(&mut owner);
    hunt(&mut peer);
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(inert), None);
    assert!(owner.host_object(first).unwrap().is_hunting());
    assert!(owner.host_object(second).unwrap().is_hunting());
    assert_eq!(owner.ai_group_id_of(first), peer.ai_group_id_of(first));
    let old_group = owner.ai_group_id_of(first).unwrap();
    hunt(&mut owner);
    assert_ne!(owner.ai_group_id_of(first), Some(old_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(peer.ai_group_id_of(first), Some(old_group));

    run_action(
        &mut owner,
        ScriptActionType::NamedGuard,
        Parameter::with_string(ParameterType::Unit, "First".into()),
    );
    assert_eq!(owner.ai_group_id_of(first), None);
    assert_eq!(
        owner.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    assert_eq!(owner.host_object(first).unwrap().motion.navigation.formation_id, 17);
    assert_eq!(
        owner.host_object(first).unwrap().motion.navigation.formation_offset,
        glam::Vec2::new(5.0, -7.0)
    );
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );

    owner.destroy_object(second).unwrap();
    assert!(
        owner.ai_group_id_of(second).is_some(),
        "queued removal retains membership until destructor"
    );
    owner.try_process_destroy_list().unwrap();
    assert_eq!(owner.ai_group_id_of(second), None);
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    // Finish the previous lifetime before admitting a replacement with the
    // same ID; its group membership must not follow the new birth.
    peer.destroy_object(first).unwrap();
    peer.try_process_destroy_list().unwrap();
    let replacement = generals_main::game_logic::Object::new(
        generals_main::game_logic::ThingTemplate::new("Replacement"),
        first,
        generals_main::game_logic::Team::USA,
    );
    peer.try_add_object(replacement).unwrap();
    assert_eq!(peer.ai_group_id_of(first), None);
    assert_eq!(
        peer.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    peer.reset();
    assert_eq!(peer.ai_group_id_of(first), None);
    assert_eq!(owner.ai_group_id_of(first), None);
}

#[test]
fn current_hunt_and_named_guard_continue_after_save_load() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut original, first, second, _) = world(&map);
    hunt(&mut original);
    let builder = generals_main::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
    let (mut restored, _, _, _) = world(&map);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();

    // The currently migrated gameplay consumers never read a preexisting
    // group's speed or members after load. NamedGuard leaves the group, then
    // TeamHunt builds a fresh one from this session's resident Team roster.
    for game in [&mut original, &mut restored] {
        run_action(
            game,
            ScriptActionType::NamedGuard,
            Parameter::with_string(ParameterType::Unit, "First".into()),
        );
    }
    for id in [first, second] {
        let a = original.host_object(id).unwrap();
        let b = restored.host_object(id).unwrap();
        assert_eq!(a.ai_state(), b.ai_state());
        assert_eq!(a.is_hunting(), b.is_hunting());
        assert_eq!(a.motion.navigation.formation_id, b.motion.navigation.formation_id);
        assert_eq!(a.motion.navigation.formation_offset, b.motion.navigation.formation_offset);
    }
    hunt(&mut original);
    hunt(&mut restored);
    // The team snapshot preserves roster order. A fresh TeamHunt must pick
    // the same first member even after loading and replacing the guard order.
    for game in [&original, &restored] {
        assert_eq!(
            game.ai_group_members_of(first).as_deref(),
            Some(&[second, first][..])
        );
    }
    for id in [first, second] {
        let a = original.host_object(id).unwrap();
        let b = restored.host_object(id).unwrap();
        assert_eq!(a.ai_state(), b.ai_state());
        assert_eq!(a.is_hunting(), b.is_hunting());
        assert_eq!(a.motion.navigation.formation_id, b.motion.navigation.formation_id);
        assert_eq!(a.motion.navigation.formation_offset, b.motion.navigation.formation_offset);
    }
}

#[test]
fn team_guard_object_creates_a_receiving_group_only_after_target_and_team_resolve() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut owner, first, second, target) = world(&map);
    let (mut peer, peer_first, peer_second, peer_target) = world(&map);
    assert_eq!(
        (first, second, target),
        (peer_first, peer_second, peer_target)
    );
    hunt(&mut owner);
    hunt(&mut peer);
    let original_group = owner.ai_group_id_of(first).unwrap();

    guard_object(&mut owner, "HuntTeam", "MissingTarget");
    guard_object(&mut owner, "MissingTeam", "Inert");
    assert_eq!(owner.ai_group_id_of(first), Some(original_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );

    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_ne!(owner.ai_group_id_of(first), Some(original_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(target), None);
    for id in [first, second] {
        assert_eq!(owner.host_object(id).unwrap().guard_target(), Some(target));
        assert!(peer.host_object(id).unwrap().is_hunting());
    }
    assert_eq!(peer.ai_group_id_of(first), Some(original_group));
    assert_eq!(owner.host_object(first).unwrap().motion.navigation.formation_id, 17);
    assert_eq!(
        owner.host_object(first).unwrap().motion.navigation.formation_offset,
        glam::Vec2::new(5.0, -7.0)
    );

    run_action(
        &mut owner,
        ScriptActionType::NamedGuard,
        Parameter::with_string(ParameterType::Unit, "First".into()),
    );
    assert_eq!(owner.ai_group_id_of(first), None);
    assert_eq!(
        owner.ai_group_members_of(second).as_deref(),
        Some(&[second][..])
    );
    assert_eq!(
        peer.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
}

#[test]
fn team_guard_area_borrows_the_qualified_polygon_and_group_from_each_world() {
    let root = tempfile::tempdir().unwrap();
    let owner_map = map_file_with_area(root.path(), 0);
    let peer_map = map_file_with_area(root.path(), 200);
    let (mut owner, first, second, inert) = world(&owner_map);
    let (mut peer, peer_first, peer_second, _) = world(&peer_map);
    assert_eq!((first, second), (peer_first, peer_second));
    owner.get_player_mut(1).unwrap().start_position = 0;
    peer.get_player_mut(1).unwrap().start_position = 0;
    hunt(&mut owner);
    hunt(&mut peer);
    let original_group = owner.ai_group_id_of(first).unwrap();
    guard_area(&mut owner, "HuntTeam", "MissingArea");
    guard_area(&mut owner, "MissingTeam", "InnerPerimeter1");
    assert_eq!(owner.ai_group_id_of(first), Some(original_group));
    assert!(owner.host_object(first).unwrap().is_hunting());

    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_eq!(
        owner.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    guard_area(&mut owner, "HuntTeam", "[Skirmish]MyInnerPerimeter");
    assert_ne!(owner.ai_group_id_of(first), Some(original_group));
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(inert), None);
    for id in [first, second] {
        let unit = owner.host_object(id).unwrap();
        assert_eq!(
            unit.guard_area_trigger().as_deref(),
            Some("InnerPerimeter1")
        );
        assert_eq!(unit.guard_position(), Some(Vec3::new(20.0, 0.0, 20.0)));
        assert_eq!(unit.guard_target(), None);
        assert_eq!(
            unit.ai_state(),
            generals_main::game_logic::AIState::GuardingArea
        );
        assert!(!unit.is_hunting());
        assert!(peer.host_object(id).unwrap().is_hunting());
    }
    assert_eq!(peer.ai_group_id_of(first), Some(original_group));
    guard_area(&mut peer, "HuntTeam", "[Skirmish]MyInnerPerimeter");
    assert_eq!(
        peer.host_object(first)
            .unwrap()
            .guard_area_trigger()
            .as_deref(),
        Some("InnerPerimeter1")
    );
    assert_eq!(
        peer.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(220.0, 0.0, 220.0))
    );
    assert_eq!(
        owner.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(20.0, 0.0, 20.0))
    );
    assert_eq!(owner.host_object(first).unwrap().motion.navigation.formation_id, 17);
}

#[test]
fn team_guard_position_uses_receiving_waypoint_and_owned_group() {
    let root = tempfile::tempdir().unwrap();
    let owner_map = map_file_with_area(root.path(), 0);
    let peer_map = map_file_with_area(root.path(), 200);
    let (mut owner, first, second, inert) = world(&owner_map);
    let (mut peer, peer_first, peer_second, _) = world(&peer_map);
    assert_eq!((first, second), (peer_first, peer_second));
    hunt(&mut owner);
    hunt(&mut peer);
    let old_group = owner.ai_group_id_of(first).unwrap();
    guard_position(&mut owner, "HuntTeam", "MissingWaypoint");
    guard_position(&mut owner, "MissingTeam", "OwnedWaypoint");
    assert_eq!(owner.ai_group_id_of(first), Some(old_group));
    assert!(owner.host_object(first).unwrap().is_hunting());

    guard_object(&mut owner, "HuntTeam", "Inert");
    assert_eq!(
        owner.host_object(first).unwrap().guard_target(),
        Some(inert)
    );
    let previous = owner.ai_group_id_of(first);
    guard_position(&mut owner, "HuntTeam", "OwnedWaypoint");
    assert_ne!(owner.ai_group_id_of(first), previous);
    assert_eq!(
        owner.ai_group_members_of(first).as_deref(),
        Some(&[second, first][..])
    );
    assert_eq!(owner.ai_group_id_of(inert), None);
    for id in [first, second] {
        let object = owner.host_object(id).unwrap();
        assert_eq!(object.guard_position(), Some(Vec3::new(80.0, 0.0, 100.0)));
        assert_eq!(
            object.ai_state(),
            generals_main::game_logic::AIState::GuardingArea
        );
        // C++ privateGuardPosition does not erase m_objectToGuard.
        assert_eq!(object.guard_target(), Some(inert));
        assert!(!object.is_hunting());
        assert!(peer.host_object(id).unwrap().is_hunting());
    }
    assert_eq!(peer.ai_group_id_of(first), Some(old_group));
    guard_position(&mut peer, "HuntTeam", "OwnedWaypoint");
    assert_eq!(
        peer.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(280.0, 0.0, 300.0))
    );
    assert_eq!(
        owner.host_object(first).unwrap().guard_position(),
        Some(Vec3::new(80.0, 0.0, 100.0))
    );
    assert_eq!(owner.host_object(first).unwrap().motion.navigation.formation_id, 17);
}
