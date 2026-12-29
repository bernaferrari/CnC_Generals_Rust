use super::*;

#[test]
fn cave_enter_queries_use_shared_capacity_and_occupants() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let setup = |world: &mut GameLogic| {
        let a = world
            .create_object_for_player("OwnedCave", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let b = world
            .create_object_for_player("OwnedCave", players.rider, Vec3::new(70., 0., 50.))
            .unwrap();
        for cave in [a, b] {
            world
                .host_object_mut(cave)
                .unwrap()
                .install_cave_contain(7, 10);
            world
                .cave_networks_mut()
                .register_cave(cave, 7);
        }
        let outsider = world
            .create_object_for_player("OwnedGarrisonRider", players.host, Vec3::new(70., 0., 50.))
            .unwrap();
        (a, b, outsider)
    };
    let (a, b, outsider) = setup(&mut game);
    let (peer_a, peer_b, peer_outsider) = setup(&mut peer);
    assert_eq!(
        (a, b, outsider, rider),
        (peer_a, peer_b, peer_outsider, peer_rider)
    );
    assert!(
        game.unit_command_set_ai_state(rider, AIState::Entering)
            .unwrap()
    );
    game.host_object_mut(rider).unwrap().targeting.target = Some(a);
    game.try_physics_collide(rider, a, 1.0).unwrap();
    assert!(game.cave_networks().is_in_network(7, rider));
    assert!(!game.can_unit_enter_normal_target(outsider, b));
    assert!(peer.can_unit_enter_normal_target(peer_outsider, peer_b));

    for _ in 1..10 {
        let unit = game
            .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let peer_unit = peer
            .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        assert_eq!(unit, peer_unit);
        assert!(
            game.unit_command_set_ai_state(unit, AIState::Entering)
                .unwrap()
        );
        game.host_object_mut(unit).unwrap().targeting.target = Some(a);
        game.try_physics_collide(unit, a, 1.0).unwrap();
    }
    let overflow = game
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(70., 0., 50.))
        .unwrap();
    let peer_overflow = peer
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(70., 0., 50.))
        .unwrap();
    assert_eq!(overflow, peer_overflow);
    assert_eq!(
        game.normal_enter_available_capacity_for(overflow, b),
        Some(0)
    );
    assert_eq!(
        peer.normal_enter_available_capacity_for(peer_overflow, peer_b),
        Some(1)
    );
    assert!(!game.can_unit_enter_normal_target(overflow, b));
    assert!(peer.can_unit_enter_normal_target(peer_overflow, peer_b));
    let restricted = peer
        .create_object_for_player("RestrictedCave", players.rider, Vec3::new(80., 0., 50.))
        .unwrap();
    peer.host_object_mut(restricted)
        .unwrap()
        .install_cave_contain(8, 10);
    assert!(peer.can_unit_enter_normal_target(peer_overflow, restricted));
    assert!(
        CommandExecutor::new(&mut game, players.rider)
            .execute_command(GameCommand {
                command_type: CommandType::Enter { target_id: b },
                player_id: players.rider,
                command_id: 87,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![overflow],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap() == CommandResult::InvalidCommand);

    // A stale entrance-local list must not manufacture a shared passenger.
    let ghost_position = peer.host_object(peer_outsider).unwrap().get_position();
    peer.host_object_mut(peer_b)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .garrisoned_units
        .push(peer_outsider);
    assert!(CommandExecutor::new(&mut peer, players.rider)
            .execute_command(GameCommand {
                command_type: CommandType::Exit,
                player_id: players.rider,
                command_id: 88,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![peer_b],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap() == CommandResult::InvalidCommand);
    assert_eq!(peer.host_object(peer_outsider).unwrap().get_position(),
        ghost_position
    );
    assert!(!peer.evacuate_container_now(peer_b, false).unwrap());
    assert_eq!(
        peer.host_object(peer_outsider).unwrap().get_position(),
        ghost_position
    );
}

#[test]
fn cave_snapshot_postload_restores_receiving_passengers_and_original_team() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut source, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let make_caves = |world: &mut GameLogic| {
        let first = world.create_object_for_player("OwnedCave", players.host, Vec3::new(50., 0., 50.)).unwrap();
        let second = world.create_object_for_player("OwnedCave", players.host, Vec3::new(70., 0., 50.)).unwrap();
        (first, second)
    };
    let (first, second) = make_caves(&mut source);
    let (peer_first, peer_second) = make_caves(&mut peer);
    assert_eq!((first, second, rider), (peer_first, peer_second, peer_rider));
    let original_team = source.host_object(first).unwrap().team_instance_identity();
    source.unit_command_set_ai_state(rider, AIState::Entering).unwrap();
    source.host_object_mut(rider).unwrap().targeting.target = Some(first);
    source.try_physics_collide(rider, first, 1.0).unwrap();
    assert_eq!(source.cave_networks().contained_for_index(7), vec![rider]);
    assert_eq!(source.host_object(first).unwrap().owner_player_id, Some(players.rider));

    let builder = SnapshotBuilder::new();
    let snapshot = clone_bincode_snapshot(&builder.create_world_snapshot(&source).unwrap());
    let mut invalid = clone_bincode_snapshot(&snapshot);
    assert!(invalid.cave_system.record_enter(7, ObjectId(900_000), first, Team::USA).0);
    let (mut rejecting, rejecting_host, _, _) = world(&map, false);
    rejecting.host_object_mut(rejecting_host).unwrap().active_body_ledger.health.current = 321.0;
    assert!(builder.restore_from_snapshot(&invalid, &mut rejecting).is_err());
    assert_eq!(rejecting.host_object(rejecting_host).unwrap().active_body_ledger.health.current, 321.0);
    let (mut receiving, _, _, _) = world(&map, false);
    builder.restore_from_snapshot(&snapshot, &mut receiving).unwrap();
    assert_eq!(receiving.cave_networks().cave_ids_for_index(7), vec![first, second]);
    assert_eq!(receiving.cave_networks().contained_for_index(7), vec![rider]);
    assert_eq!(receiving.host_object(rider).unwrap().transit.contained_by, Some(first));
    assert!(receiving.host_object(rider).unwrap().display.appearance.drawable_hidden);
    assert_eq!(receiving.host_object(first).unwrap().owner_player_id, Some(players.rider));
    assert!(receiving.exit_cave_unit(rider, second));
    assert_eq!(receiving.host_object(first).unwrap().team_instance_identity(), original_team);
    assert_eq!(receiving.host_object(second).unwrap().team_instance_identity(), original_team);
    assert_eq!(receiving.host_object(rider).unwrap().transit.contained_by, None);
    assert!(!receiving.host_object(rider).unwrap().display.appearance.drawable_hidden);
    assert_eq!(source.cave_networks().contained_for_index(7), vec![rider]);
    assert!(source.host_object(rider).unwrap().display.appearance.drawable_hidden);
    assert!(peer.cave_networks().contained_for_index(7).is_empty());
    assert!(!peer.host_object(peer_rider).unwrap().display.appearance.drawable_hidden);
}

#[test]
fn reset_retires_only_the_receiving_worlds_cave_trackers() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let make_cave = |world: &mut GameLogic, owner| {
        let cave = world
            .create_object_for_player("OwnedCave", owner, Vec3::new(50., 0., 50.))
            .unwrap();
        world
            .host_object_mut(cave)
            .unwrap()
            .install_cave_contain(7, 10);
        world
            .cave_networks_mut()
            .register_cave(cave, 7);
        cave
    };
    let cave = make_cave(&mut game, players.rider);
    let peer_cave = make_cave(&mut peer, players.rider);
    assert_eq!((cave, rider), (peer_cave, peer_rider));
    for (world, unit, entrance) in [(&mut game, rider, cave), (&mut peer, peer_rider, peer_cave)] {
        assert!(
            world
                .unit_command_set_ai_state(unit, AIState::Entering)
                .unwrap()
        );
        world.host_object_mut(unit).unwrap().targeting.target = Some(entrance);
        world.try_physics_collide(unit, entrance, 1.0).unwrap();
        assert_eq!(
            world.cave_networks().contained_for_index(7),
            vec![unit]
        );
    }
    game.reset();
    assert!(game.cave_networks().network(7).is_none());
    assert_eq!(game.cave_networks().index_of(cave), None);
    assert!(game.host_object(cave).is_none());
    assert_eq!(
        peer.cave_networks().contained_for_index(7),
        vec![peer_rider]
    );
    assert_eq!(peer.cave_networks().index_of(peer_cave), Some(7));
    assert!(game.load_map(map.to_str().unwrap()));
    let reloaded_owner = admit_rider_after_reload(&mut game);
    let replacement = make_cave(&mut game, reloaded_owner);
    assert!(
        game.cave_networks()
            .contained_for_index(7)
            .is_empty()
    );
    assert_eq!(
        game.cave_networks().cave_ids_for_index(7),
        vec![replacement]
    );
}

#[test]
fn unregistered_cave_preserves_its_index_across_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, host, _, players) = world(&map, false);
    let (mut peer, _, _, _) = world(&map, false);
    let create = |world: &mut GameLogic| {
        world
            .create_object_under_construction_for_player(
                "OwnedCave",
                players.rider,
                Vec3::new(50., 0., 50.),
                0.0,
            )
            .unwrap()
            .unwrap()
    };
    let cave = create(&mut game);
    let peer_cave = create(&mut peer);
    assert_eq!(cave, peer_cave);
    assert_eq!(game.host_object(cave).unwrap().transit.passengers.cave_index, 7);
    assert!(game.host_object(cave).unwrap().status.under_construction);
    assert!(game.host_object(cave).unwrap().transit.passengers.cave_needs_build_complete);
    assert_eq!(game.cave_networks().index_of(cave), None);
    let builder = SnapshotBuilder::new();
    let snapshot = clone_bincode_snapshot(&builder.create_world_snapshot(&game).unwrap());
    let direct_source = clone_bincode_snapshot(&snapshot);
    let bytes = direct_source.to_bytes().unwrap();
    let direct = WorldSnapshot::from_bytes(&bytes).unwrap();
    let (mut restored, _, _, _) = world(&map, false);
    builder
        .restore_from_snapshot(&direct, &mut restored)
        .unwrap();
    assert_eq!(restored.host_object(cave).unwrap().transit.passengers.cave_index, 7);
    assert!(
        restored
            .host_object(cave)
            .unwrap()
            .transit.passengers.cave_needs_build_complete
    );
    assert!(
        restored
            .host_object(cave)
            .unwrap()
            .status
            .under_construction
    );
    assert_eq!(restored.cave_networks().index_of(cave), None);
    assert_eq!(peer.host_object(peer_cave).unwrap().transit.passengers.cave_index, 7);
    assert_eq!(peer.cave_networks().index_of(peer_cave), None);

    let mut wrong_owner = clone_bincode_snapshot(&snapshot);
    wrong_owner.objects.get_mut(&host).unwrap().modules.cave_contain = Some(
        generals_sim::cave::CaveContainSnapshot {
            needs_build_complete: true,
            cave_index: 7,
        },
    );
    let (mut rejecting, rejecting_host, _, _) = world(&map, false);
    rejecting
        .host_object_mut(rejecting_host)
        .unwrap()
        .active_body_ledger.health
        .current = 321.0;
    assert!(
        builder
            .restore_from_snapshot(&wrong_owner, &mut rejecting)
            .is_err()
    );
    assert_eq!(
        rejecting
            .host_object(rejecting_host)
            .unwrap()
            .active_body_ledger.health
            .current,
        321.0
    );

    restored
        .notify_structure_construction_complete(cave)
        .unwrap();
    assert!(
        !restored
            .host_object(cave)
            .unwrap()
            .transit.passengers.cave_needs_build_complete
    );
    assert_eq!(restored.cave_networks().index_of(cave), Some(7));
    assert!(restored.try_set_cave_index(cave, 9));
    assert_eq!(restored.cave_networks().index_of(cave), Some(9));
    let switched = clone_bincode_snapshot(&builder.create_world_snapshot(&restored).unwrap());
    let (mut reloaded, _, _, _) = world(&map, false);
    builder
        .restore_from_snapshot(&switched, &mut reloaded)
        .unwrap();
    assert_eq!(reloaded.host_object(cave).unwrap().transit.passengers.cave_index, 9);
    assert!(
        !reloaded
            .host_object(cave)
            .unwrap()
            .transit.passengers.cave_needs_build_complete
    );
    assert_eq!(reloaded.cave_networks().index_of(cave), Some(9));
    let mut conflicting = clone_bincode_snapshot(&switched);
    let state = conflicting
        .objects
        .get_mut(&cave)
        .unwrap()
        .modules
        .cave_contain
        .as_mut()
        .expect("cave module must retain its state");
    state.cave_index = 8;
    assert!(
        builder
            .restore_from_snapshot(&conflicting, &mut rejecting)
            .is_err()
    );
    assert_eq!(
        rejecting
            .host_object(rejecting_host)
            .unwrap()
            .active_body_ledger.health
            .current,
        321.0
    );
}

#[test]
fn connected_caves_transfer_and_restore_exact_player_team_across_save() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let setup = |world: &mut GameLogic| {
        let a = world
            .create_object_for_player("OwnedCave", players.host, Vec3::new(50., 0., 50.))
            .unwrap();
        let b = world
            .create_object_for_player("OwnedCave", players.host, Vec3::new(70., 0., 50.))
            .unwrap();
        for cave in [a, b] {
            world
                .host_object_mut(cave)
                .unwrap()
                .install_cave_contain(7, 10);
            world
                .cave_networks_mut()
                .register_cave(cave, 7);
        }
        (a, b)
    };
    let (a, b) = setup(&mut game);
    let (peer_a, peer_b) = setup(&mut peer);
    assert_eq!((a, b, rider), (peer_a, peer_b, peer_rider));
    let original = game.host_object(a).unwrap().team_instance_identity();
    let rider_team = game.host_object(rider).unwrap().team_instance_identity();
    assert_ne!(original, rider_team);
    assert!(
        game.unit_command_set_ai_state(rider, AIState::Entering)
            .unwrap()
    );
    game.host_object_mut(rider).unwrap().targeting.target = Some(a);
    game.try_physics_collide(rider, a, 1.0).unwrap();
    for cave in [a, b] {
        assert_eq!(
            game.host_object(cave).unwrap().team_instance_identity(),
            rider_team
        );
        assert_eq!(
            game.host_object(cave)
                .unwrap()
                .work.building_data
                .as_ref()
                .unwrap()
                .original_team_instance_id,
            original,
            "captured cave must retain its original Team"
        );
        assert_eq!(game.host_object(cave).unwrap().owner_player_id, Some(players.rider));
        assert_eq!(
            peer.host_object(cave).unwrap().team_instance_identity(),
            original
        );
    }
    let builder = SnapshotBuilder::new();
    let snapshot = clone_bincode_snapshot(&builder.create_world_snapshot(&game).unwrap());
    let (mut restored, _, _, _) = world(&map, false);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert!(
        CommandExecutor::new(&mut game, players.rider)
            .execute_command(GameCommand {
                command_type: CommandType::Exit,
                player_id: players.rider,
                command_id: 42,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![b],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap() == CommandResult::Success);
    complete_ordered_exit(&mut game, rider, a, b);
    assert!(restored.exit_cave_unit(rider, b));
    for cave in [a, b] {
        assert_eq!(
            game.host_object(cave).unwrap().team_instance_identity(),
            original
        );
        assert_eq!(
            restored.host_object(cave).unwrap().team_instance_identity(),
            original
        );
        assert_eq!(game.host_object(cave).unwrap().owner_player_id, Some(players.host));
        assert_eq!(restored.host_object(cave).unwrap().owner_player_id, Some(players.host));
    }
}

#[test]
fn connected_caves_restore_the_exiting_entrances_original_team() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, _, players) = world(&map, false);
    let a = game
        .create_object_for_player("OwnedCave", players.host, Vec3::new(50., 0., 50.))
        .unwrap();
    let b = game
        .create_object_for_player("OwnedCave", players.rider, Vec3::new(70., 0., 50.))
        .unwrap();
    for cave in [a, b] {
        game.host_object_mut(cave)
            .unwrap()
            .install_cave_contain(7, 10);
        game.cave_networks_mut()
            .register_cave(cave, 7);
    }
    let rider = game
        .create_object_for_player("OwnedGarrisonRider", players.host, Vec3::new(50., 0., 50.))
        .unwrap();
    let rider_team = game.host_object(rider).unwrap().team_instance_identity();
    let exit_original = game.host_object(b).unwrap().team_instance_identity();
    assert_ne!(rider_team, exit_original);
    assert!(
        game.unit_command_set_ai_state(rider, AIState::Entering)
            .unwrap()
    );
    game.host_object_mut(rider).unwrap().targeting.target = Some(a);
    game.try_physics_collide(rider, a, 1.0).unwrap();
    assert_eq!(
        game.host_object(a).unwrap().team_instance_identity(),
        rider_team
    );
    assert_eq!(
        game.host_object(b).unwrap().team_instance_identity(),
        rider_team
    );
    assert!(game.exit_cave_unit(rider, b));
    for cave in [a, b] {
        let object = game.host_object(cave).unwrap();
        assert_eq!(object.team_instance_identity(), exit_original);
        assert_eq!(object.owner_player_id, Some(players.rider));
        assert_eq!(
            object
                .work.building_data
                .as_ref()
                .unwrap()
                .original_team_instance_id,
            None
        );
    }
}

#[test]
fn connected_caves_read_the_receiving_worlds_shared_inventory() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let setup = |world: &mut GameLogic| {
        let a = world
            .create_object_for_player("OwnedCave", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let b = world
            .create_object_for_player("OwnedCave", players.rider, Vec3::new(70., 0., 50.))
            .unwrap();
        for cave in [a, b] {
            world
                .host_object_mut(cave)
                .unwrap()
                .install_cave_contain(7, 10);
            world
                .cave_networks_mut()
                .register_cave(cave, 7);
        }
        (a, b)
    };
    let (a, b) = setup(&mut game);
    let (peer_a, peer_b) = setup(&mut peer);
    assert_eq!((a, b, rider), (peer_a, peer_b, peer_rider));
    assert!(
        game.unit_command_set_ai_state(rider, AIState::Entering)
            .unwrap()
    );
    game.host_object_mut(rider).unwrap().targeting.target = Some(a);
    game.try_physics_collide(rider, a, 1.0).unwrap();
    assert!(game.cave_networks().is_in_network(7, rider));
    assert_eq!(game.host_object(rider).unwrap().ai_state(), AIState::Docked);
    assert!(game.host_object(rider).unwrap().status.disabled_held);
    assert_eq!(game.host_authoritative_contained_units(a), vec![rider]);
    assert_eq!(game.host_authoritative_contained_units(b), vec![rider]);
    assert_eq!(game.host_authoritative_occupant_count(a), Some(1));
    assert_eq!(game.host_authoritative_occupant_count(b), Some(1));
    assert!(peer.host_authoritative_contained_units(peer_b).is_empty());
    assert_eq!(peer.host_authoritative_occupant_count(peer_a), Some(0));
    let aircraft = game
        .create_object_for_player("TunnelAircraft", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    assert!(
        game.unit_command_set_ai_state(aircraft, AIState::Entering)
            .unwrap()
    );
    game.host_object_mut(aircraft).unwrap().targeting.target = Some(a);
    game.try_physics_collide(aircraft, a, 1.0).unwrap();
    assert_eq!(game.host_object(aircraft).unwrap().transit.contained_by, None);
    let builder = SnapshotBuilder::new();
    let snapshot = clone_bincode_snapshot(&builder.create_world_snapshot(&game).unwrap());
    let (mut restored, _, _, _) = world(&map, false);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        restored.host_authoritative_contained_units(b),
        vec![rider],
        "restored object index {}, tracker index {:?}, pool contains rider {}",
        restored.host_object(b).unwrap().transit.passengers.cave_index,
        restored.cave_networks().index_of(b),
        restored.cave_networks().is_in_network(7, rider),
    );
    assert!(restored.host_object(rider).unwrap().status.disabled_held);
    assert!(peer.host_authoritative_contained_units(peer_b).is_empty());
    assert!(game.exit_cave_unit(rider, b));
    assert!(!game.host_object(rider).unwrap().status.disabled_held);
    assert!(game.host_authoritative_contained_units(a).is_empty());
}
