use super::*;

#[test]
fn authored_tunnel_capacity_is_session_owned_and_retained_by_restore() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut one, _, rider, players) = world_with_tunnel_capacity(&map, false, Some(1));
    let (mut two, _, other_rider, _) = world_with_tunnel_capacity(&map, false, Some(2));
    let setup = |world: &mut GameLogic| {
        let tunnel = world
            .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        world
            .host_object_mut(tunnel)
            .unwrap()
            .install_tunnel_network(10);
        let cave = world
            .create_object_for_player("OwnedCave", players.rider, Vec3::new(70., 0., 50.))
            .unwrap();
        world
            .host_object_mut(cave)
            .unwrap()
            .install_cave_contain(7, 10);
        world
            .cave_networks_mut()
            .register_cave(cave, 7);
        (tunnel, cave)
    };
    let (tunnel, cave) = setup(&mut one);
    let (other_tunnel, other_cave) = setup(&mut two);
    assert_eq!(
        (tunnel, cave, rider),
        (other_tunnel, other_cave, other_rider)
    );
    let key = one.host_object(tunnel).unwrap().tunnel_system_key();
    let cave_rider = one
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(70., 0., 50.))
        .unwrap();
    let other_cave_rider = two
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(70., 0., 50.))
        .unwrap();
    assert_eq!(cave_rider, other_cave_rider);
    assert!(
        one.tunnel_network_mut()
            .record_enter(key, rider, tunnel)
    );
    assert!(
        two.tunnel_network_mut()
            .record_enter(key, other_rider, other_tunnel)
    );
    assert_eq!(
        one.normal_enter_available_capacity_for(rider, tunnel),
        Some(0)
    );
    assert_eq!(
        two.normal_enter_available_capacity_for(other_rider, other_tunnel),
        Some(1)
    );
    assert!(
        one.cave_networks_mut()
            .record_enter(7, cave_rider, cave, Team::USA)
            .0
    );
    assert!(
        two.cave_networks_mut()
            .record_enter(7, other_cave_rider, other_cave, Team::USA)
            .0
    );
    assert_eq!(
        one.normal_enter_available_capacity_for(cave_rider, cave),
        Some(0)
    );
    assert_eq!(
        two.normal_enter_available_capacity_for(other_cave_rider, other_cave),
        Some(1)
    );
    // Session-level generic capacity queries must also use the shared pools,
    // including requests for more than one remaining slot.
    assert!(!one.unit_has_capacity_for(tunnel, 1));
    assert!(!one.unit_has_capacity_for(cave, 1));
    assert!(two.unit_has_capacity_for(other_tunnel, 1));
    assert!(two.unit_has_capacity_for(other_cave, 1));
    assert!(!two.unit_has_capacity_for(other_tunnel, 2));
    assert!(!two.unit_has_capacity_for(other_cave, 2));
    // Restore mutable tracker state from a snapshot into a world with its own rules.
    let source_caves = generals_save::codec::decode_exact(
        &generals_save::codec::encode(one.cave_networks()).unwrap(),
    )
    .unwrap();
    let source_tunnels = generals_save::codec::decode_exact(
        &generals_save::codec::encode(one.tunnel_network_registry()).unwrap(),
    )
    .unwrap();
    two.restore_cave_system(source_caves).unwrap();
    two.restore_tunnel_network(source_tunnels);
    assert_eq!(
        two.normal_enter_available_capacity_for(other_rider, other_tunnel),
        Some(1)
    );
    assert_eq!(
        two.normal_enter_available_capacity_for(other_cave_rider, other_cave),
        Some(1)
    );
    one.reset();
    assert_eq!(
        two.normal_enter_available_capacity_for(other_rider, other_tunnel),
        Some(1)
    );
    let (mut larger, _, large_rider, _) = world_with_tunnel_capacity(&map, false, Some(12));
    let (large_tunnel, large_cave) = setup(&mut larger);
    for _ in 0..11 {
        for entrance in [large_tunnel, large_cave] {
            let id = larger
                .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 50.))
                .unwrap();
            assert!(
                larger
                    .unit_command_set_ai_state(id, AIState::Entering)
                    .unwrap()
            );
            larger.host_object_mut(id).unwrap().targeting.target = Some(entrance);
            larger.try_physics_collide(id, entrance, 1.0).unwrap();
            assert_eq!(larger.host_object(id).unwrap().transit.contained_by, Some(entrance));
        }
    }
    assert!(larger.unit_has_capacity_for(large_tunnel, 1));
    assert!(larger.unit_has_capacity_for(large_cave, 1));
    assert!(!larger.unit_has_capacity_for(large_tunnel, 2));
    assert!(!larger.unit_has_capacity_for(large_cave, 2));
    assert_eq!(
        larger.normal_enter_available_capacity_for(large_rider, large_tunnel),
        Some(1)
    );
    assert_eq!(
        larger.normal_enter_available_capacity_for(large_rider, large_cave),
        Some(1)
    );
    let (mut zero, _, zero_rider, _) = world_with_tunnel_capacity(&map, false, Some(0));
    let (zero_tunnel, zero_cave) = setup(&mut zero);
    assert_eq!(
        zero.normal_enter_available_capacity_for(zero_rider, zero_tunnel),
        Some(0)
    );
    assert_eq!(
        zero.normal_enter_available_capacity_for(zero_rider, zero_cave),
        Some(0)
    );
}

#[test]
fn tunnel_capacity_obeys_ordered_map_overrides_and_restores_baseline() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    std::fs::write(
        root.path().join("Map.ini"),
        "GameData\n MaxTunnelCapacity = 4\nEnd\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("Solo.ini"),
        "GameData\n MaxTunnelCapacity = 1\nEnd\n",
    )
    .unwrap();
    let (mut game, _, rider, players) = world_with_tunnel_capacity(&map, false, Some(9));
    let tunnel = game
        .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    game.host_object_mut(tunnel)
        .unwrap()
        .install_tunnel_network(10);
    let key = game.host_object(tunnel).unwrap().tunnel_system_key();
    assert!(
        game.tunnel_network_mut()
            .record_enter(key, rider, tunnel)
    );
    assert_eq!(
        game.normal_enter_available_capacity_for(rider, tunnel),
        Some(0)
    );
    std::fs::remove_file(root.path().join("Map.ini")).unwrap();
    std::fs::remove_file(root.path().join("Solo.ini")).unwrap();
    game.reset();
    assert!(game.load_map(map.to_str().unwrap()));
    let reloaded_owner = admit_rider_after_reload(&mut game);
    let tunnel = game
        .create_object_for_player("OwnedTunnel", reloaded_owner, Vec3::new(50., 0., 50.))
        .unwrap();
    game.host_object_mut(tunnel)
        .unwrap()
        .install_tunnel_network(10);
    let rider = game
        .create_object_for_player("OwnedGarrisonRider", reloaded_owner, Vec3::new(50., 0., 50.))
        .unwrap();
    let key = game.host_object(tunnel).unwrap().tunnel_system_key();
    for i in 0..8 {
        assert!(
            game.tunnel_network_mut()
                .record_enter(key, ObjectId(20_000 + i), tunnel)
        );
    }
    assert_eq!(
        game.normal_enter_available_capacity_for(rider, tunnel),
        Some(1)
    );
    assert!(
        game.tunnel_network_mut()
            .record_enter(key, rider, tunnel)
    );
    assert_eq!(
        game.normal_enter_available_capacity_for(rider, tunnel),
        Some(0)
    );
}

#[test]
fn tunnel_capacity_uses_receiving_rules_after_world_snapshot_restore() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut source, _, rider, players) = world_with_tunnel_capacity(&map, false, Some(1));
    let tunnel = source
        .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    source
        .host_object_mut(tunnel)
        .unwrap()
        .install_tunnel_network(10);
    assert!(
        source
            .unit_command_set_ai_state(rider, AIState::Entering)
            .unwrap()
    );
    source.host_object_mut(rider).unwrap().targeting.target = Some(tunnel);
    source.try_physics_collide(rider, tunnel, 1.0).unwrap();
    assert_eq!(
        source.host_object(rider).unwrap().transit.contained_by,
        Some(tunnel)
    );
    assert_eq!(
        source.normal_enter_available_capacity_for(rider, tunnel),
        Some(0)
    );
    let builder = SnapshotBuilder::new();
    let snapshot = clone_bincode_snapshot(&builder.create_world_snapshot(&source).unwrap());
    let (mut destination, _, _, _) = world_with_tunnel_capacity(&map, false, Some(2));
    builder
        .restore_from_snapshot(&snapshot, &mut destination)
        .unwrap();
    assert_eq!(
        destination.normal_enter_available_capacity_for(rider, tunnel),
        Some(1)
    );
    assert_eq!(
        source.normal_enter_available_capacity_for(rider, tunnel),
        Some(0)
    );
}

#[test]
fn full_shared_tunnel_rejects_docking_before_touching_local_roster() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world_with_tunnel_capacity(&map, false, Some(1));
    let tunnel = game
        .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    game.host_object_mut(tunnel)
        .unwrap()
        .install_tunnel_network(10);
    let key = game.host_object(tunnel).unwrap().tunnel_system_key();
    assert!(
        game.tunnel_network_mut()
            .record_enter(key, ObjectId(99_999), tunnel)
    );
    // Simulate a stale entrance-local mirror. The authoritative tracker does
    // not contain this rider and has no room; a rejected arrival must not
    // start a local add/remove transaction or its callbacks.
    game.host_object_mut(tunnel)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .garrisoned_units
        .push(rider);
    assert!(
        game.unit_command_set_ai_state(rider, AIState::Docking)
            .unwrap()
    );
    game.host_object_mut(rider).unwrap().targeting.target = Some(tunnel);
    game.update_with_dt(1.0 / 30.0);
    assert_eq!(game.host_object(rider).unwrap().transit.contained_by, None);
    assert!(
        game.host_object(tunnel)
            .unwrap()
            .contained_units()
            .contains(&rider)
    );
    assert_eq!(
        game.tunnel_network_registry().contained_for_player(key),
        vec![ObjectId(99_999)]
    );
}

#[test]
fn full_shared_cave_rejects_docking_before_touching_local_roster() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world_with_tunnel_capacity(&map, false, Some(1));
    let cave = game
        .create_object_for_player("OwnedCave", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    game.host_object_mut(cave)
        .unwrap()
        .install_cave_contain(7, 10);
    game.cave_networks_mut()
        .register_cave(cave, 7);
    assert!(
        game.cave_networks_mut()
            .record_enter(7, ObjectId(99_999), cave, Team::USA)
            .0
    );
    game.host_object_mut(cave)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .garrisoned_units
        .push(rider);
    assert!(
        game.unit_command_set_ai_state(rider, AIState::Docking)
            .unwrap()
    );
    game.host_object_mut(rider).unwrap().targeting.target = Some(cave);
    game.update_with_dt(1.0 / 30.0);
    assert_eq!(game.host_object(rider).unwrap().transit.contained_by, None);
    assert!(
        game.host_object(cave)
            .unwrap()
            .contained_units()
            .contains(&rider)
    );
    assert_eq!(
        game.cave_networks().contained_for_index(7),
        vec![ObjectId(99_999)]
    );
}

#[test]
fn presentation_uses_receiving_shared_cave_and_tunnel_inventories() {
    use generals_main::presentation_frame::PresentationFrame;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut first, ordinary_garrison, cave_rider, players) =
        world_with_tunnel_capacity(&map, false, Some(2));
    let (mut peer, _, peer_cave_rider, _) = world_with_tunnel_capacity(&map, false, Some(4));
    let setup = |game: &mut GameLogic| {
        let ca = game
            .create_object_for_player("OwnedCave", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let cb = game
            .create_object_for_player("OwnedCave", players.rider, Vec3::new(70., 0., 50.))
            .unwrap();
        for cave in [ca, cb] {
            game.host_object_mut(cave)
                .unwrap()
                .install_cave_contain(7, 10);
            game.cave_networks_mut()
                .register_cave(cave, 7);
        }
        let ta = game
            .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(50., 0., 70.))
            .unwrap();
        let tb = game
            .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(70., 0., 70.))
            .unwrap();
        for tunnel in [ta, tb] {
            game.host_object_mut(tunnel)
                .unwrap()
                .install_tunnel_network(10);
        }
        let tunnel_rider = game
            .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 70.))
            .unwrap();
        (ca, cb, ta, tb, tunnel_rider)
    };
    let (ca, cb, ta, tb, tunnel_rider) = setup(&mut first);
    assert_eq!((ca, cb, ta, tb, tunnel_rider), setup(&mut peer));
    assert_eq!(cave_rider, peer_cave_rider);
    for (rider, entrance) in [(cave_rider, ca), (tunnel_rider, ta)] {
        assert!(
            first
                .unit_command_set_ai_state(rider, AIState::Entering)
                .unwrap()
        );
        first.host_object_mut(rider).unwrap().targeting.target = Some(entrance);
        first.try_physics_collide(rider, entrance, 1.0).unwrap();
        assert_eq!(
            first.host_object(rider).unwrap().transit.contained_by,
            Some(entrance)
        );
    }
    let check = |frame: &PresentationFrame,
                 expected_cave: Vec<ObjectId>,
                 expected_tunnel: Vec<ObjectId>,
                 cap| {
        for (id, expected) in [
            (ca, expected_cave),
            (cb, vec![cave_rider]),
            (ta, expected_tunnel),
            (tb, vec![tunnel_rider]),
        ] {
            let object = frame.objects.iter().find(|object| object.id == id).unwrap();
            assert_eq!(object.occupants.garrisoned_units, expected, "object {:?}", id);
            assert_eq!(object.occupants.occupant_count, expected.len() as u16);
            assert_eq!(object.occupants.max_garrison, cap);
            if id == ta || id == tb {
                assert_eq!(
                    frame.normal_enter_available_capacity_for_local(object),
                    Some(cap - expected.len()),
                    "object {id:?}"
                );
            }
        }
    };
    let direct = PresentationFrame::try_build_from_logic(&mut first, players.rider).unwrap();
    check(&direct, vec![cave_rider], vec![tunnel_rider], 2);
    let victory_frame = PresentationFrame::try_publish(&mut first, players.rider, None, true).unwrap();
    check(&victory_frame, vec![cave_rider], vec![tunnel_rider], 2);
    let peer_frame = PresentationFrame::try_build_from_logic(&mut peer, players.rider).unwrap();
    for id in [ca, cb, ta, tb] {
        let object = peer_frame
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap();
        assert!(object.occupants.garrisoned_units.is_empty());
        assert_eq!(object.occupants.occupant_count, 0);
        assert_eq!(object.occupants.max_garrison, 4);
        if id == ta || id == tb {
            assert_eq!(
                peer_frame.normal_enter_available_capacity_for_local(object),
                Some(4)
            );
        }
    }

    // Publish from the perspective of a player outside the garrison.
    first.add_player(Player::new(players.other, Team::GLA, "Observer", true).with_script_identity("Observer"));
    let ordinary_rider = first
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    assert!(
        first
            .host_object_mut(ordinary_garrison)
            .unwrap()
            .add_occupant(ordinary_rider)
    );
    for id in [cb, tb, ordinary_garrison] {
        first
            .host_object_mut(id)
            .unwrap()
            .work.building_data
            .as_mut()
            .unwrap()
            .hide_garrisoned_state = true;
    }
    for id in [cave_rider, tunnel_rider, ordinary_rider] {
        first.host_object_mut(id).unwrap().status.detected = false;
    }
    let direct_hidden = PresentationFrame::try_build_from_logic(&mut first, players.other).unwrap();
    let victory_hidden = PresentationFrame::try_publish(&mut first, players.other, None, true).unwrap();
    for (name, frame) in [("direct", &direct_hidden), ("victory", &victory_hidden)] {
        for id in [cb, tb, ordinary_garrison] {
            let object = frame.objects.iter().find(|object| object.id == id).unwrap();
            assert!(
                object.occupants.garrisoned_units.is_empty(),
                "{name} object {id:?}: {:?}",
                object.occupants.garrisoned_units
            );
            assert_eq!(object.occupants.occupant_count, 0, "{name} object {id:?}");
            if id == cb || id == tb {
                assert_eq!(
                    frame.normal_enter_available_capacity_for_local(object),
                    None,
                    "{name} hidden occupied object {id:?}"
                );
            }
        }
    }
    for id in [cave_rider, tunnel_rider, ordinary_rider] {
        first.host_object_mut(id).unwrap().status.detected = true;
    }
    let direct_revealed = PresentationFrame::try_build_from_logic(&mut first, players.other).unwrap();
    let victory_revealed = PresentationFrame::try_publish(&mut first, players.other, None, true).unwrap();
    for frame in [&direct_revealed, &victory_revealed] {
        for (id, expected) in [
            (cb, cave_rider),
            (tb, tunnel_rider),
            (ordinary_garrison, ordinary_rider),
        ] {
            let object = frame.objects.iter().find(|object| object.id == id).unwrap();
            assert_eq!(object.occupants.garrisoned_units, vec![expected]);
            assert_eq!(object.occupants.occupant_count, 1);
        }
    }
    // Once the shared pool is full, both entrances must reject a new Enter.
    let second_rider = first
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 70.))
        .unwrap();
    assert_eq!(
        CommandExecutor::new(&mut first, players.rider)
            .execute_command(GameCommand {
                command_type: CommandType::Enter { target_id: ta },
                player_id: players.rider,
                command_id: 96,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![second_rider],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap(),
        CommandResult::Success,
    );
    first.try_physics_collide(second_rider, ta, 1.0).unwrap();
    assert_eq!(
        first.host_object(second_rider).unwrap().transit.contained_by,
        Some(ta)
    );
    let full_direct = PresentationFrame::try_build_from_logic(&mut first, players.rider).unwrap();
    let full_victory = PresentationFrame::try_publish(&mut first, players.rider, None, true).unwrap();
    for frame in [&full_direct, &full_victory] {
        for id in [ta, tb] {
            let object = frame.objects.iter().find(|object| object.id == id).unwrap();
            assert_eq!(
                frame.normal_enter_available_capacity_for_local(object),
                Some(0),
                "full object {id:?}"
            );
            assert!(!frame.normal_enter_target_available_for_local(object));
        }
    }
}

#[test]
fn presentation_keeps_shared_inventory_above_thirty_two_items() {
    use generals_main::presentation_frame::PresentationFrame;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, _, players) = world_with_tunnel_capacity(&map, false, Some(40));
    let tunnel = game
        .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    game.host_object_mut(tunnel)
        .unwrap()
        .install_tunnel_network(10);
    let key = game.host_object(tunnel).unwrap().tunnel_system_key();
    let mut riders = Vec::new();
    for _ in 0..33 {
        let id = game
            .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        assert!(
            game.tunnel_network_mut()
                .record_enter(key, id, tunnel)
        );
        riders.push(id);
    }
    let direct = PresentationFrame::try_build_from_logic(&mut game, players.rider).unwrap();
    let victory_frame = PresentationFrame::try_publish(&mut game, players.rider, None, true).unwrap();
    for frame in [&direct, &victory_frame] {
        let object = frame
            .objects
            .iter()
            .find(|object| object.id == tunnel)
            .unwrap();
        assert_eq!(object.occupants.garrisoned_units, riders);
        assert_eq!(object.occupants.occupant_count, 33);
        assert_eq!(object.occupants.max_garrison, 40);
    }
}

#[test]
fn full_shared_pools_do_not_readmit_a_contained_passenger_at_another_entrance() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    for (cave, capacity) in [(false, 1), (true, 1), (false, 2), (true, 2)] {
        let (mut game, _, rider, players) = world_with_tunnel_capacity(&map, false, Some(capacity));
        let template = if cave { "OwnedCave" } else { "OwnedTunnel" };
        let a = game
            .create_object_for_player(template, players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let b = game
            .create_object_for_player(template, players.rider, Vec3::new(70., 0., 50.))
            .unwrap();
        for entrance in [a, b] {
            if cave {
                game.host_object_mut(entrance)
                    .unwrap()
                    .install_cave_contain(7, 10);
                game.cave_networks_mut()
                    .register_cave(entrance, 7);
            } else {
                game.host_object_mut(entrance)
                    .unwrap()
                    .install_tunnel_network(10);
            }
        }
        assert!(
            game.unit_command_set_ai_state(rider, AIState::Entering)
                .unwrap()
        );
        game.host_object_mut(rider).unwrap().targeting.target = Some(a);
        game.try_physics_collide(rider, a, 1.0).unwrap();
        assert_eq!(game.host_object(rider).unwrap().transit.contained_by, Some(a));
        assert!(
            game.unit_command_set_ai_state(rider, AIState::Docking)
                .unwrap()
        );
        game.host_object_mut(rider).unwrap().targeting.target = Some(b);
        game.update_with_dt(1.0 / 30.0);
        assert_eq!(
            game.host_object(rider).unwrap().transit.contained_by,
            Some(a),
            "cave={cave} capacity={capacity}"
        );
        assert!(
            !game
                .host_object(b)
                .unwrap()
                .contained_units()
                .contains(&rider),
            "cave={cave} capacity={capacity}"
        );
        assert_eq!(game.host_authoritative_contained_units(b), vec![rider]);
        assert_eq!(
            CommandExecutor::new(&mut game, players.rider)
                .execute_command(GameCommand {
                    command_type: CommandType::Exit,
                    player_id: players.rider,
                    command_id: 91,
                    timestamp: std::time::UNIX_EPOCH,
                    selected_units: vec![b],
                    modifier_keys: ModifierKeys::default(),
                })
                .unwrap(),
            CommandResult::Success,
            "cave={cave} capacity={capacity}"
        );
        complete_ordered_exit(&mut game, rider, a, b);
        assert!(game.host_authoritative_contained_units(b).is_empty());
    }
}

#[test]
fn cave_and_tunnel_entry_eligibility_matches_shared_tracker() {
    use generals_main::presentation_frame::PresentationFrame;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, owner_rider, players) = world_with_tunnel_capacity(&map, false, Some(2));
    let ally = game
        .create_object_for_player("OwnedGarrisonRider", players.host, Vec3::new(50., 0., 50.))
        .unwrap();
    let cave = game
        .create_object_for_player("RestrictedCave", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    let tunnel = game
        .create_object_for_player("RestrictedTunnel", players.rider, Vec3::new(60., 0., 50.))
        .unwrap();
    let faction_cave = game
        .create_object_for_player("FactionCave", players.rider, Vec3::new(70., 0., 50.))
        .unwrap();
    let faction_tunnel = game
        .create_object_for_player("FactionTunnel", players.rider, Vec3::new(80., 0., 50.))
        .unwrap();
    for (id, index) in [(cave, 8), (faction_cave, 9)] {
        game.host_object_mut(id)
            .unwrap()
            .install_cave_contain(index, 10);
        game.cave_networks_mut()
            .register_cave(id, index);
    }
    for id in [tunnel, faction_tunnel] {
        game.host_object_mut(id)
            .unwrap()
            .install_tunnel_network(10);
    }
    game.add_player(Player::new(players.other, Team::GLA, "Enemy", false).with_script_identity("Enemy"));
    let enemy = game
        .create_object_for_player("OwnedGarrisonRider", players.other, Vec3::new(50., 0., 50.))
        .unwrap();
    let direct = PresentationFrame::try_build_from_logic(&mut game, players.host).unwrap();
    let victory_frame = PresentationFrame::try_publish(&mut game, players.host, None, true).unwrap();
    for frame in [&direct, &victory_frame] {
        for id in [cave, tunnel] {
            let target = frame.objects.iter().find(|o| o.id == id).unwrap();
            assert_eq!(
                frame.normal_enter_available_capacity_for_local(target),
                Some(2),
                "target={id:?}"
            );
            assert!(target.normal_enter_forbids_aircraft());
        }
        for id in [faction_cave, faction_tunnel] {
            let target = frame.objects.iter().find(|o| o.id == id).unwrap();
            assert_eq!(
                frame.normal_enter_available_capacity_for_local(target),
                None,
                "target={id:?}"
            );
        }
    }
    let owner_direct = PresentationFrame::try_build_from_logic(&mut game, players.rider).unwrap();
    let owner_victory = PresentationFrame::try_publish(&mut game, players.rider, None, true).unwrap();
    for frame in [&owner_direct, &owner_victory] {
        for id in [cave, tunnel, faction_cave, faction_tunnel] {
            let target = frame.objects.iter().find(|o| o.id == id).unwrap();
            assert_eq!(
                frame.normal_enter_available_capacity_for_local(target),
                Some(2),
                "owner target={id:?}"
            );
        }
    }
    let enemy_direct = PresentationFrame::try_build_from_logic(&mut game, players.other).unwrap();
    let enemy_victory = PresentationFrame::try_publish(&mut game, players.other, None, true).unwrap();
    for frame in [&enemy_direct, &enemy_victory] {
        for id in [cave, tunnel] {
            let target = frame.objects.iter().find(|o| o.id == id).unwrap();
            assert_eq!(
                frame.normal_enter_available_capacity_for_local(target),
                Some(2),
                "enemy target={id:?}"
            );
        }
        for id in [faction_cave, faction_tunnel] {
            let target = frame.objects.iter().find(|o| o.id == id).unwrap();
            assert_eq!(
                frame.normal_enter_available_capacity_for_local(target),
                None,
                "enemy faction target={id:?}"
            );
        }
    }
    for id in [cave, tunnel] {
        assert!(
            game.can_unit_enter_normal_target(enemy, id),
            "enemy target={id:?}"
        );
    }
    for id in [faction_cave, faction_tunnel] {
        assert!(!game.can_unit_enter_normal_target(enemy, id));
    }
    for id in [cave, tunnel] {
        assert!(
            game.can_unit_enter_normal_target(ally, id),
            "ally target={id:?}"
        );
        assert!(
            game.can_unit_enter_normal_target(owner_rider, id),
            "owner target={id:?}"
        );
    }
    for id in [faction_cave, faction_tunnel] {
        assert!(
            !game.can_unit_enter_normal_target(ally, id),
            "faction target={id:?}"
        );
    }
    let aircraft = game
        .create_object_for_player("TunnelAircraft", players.host, Vec3::new(50., 0., 50.))
        .unwrap();
    for id in [cave, tunnel] {
        assert!(!game.can_unit_enter_normal_target(aircraft, id));
    }
    assert!(
        CommandExecutor::new(&mut game, players.host)
            .execute_command(GameCommand {
                command_type: CommandType::Enter { target_id: tunnel },
                player_id: players.host,
                command_id: 97,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![ally],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap() == CommandResult::Success);
    game.try_physics_collide(ally, tunnel, 1.0).unwrap();
    assert_eq!(game.host_object(ally).unwrap().transit.contained_by, Some(tunnel));
    let extra = game
        .create_object_for_player("OwnedGarrisonRider", players.host, Vec3::new(50., 0., 50.))
        .unwrap();
    assert!(!game.can_unit_enter_normal_target(extra, tunnel));
    let frame = PresentationFrame::try_build_from_logic(&mut game, players.host).unwrap();
    let target = frame.objects.iter().find(|o| o.id == tunnel).unwrap();
    assert_eq!(
        frame.normal_enter_available_capacity_for_local(target),
        None
    );
    assert!(game.can_unit_enter_normal_target(owner_rider, tunnel));
    let owner_frame = PresentationFrame::try_build_from_logic(&mut game, players.rider).unwrap();
    let owner_target = owner_frame.objects.iter().find(|o| o.id == tunnel).unwrap();
    assert_eq!(
        owner_frame.normal_enter_available_capacity_for_local(owner_target),
        Some(1)
    );
}

#[test]
fn hidden_garrison_entry_uses_true_stealth_and_nonstealth_counts() {
    use generals_main::presentation_frame::PresentationFrame;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, host, _, players) = world(&map, false);
    game.add_player(Player::new(players.other, Team::GLA, "Enemy", false).with_script_identity("Enemy"));
    let enemy = game
        .create_object_for_player("OwnedGarrisonRider", players.other, Vec3::new(50., 0., 50.))
        .unwrap();
    let stealth = game
        .create_object_for_player("StealthGarrisonRider", players.host, Vec3::new(50., 0., 50.))
        .unwrap();
    game.host_object_mut(stealth).unwrap().status.detected = false;
    game.host_object_mut(host)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .hide_garrisoned_state = true;
    assert!(game.host_object_mut(host).unwrap().add_occupant(stealth));
    assert!(game.can_unit_enter_normal_target(enemy, host));
    let check = |game: &mut GameLogic, expected: Option<usize>| {
        let direct = PresentationFrame::try_build_from_logic(game, players.other).unwrap();
        let victory_frame = PresentationFrame::try_publish(game, players.other, None, true).unwrap();
        for frame in [&direct, &victory_frame] {
            let target = frame.objects.iter().find(|o| o.id == host).unwrap();
            assert!(target.occupants.garrisoned_units.is_empty());
            assert_eq!(target.occupants.occupant_count, 0);
            assert_eq!(
                frame.normal_enter_available_capacity_for_local(target),
                expected
            );
            // Serialized diagnostic frames cannot carry the private runtime
            // authority fact; they must not invent an input decision.
            let encoded = generals_save::codec::encode(frame).unwrap();
            let decoded: PresentationFrame = generals_save::codec::decode_exact(&encoded).unwrap();
            let target = decoded.objects.iter().find(|o| o.id == host).unwrap();
            assert_eq!(
                decoded.normal_enter_available_capacity_for_local(target),
                None
            );
        }
    };
    check(&mut game, Some(usize::MAX));
    let ordinary = game
        .create_object_for_player("OwnedGarrisonRider", players.host, Vec3::new(50., 0., 50.))
        .unwrap();
    assert!(game.host_object_mut(host).unwrap().add_occupant(ordinary));
    assert!(!game.can_unit_enter_normal_target(enemy, host));
    check(&mut game, None);
}
