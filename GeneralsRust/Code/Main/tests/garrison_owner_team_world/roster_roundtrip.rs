use super::*;

fn saved_garrison_team(snapshot: &WorldSnapshot, object: ObjectId) -> Option<u32> {
    let generals_main::save_load::snapshot::ObjectTypeSnapshot::Building(building) =
        &snapshot.objects[&object].object_type
    else {
        panic!("expected saved garrison building");
    };
    building.original_garrison_team_id
}

#[test]
fn current_default_snapshot_roundtrips_and_restores() {
    let snapshot = WorldSnapshot::default();
    let decoded = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    assert!(decoded.objects.is_empty());
    let mut receiver = GameLogic::new();
    SnapshotBuilder::new()
        .restore_from_snapshot(&decoded, &mut receiver)
        .unwrap();
}

#[test]
fn garrison_entry_retains_occupant_when_receiving_controller_has_no_default_team() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, host, rider, players) = world(&map, false);
    let original_team = world.host_object(host).unwrap().team_instance_identity();

    // Exercise the public receiving-session continuation path to represent a
    // valid local Player whose default Team is absent, without exposing a
    // test-only mutator for Player's owned identity.
    let mut chunks = generals_main::save_load::snapshot::stamp_player_team_chunks(&world).unwrap();
    chunks
        .players
        .as_mut()
        .unwrap()
        .players
        .iter_mut()
        .find(|saved| saved.player_id == players.rider)
        .unwrap()
        .host_default_team_id = None;
    generals_main::save_load::snapshot::apply_pending_player_team_chunks(&mut world, &chunks)
        .unwrap();

    enter(&mut world, host, rider);
    assert_eq!(world.host_object(rider).unwrap().transit.contained_by, Some(host));
    assert_eq!(
        world.host_object(host).unwrap().team_instance_identity(),
        original_team,
        "C++ leaves the Garrison Team unchanged when the rider Player has no default Team"
    );
    assert_eq!(
        world
            .host_object(host)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .original_team_instance_id,
        original_team
    );
}

fn assert_bad_garrison_is_preflighted(
    snapshot: &WorldSnapshot,
    map: &std::path::Path,
    error_context: &str,
) {
    let (mut receiver, host, _, _) = world(map, false);
    let original_team = receiver.host_object(host).unwrap().team_instance_identity();
    assert!(
        SnapshotBuilder::new()
            .restore_from_snapshot(snapshot, &mut receiver)
            .is_err(),
        "{error_context} must be rejected"
    );
    assert_eq!(
        receiver.host_object(host).unwrap().team_instance_identity(),
        original_team,
        "invalid garrison data is rejected before outgoing objects are retired"
    );
}

#[test]
fn garrison_owner_switch_uses_each_receiving_default_team_and_restores_exact_team() {
    let root_a = tempfile::tempdir().unwrap();
    let root_b = tempfile::tempdir().unwrap();
    let map_a = map_file(root_a.path());
    let map_b = map_file(root_b.path());
    let (mut first, first_host, first_rider, _) = world(&map_a, false);
    let (mut peer, peer_host, peer_rider, _) = world(&map_b, true);
    assert_eq!((first_host, first_rider), (peer_host, peer_rider));

    let first_original_team = first
        .host_object(first_host)
        .unwrap()
        .team_instance_identity();
    let peer_original_team = peer
        .host_object(peer_host)
        .unwrap()
        .team_instance_identity();
    let first_rider_team = first
        .host_object(first_rider)
        .unwrap()
        .team_instance_identity();
    let peer_rider_team = peer
        .host_object(peer_rider)
        .unwrap()
        .team_instance_identity();
    assert_ne!(first_original_team, first_rider_team);
    assert_ne!(peer_original_team, peer_rider_team);

    enter(&mut first, first_host, first_rider);
    enter(&mut peer, peer_host, peer_rider);
    assert_eq!(
        first
            .host_object(first_host)
            .unwrap()
            .team_instance_identity(),
        first_rider_team,
        "GarrisonContain uses the first rider controller's receiving default Team"
    );
    assert_eq!(
        peer.host_object(peer_host)
            .unwrap()
            .team_instance_identity(),
        peer_rider_team,
        "the same ObjectIds resolve through the peer receiving factory"
    );

    let builder = SnapshotBuilder::new();
    let original_team_id = first
        .host_object(first_host)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .original_team_instance_id;
    first
        .host_object_mut(first_host)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .original_team_instance_id = Some(u32::MAX);
    assert!(
        builder.create_world_snapshot(&first).is_err(),
        "saving rejects an original Team ID absent from the receiving TeamFactory"
    );
    first
        .host_object_mut(first_host)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .original_team_instance_id = original_team_id;
    let snapshot = builder
        .create_world_snapshot(&first)
        .expect("snapshot occupied Garrison");

    use generals_main::save_load::snapshot::ObjectTypeSnapshot;
    for invalid_team in [0, u32::MAX] {
        let mut corrupt = clone_bincode_snapshot(&snapshot);
        let ObjectTypeSnapshot::Building(building) =
            &mut corrupt.objects.get_mut(&first_host).unwrap().object_type
        else {
            panic!("expected saved garrison building");
        };
        building.original_garrison_team_id = Some(invalid_team);
        assert!(corrupt.to_bytes().is_err());
        assert_bad_garrison_is_preflighted(&corrupt, &map_a, "invalid original garrison Team ID");
    }
    let mut missing_factory = clone_bincode_snapshot(&snapshot);
    missing_factory.player_team.teams = None;
    assert_bad_garrison_is_preflighted(&missing_factory, &map_a, "missing saved TeamFactory");

    let decoded = clone_bincode_snapshot(&snapshot);
    let bytes = snapshot.to_bytes().unwrap();
    let direct_decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
    for saved in [&snapshot, &decoded, &direct_decoded] {
        assert_eq!(saved_garrison_team(saved, first_host), first_original_team);
    }

    let (mut restored, _, _, _) = world(&map_a, false);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .expect("restore occupied Garrison and exact original Team identity");
    assert_eq!(
        restored
            .host_object(first_host)
            .unwrap()
            .team_instance_identity(),
        first_rider_team
    );
    let (mut direct_restored, _, _, _) = world(&map_a, false);
    builder
        .restore_from_snapshot(&direct_decoded, &mut direct_restored)
        .expect("restore direct-Xfer occupied Garrison");
    assert_eq!(
        direct_restored
            .host_object(first_host)
            .unwrap()
            .team_instance_identity(),
        restored
            .host_object(first_host)
            .unwrap()
            .team_instance_identity(),
        "bincode and direct Xfer restore the same receiving Team identity"
    );
    assert!(restored.unit_command_remove_occupant(first_host, first_rider).unwrap());
    assert_eq!(
        restored
            .host_object(first_host)
            .unwrap()
            .team_instance_identity(),
        first_original_team,
        "emptying after restore restores the exact pre-Garrison Team instance"
    );
    let restored_host = restored.host_object(first_host).unwrap();
    assert!(!restored_host.has_object_status_bit("CAN_ATTACK"));
    let restored_building = restored_host.work.building_data.as_ref().unwrap();
    assert!(restored_building.garrison_guns.is_empty());
    assert!(restored_building.garrison_point_occupant.is_empty());
    assert_eq!(
        peer.host_object(peer_host)
            .unwrap()
            .team_instance_identity(),
        peer_rider_team,
        "restoring/exiting the first world cannot alter the same-ID peer"
    );
}

#[test]
fn empty_uninitialized_garrison_keeps_its_current_team_after_last_rider_exit() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut world, host, rider, _) = world(&map, false);
    enter(&mut world, host, rider);
    let current_team = world.host_object(host).unwrap().team_instance_identity();
    assert!(
        world
            .host_object(host)
            .unwrap()
            .has_object_status_bit("CAN_ATTACK")
    );

    // Model the C++ uninitialized m_originalTeam case. Recalc after removal
    // must retain the current Team, then record it as the empty postcondition.
    let building = world
        .host_object_mut(host)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap();
    building.original_team = None;
    building.original_garrison_player_id = None;
    building.original_team_instance_id = None;

    assert!(world.unit_command_remove_occupant(host, rider).unwrap());
    assert_eq!(
        world.host_object(host).unwrap().team_instance_identity(),
        current_team,
        "without an original Team C++ leaves the current Team unchanged"
    );
    let host_object = world.host_object(host).unwrap();
    assert!(!host_object.has_object_status_bit("CAN_ATTACK"));
    let building = host_object.work.building_data.as_ref().unwrap();
    assert!(building.garrison_guns.is_empty());
    assert!(building.garrison_point_occupant.is_empty());
    assert_eq!(building.original_team_instance_id, current_team);
}

#[test]
fn entrant_pulse_survives_bincode_and_typed_world_then_clears() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut original, host, rider, players) = world(&map, false);
    original.host_object_mut(host).unwrap().identity.name = "EnteredHost".into();
    enter(&mut original, host, rider);
    // Save an unconsumed pulse, as can be produced after the container's update.
    original.host_object_mut(host).unwrap().transit.passengers.player_who_entered = Some(players.rider);
    let plain = original
        .create_object_for_player("PlainNonContainer", players.host, Vec3::new(70.0, 0.0, 70.0))
        .unwrap();
    assert_eq!(
        original.host_object(host).unwrap().transit.passengers.player_who_entered,
        Some(players.rider)
    );
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();

    let mut invalid_player = clone_bincode_snapshot(&snapshot);
    invalid_player
        .objects
        .get_mut(&host)
        .unwrap()
        .modules
        .open_contain_entered = Some(u32::MAX);
    let (mut unchanged, unchanged_host, _, _) = world(&map, false);
    let before = unchanged
        .host_object(unchanged_host)
        .unwrap()
        .active_body_ledger.health
        .current;
    assert!(
        builder
            .restore_from_snapshot(&invalid_player, &mut unchanged)
            .is_err()
    );
    assert_eq!(
        unchanged
            .host_object(unchanged_host)
            .unwrap()
            .active_body_ledger.health
            .current,
        before
    );

    let mut invalid_container = clone_bincode_snapshot(&snapshot);
    invalid_container
        .objects
        .get_mut(&rider)
        .unwrap()
        .modules
        .open_contain_entered = Some(players.rider);
    assert!(
        builder
            .restore_from_snapshot(&invalid_container, &mut unchanged)
            .is_err()
    );
    assert_eq!(
        unchanged
            .host_object(unchanged_host)
            .unwrap()
            .active_body_ledger.health
            .current,
        before
    );

    // This admitted definition has never been instantiated in the receiver.
    // Rejection must precede replacement of its existing object roster.
    let mut uncached_container = clone_bincode_snapshot(&snapshot);
    uncached_container
        .objects
        .get_mut(&plain)
        .unwrap()
        .modules
        .open_contain_entered = Some(players.rider);
    assert!(unchanged.definitions.templates.remove("PlainNonContainer").is_some());
    unchanged
        .host_object_mut(unchanged_host)
        .unwrap()
        .active_body_ledger.health
        .current = 321.0;
    let error = builder
        .restore_from_snapshot(&uncached_container, &mut unchanged)
        .expect_err("non-container cannot own an entrant pulse");
    assert!(format!("{error:?}").contains("non-container template"));
    assert_eq!(
        unchanged
            .host_object(unchanged_host)
            .map(|object| object.active_body_ledger.health.current),
        Some(321.0),
        "a rejected uncached template must not replace the receiving world"
    );

    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let binary: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    let direct_source = clone_bincode_snapshot(&snapshot);
    let bytes = direct_source.to_bytes().unwrap();
    let direct = WorldSnapshot::from_bytes(&bytes).unwrap();

    let (mut first, first_host, _, _) = world(&map, false);
    let (mut second, second_host, _, _) = world(&map, false);
    assert_eq!((host, host), (first_host, second_host));
    assert!(first.definitions.templates.remove("OwnedGarrison").is_some());
    builder.restore_from_snapshot(&binary, &mut first).unwrap();
    builder.restore_from_snapshot(&direct, &mut second).unwrap();
    for game in [&mut first, &mut second] {
        assert_eq!(game.host_object(host).unwrap().transit.passengers.player_who_entered, Some(players.rider));
        assert!(observe_building_entered(game, "GarrisonRider"));
        assert!(!observe_building_entered(game, "GarrisonHost"));
    }
    first.update();
    assert!(!observe_building_entered(&mut first, "GarrisonRider"));
    assert!(observe_building_entered(&mut second, "GarrisonRider"));
}
