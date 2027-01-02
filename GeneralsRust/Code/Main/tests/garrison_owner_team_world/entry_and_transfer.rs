use super::*;

fn named_garrison(world: &mut GameLogic, unit_name: &str) {
    let mut action = ScriptAction::new(ScriptActionType::NamedGarrisonNearestBuilding);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Unit,
            unit_name.into(),
        ))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "PlayerIdentityGarrison".into();
    script.is_one_shot = true;
    script.delay_evaluation_seconds = 0;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = world.with_own_services(ScriptEngine::new_in_published_world).unwrap();
    engine
        .install_script_list(0, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    world
        .advance_script_frame_with(&engine)
        .unwrap();
}

#[test]
fn collision_entry_records_receiving_player_without_touching_peer() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, host, rider, players) = world(&map, false);
    let (peer, peer_host, peer_rider, _) = world(&map, false);
    assert_eq!((host, rider), (peer_host, peer_rider));
    let rider_team = game.host_object(rider).unwrap().team_instance_identity();
    let peer_team = peer
        .host_object(peer_host)
        .unwrap()
        .team_instance_identity();
    assert_ne!(
        game.host_object(host).unwrap().team_instance_identity(),
        rider_team
    );
    let result = CommandExecutor::new(&mut game, players.rider)
        .execute_command(GameCommand {
            command_type: CommandType::Enter { target_id: host },
            player_id: players.rider,
            command_id: 1,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: vec![rider],
            modifier_keys: ModifierKeys::default(),
        })
        .expect("issue authored Enter command");
    assert!(result == CommandResult::Success);
    game.try_physics_collide(rider, host, 1.0).unwrap();
    assert_eq!(game.host_object(rider).unwrap().transit.contained_by, Some(host));
    assert_eq!(game.host_object(host).unwrap().transit.passengers.player_who_entered, Some(players.rider));
    assert_eq!(
        game.host_object(host).unwrap().team_instance_identity(),
        rider_team,
        "GarrisonContain::onContaining must transfer to the first rider's team"
    );
    assert!(
        game.host_object(host)
            .unwrap()
            .has_object_status_bit("CAN_ATTACK")
    );
    assert_eq!(peer.host_object(peer_rider).unwrap().transit.contained_by, None);
    assert_eq!(
        peer.host_object(peer_host).unwrap().transit.passengers.player_who_entered,
        None
    );
    assert_eq!(
        peer.host_object(peer_host)
            .unwrap()
            .team_instance_identity(),
        peer_team
    );
}

#[test]
fn collision_transport_rechecks_slot_capacity_and_controller() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, small, players) = world(&map, false);
    let (mut peer, _, peer_small, _) = world(&map, false);
    let setup = |world: &mut GameLogic| {
        let transport = world
            .create_object_for_player("SnapshotDoorTransport", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let heavy = world
            .create_object_for_player("HeavyTransportRider", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        (transport, heavy)
    };
    let (transport, heavy) = setup(&mut game);
    let (peer_transport, peer_heavy) = setup(&mut peer);
    assert_eq!(
        (transport, heavy, small),
        (peer_transport, peer_heavy, peer_small)
    );
    for rider in [heavy, small] {
        assert!(
            CommandExecutor::new(&mut game, players.rider)
                .execute_command(GameCommand {
                    command_type: CommandType::Enter {
                        target_id: transport
                    },
                    player_id: players.rider,
                    command_id: rider.0,
                    timestamp: std::time::UNIX_EPOCH,
                    selected_units: vec![rider],
                    modifier_keys: ModifierKeys::default(),
                })
                .unwrap() == CommandResult::Success);
    }
    game.try_physics_collide(small, transport, 1.0).unwrap();
    assert_eq!(game.host_object(small).unwrap().transit.contained_by,
        Some(transport)
    );
    game.try_physics_collide(heavy, transport, 1.0).unwrap();
    assert_eq!(
        game.host_object(heavy).unwrap().transit.contained_by,
        None,
        "four-slot rider cannot board after a one-slot rider fills part of a four-slot transport"
    );
    assert_eq!(
        game.host_object(transport).unwrap().contained_units(),
        vec![small]
    );
    assert!(
        peer.host_object(peer_transport)
            .unwrap()
            .contained_units()
            .is_empty()
    );

    // A valid order can become invalid before arrival if ownership changes.
    assert!(
        CommandExecutor::new(&mut peer, players.rider)
            .execute_command(GameCommand {
                command_type: CommandType::Enter {
                    target_id: peer_transport
                },
                player_id: players.rider,
                command_id: 100,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![peer_heavy],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap() == CommandResult::Success);
    peer.host_object_mut(peer_heavy).unwrap().owner_player_id = Some(players.host);
    peer.try_physics_collide(peer_heavy, peer_transport, 1.0)
        .unwrap();
    assert_eq!(peer.host_object(peer_heavy).unwrap().transit.contained_by,
        None,
        "TransportContain requires the same controlling player at collision"
    );
}

#[test]
fn tunnel_collision_uses_session_shared_pool_and_releases_held_state() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let setup = |world: &mut GameLogic| {
        let first = world
            .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let second = world
            .create_object_for_player("OwnedTunnel", players.rider, Vec3::new(70., 0., 50.))
            .unwrap();
        world
            .host_object_mut(first)
            .unwrap()
            .install_tunnel_network(10);
        world
            .host_object_mut(second)
            .unwrap()
            .install_tunnel_network(10);
        (first, second)
    };
    let (first, second) = setup(&mut game);
    let (peer_first, peer_second) = setup(&mut peer);
    assert_eq!(
        (first, second, rider),
        (peer_first, peer_second, peer_rider)
    );
    let enter = |world: &mut GameLogic, unit: ObjectId, tunnel: ObjectId| {
        assert!(
            world
                .unit_command_set_ai_state(unit, AIState::Entering)
                .unwrap()
        );
        world.host_object_mut(unit).unwrap().targeting.target = Some(tunnel);
        world.try_physics_collide(unit, tunnel, 1.0).unwrap();
    };
    let aircraft = game
        .create_object_for_player("TunnelAircraft", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    enter(&mut game, aircraft, first);
    assert_eq!(game.host_object(aircraft).unwrap().transit.contained_by, None);
    enter(&mut game, rider, first);
    let key = game.host_object(first).unwrap().tunnel_system_key();
    assert!(game.tunnel_network_registry().is_in_network(key, rider));
    assert!(game.host_object(rider).unwrap().status.disabled.held);
    assert_eq!(game.host_authoritative_contained_units(second), vec![rider]);
    assert!(
        peer.host_authoritative_contained_units(peer_second)
            .is_empty()
    );

    for _ in 1..10 {
        let unit = game
            .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        enter(&mut game, unit, first);
        assert_eq!(game.host_object(unit).unwrap().transit.contained_by, Some(first));
    }
    let overflow = game
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(70., 0., 50.))
        .unwrap();
    enter(&mut game, overflow, second);
    assert_eq!(game.host_object(overflow).unwrap().transit.contained_by, None);
    assert_eq!(game.host_authoritative_contained_units(second).len(), 10);
    // The shared tracker is full even for an existing rider; C++ checks
    // capacity without making an exception for existing membership.
    assert_eq!(
        game.normal_enter_available_capacity_for(rider, second),
        Some(0)
    );
    // Nor may an entrance-local stale roster make an outside unit admissible.
    game.host_object_mut(second)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .garrisoned_units
        .push(overflow);
    assert_eq!(
        game.normal_enter_available_capacity_for(overflow, second),
        Some(0)
    );
    game.host_object_mut(second)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .garrisoned_units
        .retain(|id| *id != overflow);
    assert!(game.exit_tunnel_network_unit(rider, second));
    assert!(!game.host_object(rider).unwrap().status.disabled.held);
    assert!(!game.tunnel_network_registry().is_in_network(key, rider));
    assert!(
        peer.host_authoritative_contained_units(peer_first)
            .is_empty()
    );
}

#[test]
fn collision_transport_checks_the_passenger_inside_a_parachute() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, _, players) = world(&map, false);
    let (mut peer, _, _, _) = world(&map, false);
    let setup = |world: &mut GameLogic, passenger_owner: u32| {
        let transport = world
            .create_object_for_player("SnapshotDoorTransport", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let chute = world
            .create_object_for_player("EnteringParachute", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let passenger = world
            .create_object_for_player(
                "OwnedGarrisonRider",
                passenger_owner,
                Vec3::new(50., 0., 50.),
            )
            .unwrap();
        world
            .host_object_mut(chute)
            .unwrap()
            .transit.occupants
            .push(passenger);
        world.host_object_mut(passenger).unwrap().transit.contained_by = Some(chute);
        assert!(
            world
                .unit_command_set_ai_state(chute, AIState::Entering)
                .unwrap()
        );
        world.host_object_mut(chute).unwrap().targeting.target = Some(transport);
        (transport, chute, passenger)
    };
    let (transport, chute, passenger) = setup(&mut game, players.host);
    let (peer_transport, peer_chute, peer_passenger) = setup(&mut peer, players.rider);
    assert_eq!(
        (transport, chute, passenger),
        (peer_transport, peer_chute, peer_passenger)
    );

    game.try_physics_collide(chute, transport, 1.0).unwrap();
    assert_eq!(game.host_object(chute).unwrap().transit.contained_by, None);
    assert!(
        game.host_object(transport)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert!(
        peer.host_object(peer_transport)
            .unwrap()
            .contained_units()
            .is_empty()
    );

    let empty = game
        .create_object_for_player("EnteringParachute", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    assert!(
        game.unit_command_set_ai_state(empty, AIState::Entering)
            .unwrap()
    );
    game.host_object_mut(empty).unwrap().targeting.target = Some(transport);
    game.try_physics_collide(empty, transport, 1.0).unwrap();
    assert_eq!(game.host_object(empty).unwrap().transit.contained_by, None);

    peer.try_physics_collide(peer_chute, peer_transport, 1.0)
        .unwrap();
    assert_eq!(
        peer.host_object(peer_chute).unwrap().transit.contained_by,
        Some(peer_transport)
    );
    assert_eq!(
        peer.host_object(peer_passenger).unwrap().transit.contained_by,
        Some(peer_chute)
    );
    assert_eq!(
        peer.host_object(peer_transport).unwrap().contained_units(),
        vec![peer_chute]
    );
}

#[test]
fn parachute_transport_slots_follow_receiving_world_passengers() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let setup = |world: &mut GameLogic, passenger: ObjectId, heavy: bool| {
        let large = world
            .create_object_for_player("HeavyTransportRider", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let chute = world
            .create_object_for_player("AuthoredParachute", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        let transport = world
            .create_object_for_player("SnapshotDoorTransport", players.rider, Vec3::new(50., 0., 50.))
            .unwrap();
        world
            .host_object_mut(chute)
            .unwrap()
            .transit.occupants
            .push(if heavy { large } else { passenger });
        world
            .host_object_mut(transport)
            .unwrap()
            .transit.occupants
            .push(chute);
        (large, chute, transport)
    };
    let (large, chute, transport) = setup(&mut game, rider, false);
    let (peer_large, peer_chute, peer_transport) = setup(&mut peer, peer_rider, true);
    assert_eq!(
        (large, chute, transport),
        (peer_large, peer_chute, peer_transport)
    );
    let inner_chute = peer
        .create_object_for_player("AuthoredParachute", players.rider, Vec3::new(50., 0., 50.))
        .unwrap();
    peer.host_object_mut(inner_chute)
        .unwrap()
        .transit.occupants
        .push(peer_large);
    peer.host_object_mut(peer_chute).unwrap().transit.occupants[0] = inner_chute;
    assert_eq!(game.unit_transport_slot_count(chute), 1);
    assert_eq!(peer.unit_transport_slot_count(peer_chute), 4);
    assert_eq!(
        game.normal_enter_available_capacity_for(large, transport),
        Some(3)
    );
    assert_eq!(
        peer.normal_enter_available_capacity_for(peer_rider, peer_transport),
        Some(0)
    );
    game.host_object_mut(chute).unwrap().transit.occupants.push(chute);
    assert_eq!(game.unit_transport_slot_count(chute), 0);
    assert_eq!(
        game.normal_enter_available_capacity_for(large, transport),
        None
    );
    assert_eq!(peer.unit_transport_slot_count(peer_chute), 4);
}

#[test]
fn collision_garrison_rejects_invalid_rider_and_reports_missing_owner() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, host, rider, players) = world(&map, false);
    let forbidden = game
        .create_object_for_player("BlockedGarrisonRider", players.rider, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    assert!(
        game.unit_command_set_ai_state(forbidden, AIState::Entering)
            .unwrap()
    );
    game.host_object_mut(forbidden).unwrap().targeting.target = Some(host);
    game.try_physics_collide(forbidden, host, 1.0).unwrap();
    assert_eq!(game.host_object(forbidden).unwrap().transit.contained_by, None);
    assert!(game.host_object(host).unwrap().contained_units().is_empty());

    let result = CommandExecutor::new(&mut game, players.rider)
        .execute_command(GameCommand {
            command_type: CommandType::Enter { target_id: host },
            player_id: players.rider,
            command_id: 1,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: vec![rider],
            modifier_keys: ModifierKeys::default(),
        })
        .unwrap();
    assert!(result == CommandResult::Success);
    let team = game.host_object(host).unwrap().team_instance_identity();
    game.host_object_mut(rider).unwrap().owner_player_id = Some(u32::MAX);
    let error = game.try_physics_collide(rider, host, 1.0).unwrap_err();
    assert!(error.to_string().contains("controller is missing"));
    assert_eq!(game.host_object(rider).unwrap().transit.contained_by, None);
    assert!(game.host_object(host).unwrap().contained_units().is_empty());
    assert_eq!(
        game.host_object(host).unwrap().team_instance_identity(),
        team
    );
}

#[test]
fn transport_exit_door_continues_across_bincode_and_typed_world() {
    use generals_main::game_logic::host_enum_table_residual::door_1_closing_model_bit;
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut original, _, rider, players) = world(&map, false);
    let transport = original
        .create_object_for_player("SnapshotDoorTransport", players.rider, Vec3::new(50.0, 0.0, 50.0))
        .expect("create authored transport");
    enter(&mut original, transport, rider);
    // The active compatibility factory may carry an older definition for the
    // same template. The exit must use the receiving Object's admitted data.
    original.with_own_services(|| {
        use game_engine::common::thing::module_factory::ModuleFactory;
        use game_engine::common::thing::thing_factory::{ThingFactory, get_thing_factory};

        let mut modules = ModuleFactory::new();
        gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut modules)
            .unwrap();
        let mut factory = ThingFactory::new();
        assert_eq!(
            factory.load_ini_text_with_module_factory(
                r#"
Object SnapshotDoorTransport
  Behavior = TransportContain CompatibilityDoor
    DoorOpenTime = 300
  End
End
"#,
                &mut modules,
            ),
            1,
        );
        *get_thing_factory().unwrap() = Some(factory);
    });
    let result = CommandExecutor::new(&mut original, players.rider)
        .execute_command(GameCommand {
            command_type: CommandType::Exit,
            player_id: players.rider,
            command_id: 2,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: vec![rider],
            modifier_keys: ModifierKeys::default(),
        })
        .expect("execute passenger exit");
    assert!(result == CommandResult::Success);
    assert_eq!(original.host_object(transport).unwrap().transit.passengers.containment_door.remaining(), 0);
    complete_ordered_exit(&mut original, rider, transport, transport);
    let remaining = original
        .host_object(transport)
        .unwrap()
        .transit.passengers.containment_door.remaining();
    assert_eq!(
        remaining, 2,
        "AI exit arms three frames (100 ms), then OpenContain ticks once in the same frame"
    );
    let plain = original
        .create_object_for_player("PlainNonContainer", players.host, Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    let mut corrupt = clone_bincode_snapshot(&snapshot);
    corrupt
        .objects
        .get_mut(&plain)
        .unwrap()
        .modules
        .open_contain_door = Some(2);
    let (mut rejecting, rejecting_host, _, _) = world(&map, false);
    assert!(rejecting.definitions.templates.remove("PlainNonContainer").is_some());
    rejecting
        .host_object_mut(rejecting_host)
        .unwrap()
        .active_body_ledger.health
        .current = 321.0;
    let error = builder
        .restore_from_snapshot(&corrupt, &mut rejecting)
        .unwrap_err();
    assert!(format!("{error:?}").contains("non-container template"));
    assert_eq!(
        rejecting
            .host_object(rejecting_host)
            .unwrap()
            .active_body_ledger.health
            .current,
        321.0
    );
    let binary = clone_bincode_snapshot(&snapshot);
    let source = clone_bincode_snapshot(&snapshot);
    let bytes = source.to_bytes().unwrap();
    let direct = WorldSnapshot::from_bytes(&bytes).unwrap();
    let (mut first, _, _, _) = world(&map, false);
    let (mut second, _, _, _) = world(&map, false);
    builder.restore_from_snapshot(&binary, &mut first).unwrap();
    builder.restore_from_snapshot(&direct, &mut second).unwrap();
    assert_eq!(
        first.host_object(transport).unwrap().transit.passengers.containment_door.remaining(),
        remaining
    );
    assert_eq!(
        second.host_object(transport).unwrap().transit.passengers.containment_door.remaining(),
        remaining
    );
    first
        .host_object_mut(transport)
        .unwrap()
        .set_status_disabled_script_disabled(true);
    let frame_before_pause = first.get_current_frame();
    first.update();
    assert_eq!(first.get_current_frame(), frame_before_pause + 1);
    assert_eq!(
        first.host_object(transport).unwrap().transit.passengers.containment_door.remaining(),
        remaining
    );
    first
        .host_object_mut(transport)
        .unwrap()
        .set_status_disabled_script_disabled(false);
    for _ in 0..remaining {
        first.update();
    }
    let first_transport = first.host_object(transport).unwrap();
    assert_eq!(first_transport.transit.passengers.containment_door.remaining(), 0);
    assert_ne!(
        first_transport.model_condition_bits & (1u128 << door_1_closing_model_bit()),
        0
    );
    assert_eq!(
        second.host_object(transport).unwrap().transit.passengers.containment_door.remaining(),
        remaining
    );
    for _ in 0..remaining {
        original.update();
        second.update();
    }
    for game in [&original, &second] {
        let transport = game.host_object(transport).unwrap();
        assert_eq!(transport.transit.passengers.containment_door.remaining(), 0);
        assert_ne!(
            transport.model_condition_bits & (1u128 << door_1_closing_model_bit()),
            0
        );
    }
}

#[test]
fn parachute_updates_its_door_once_and_respects_first_wake_and_disabled() {
    use generals_main::game_logic::host_enum_table_residual::{
        door_1_closing_model_bit, door_1_opening_model_bit,
    };
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, _, rider, players) = world(&map, false);
    let (mut peer, _, peer_rider, _) = world(&map, false);
    let create = |world: &mut GameLogic, passenger: ObjectId| {
        let chute = world
            .create_object_for_player("AuthoredParachute", players.host, Vec3::new(50.0, 400.0, 50.0))
            .expect("admit authored parachute");
        world
            .host_object_mut(chute)
            .unwrap()
            .transit.occupants
            .push(passenger);
        world.host_object_mut(passenger).unwrap().transit.contained_by = Some(chute);
        let object = world.host_object_mut(chute).unwrap();
        object.transit.passengers.containment_door = generals_sim::containment_door::OpenContainDoor::from_countdown(3);
        object.transit.passengers.player_who_entered = Some(players.rider);
        object.model_condition_bits |= 1u128 << door_1_opening_model_bit();
        chute
    };
    let chute = create(&mut game, rider);
    let peer_chute = create(&mut peer, peer_rider);
    assert_eq!(chute, peer_chute);
    game.update();
    assert_eq!(game.get_current_frame(), 1, "the frame must complete");
    assert_eq!(game.host_object(chute).unwrap().transit.passengers.player_who_entered, Some(players.rider));
    assert_eq!(
        game.host_object(chute).unwrap().transit.passengers.containment_door.remaining(),
        3,
        "frame zero must not run ParachuteContain::update"
    );
    game.update();
    assert_eq!(game.get_current_frame(), 2, "the frame must complete");
    assert_eq!(game.host_object(chute).unwrap().transit.passengers.player_who_entered, None);
    assert_eq!(
        game.host_object(chute).unwrap().transit.passengers.containment_door.remaining(),
        2,
        "the base OpenContain update runs exactly once"
    );
    game.host_object_mut(chute)
        .unwrap()
        .set_status_disabled_script_disabled(true);
    game.update();
    assert_eq!(game.host_object(chute).unwrap().transit.passengers.containment_door.remaining(), 2);
    game.host_object_mut(chute)
        .unwrap()
        .set_status_disabled_script_disabled(false);
    game.update();
    assert_eq!(game.host_object(chute).unwrap().transit.passengers.containment_door.remaining(), 1);
    game.update();
    let object = game.host_object(chute).unwrap();
    assert_eq!(object.transit.passengers.containment_door.remaining(), 0);
    assert_eq!(
        object.model_condition_bits & (1u128 << door_1_opening_model_bit()),
        0
    );
    assert_ne!(
        object.model_condition_bits & (1u128 << door_1_closing_model_bit()),
        0
    );
    assert_eq!(
        peer.host_object(peer_chute).unwrap().transit.passengers.containment_door.remaining(),
        3
    );
    assert_eq!(
        peer.host_object(peer_chute).unwrap().transit.passengers.player_who_entered,
        Some(players.rider)
    );
}

#[test]
fn entrant_pulse_survives_frame_zero_until_first_container_update() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, host, _, players) = world(&map, false);
    let (mut peer, peer_host, _, _) = world(&map, false);
    assert_eq!(game.get_current_frame(), 0);
    assert_eq!(peer.get_current_frame(), 0);
    game.host_object_mut(host).unwrap().transit.passengers.player_who_entered = Some(players.rider);
    peer.host_object_mut(peer_host).unwrap().transit.passengers.player_who_entered = Some(players.host);

    game.update();
    assert_eq!(game.get_current_frame(), 1);
    assert_eq!(
        game.host_object(host).unwrap().transit.passengers.player_who_entered,
        Some(players.rider),
        "C++ schedules the first OpenContain update at frame 1"
    );
    assert_eq!(
        peer.host_object(peer_host).unwrap().transit.passengers.player_who_entered,
        Some(players.host)
    );
    game.update();
    assert_eq!(game.host_object(host).unwrap().transit.passengers.player_who_entered, None);
    assert_eq!(
        peer.host_object(peer_host).unwrap().transit.passengers.player_who_entered,
        Some(players.host)
    );
}

#[test]
fn container_door_waits_for_first_wake_and_disabled_updates() {
    use generals_main::game_logic::host_enum_table_residual::{
        door_1_closing_model_bit, door_1_opening_model_bit,
    };
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, host, _, _) = world(&map, false);
    let (mut peer, peer_host, _, _) = world(&map, false);
    let opening = 1u128 << door_1_opening_model_bit();
    let closing = 1u128 << door_1_closing_model_bit();
    for (world, id) in [(&mut game, host), (&mut peer, peer_host)] {
        let container = world.host_object_mut(id).unwrap();
        container.transit.passengers.containment_door = generals_sim::containment_door::OpenContainDoor::from_countdown(1);
        container.model_condition_bits |= opening;
    }
    game.update();
    let container = game.host_object(host).unwrap();
    assert_eq!(
        container.transit.passengers.containment_door.remaining(), 1,
        "frame zero must not run the module"
    );
    assert_ne!(container.model_condition_bits & opening, 0);
    assert_eq!(container.model_condition_bits & closing, 0);

    game.host_object_mut(host)
        .unwrap()
        .set_status_disabled_script_disabled(true);
    game.update();
    assert_eq!(
        game.host_object(host).unwrap().transit.passengers.containment_door.remaining(),
        1,
        "disabled OpenContain must not advance the timer"
    );
    game.host_object_mut(host)
        .unwrap()
        .set_status_disabled_script_disabled(false);
    game.update();
    let container = game.host_object(host).unwrap();
    assert_eq!(container.transit.passengers.containment_door.remaining(), 0);
    assert_eq!(container.model_condition_bits & opening, 0);
    assert_ne!(container.model_condition_bits & closing, 0);
    assert_eq!(peer.host_object(peer_host).unwrap().transit.passengers.containment_door.remaining(), 1);
}

#[test]
fn ai_entry_clears_pulse_in_normal_phase_and_disabled_container_retains_it() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut game, host, rider, players) = world(&map, false);
    // Compare phase order after the C++ modules' first eligible wake.
    game.update();
    enter(&mut game, host, rider);
    assert_eq!(
        game.host_object(host).unwrap().transit.passengers.player_who_entered,
        None,
        "AIUpdate runs before OpenContain::update in the same frame"
    );

    let container = game.host_object_mut(host).unwrap();
    container.transit.passengers.player_who_entered = Some(players.rider);
    container.set_status_disabled_script_disabled(true);
    game.update();
    assert_eq!(
        game.host_object(host).unwrap().transit.passengers.player_who_entered,
        Some(players.rider),
        "disabled OpenContain updates are deferred by the C++ scheduler"
    );
    game.host_object_mut(host)
        .unwrap()
        .set_status_disabled_script_disabled(false);
    game.update();
    assert_eq!(game.host_object(host).unwrap().transit.passengers.player_who_entered, None);
}

#[test]
fn building_entered_observes_receiving_player_identity() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut renamed, host, rider, players) = world(&map, false);
    let (mut peer, peer_host, peer_rider, _) = world(&map, false);
    assert_eq!((host, rider), (peer_host, peer_rider));
    renamed.host_object_mut(host).unwrap().identity.name = "EnteredHost".into();
    peer.host_object_mut(peer_host).unwrap().identity.name = "EnteredHost".into();
    renamed.get_player_mut(players.host).unwrap().name = "Shared display name".into();
    renamed.get_player_mut(players.rider).unwrap().name = "Shared display name".into();
    assert_eq!(
        renamed.get_player(players.host).unwrap().map_side.map_player_name,
        "GarrisonHost"
    );
    assert_eq!(
        renamed.get_player(players.rider).unwrap().map_side.map_player_name,
        "GarrisonRider"
    );
    enter(&mut renamed, host, rider);
    // Model a pulse produced after this frame's OpenContain update.
    renamed.host_object_mut(host).unwrap().transit.passengers.player_who_entered = Some(players.rider);
    assert!(observe_building_entered(&mut renamed, "GarrisonRider"));
    assert!(!observe_building_entered(&mut peer, "GarrisonRider"));
    assert!(!observe_building_entered(&mut renamed, "GarrisonHost"));
    enter(&mut peer, peer_host, peer_rider);
    peer.host_object_mut(peer_host).unwrap().transit.passengers.player_who_entered = Some(players.rider);
    assert!(observe_building_entered(&mut peer, "GarrisonRider"));
    assert!(observe_building_entered(&mut renamed, "GarrisonRider"));
    renamed.update();
    assert!(!observe_building_entered(&mut renamed, "GarrisonRider"));
    assert!(observe_building_entered(&mut peer, "GarrisonRider"));
}

#[test]
fn named_garrison_uses_entering_player_identity_not_display_name() {
    let root = tempfile::tempdir().unwrap();
    let map = map_file(root.path());
    let (mut aliased, host, rider, players) = world(&map, false);
    let (mut distinct, peer_host, peer_rider, _) = world(&map, false);
    assert_eq!((host, rider), (peer_host, peer_rider));
    enter(&mut aliased, host, rider);
    enter(&mut distinct, peer_host, peer_rider);
    aliased.host_object_mut(host).unwrap().transit.passengers.player_who_entered = Some(players.rider);
    distinct
        .host_object_mut(peer_host)
        .unwrap()
        .transit.passengers.player_who_entered = Some(players.rider);
    assert_eq!(
        aliased.host_object(host).unwrap().transit.passengers.player_who_entered,
        Some(players.rider)
    );
    assert_eq!(
        distinct.host_object(peer_host).unwrap().transit.passengers.player_who_entered,
        Some(players.rider)
    );
    aliased.get_player_mut(players.host).unwrap().name = "GarrisonRider".into();
    let mut subjects = Vec::new();
    for game in [&mut aliased, &mut distinct] {
        let unit = game
            .create_object_for_player("OwnedGarrisonRider", players.host, Vec3::new(20.0, 0.0, 50.0))
            .unwrap();
        game.host_object_mut(unit).unwrap().identity.name = "NamedCaster".into();
        let fallback = game
            .create_object_for_player("OwnedGarrison", players.host, Vec3::new(150.0, 0.0, 50.0))
            .unwrap();
        subjects.push((unit, fallback));
    }
    assert_eq!(subjects[0], subjects[1]);
    named_garrison(&mut distinct, "NamedCaster");
    assert_eq!(
        distinct.host_object(subjects[1].0).unwrap().targeting.target,
        Some(subjects[1].1)
    );
    named_garrison(&mut aliased, "NamedCaster");
    assert_eq!(
        aliased.host_object(subjects[0].0).unwrap().targeting.target,
        Some(subjects[0].1)
    );
    aliased.update();
    assert_eq!(aliased.host_object(host).unwrap().transit.passengers.player_who_entered, None);
    assert_eq!(
        distinct.host_object(peer_host).unwrap().transit.passengers.player_who_entered,
        Some(players.rider)
    );
}
