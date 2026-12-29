use super::*;

#[test]
fn get_healed_enters_heal_contain_and_recovers_infantry_hp() {
    let _env_guard = host_state_test_env_lock();

    // Host-state residual honesty without shadow writeback: authority
    // channels default off on the fresh GameLogic context.

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_heal_pad_template(&mut game_logic);

    let heal_pad_id = game_logic
        .create_object("TestHealPad", Team::USA, Vec3::ZERO)
        .expect("heal pad");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("infantry");
    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry");
        let _ = infantry.take_damage(40.0, 0, health_events);
    }
    let before = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .active_body_ledger.health
        .current;

    assert_eq!(game_logic.economy.infrastructure.tunnel_network.heal_ticks, 0);

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetHealed {
            target_id: heal_pad_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    {
        let infantry = game_logic.host_object(infantry_id).expect("infantry");
        assert_eq!(infantry.ai_state(), AIState::Entering);
        assert_eq!(infantry.targeting.target, Some(heal_pad_id));
    }

    for _ in 0..30 {
        game_logic
            .update_ai(&[heal_pad_id, infantry_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let infantry = game_logic.host_object(infantry_id).expect("infantry");
    let after = infantry.active_body_ledger.health.current;
    assert!(
        after > before,
        "HealContain must restore infantry HP only after entry (before={before}, after={after})"
    );
    assert_eq!(
        infantry.transit.contained_by,
        Some(heal_pad_id),
        "C++ GetHealed delegates to aiEnter; the occupant must be inside HealContain"
    );
    assert!(
        game_logic.economy.infrastructure.tunnel_network.heal_ticks > 0,
        "must record HealContain occupant ticks, not proximity ticks"
    );
}

#[test]
fn physical_service_commands_use_player_relationship_and_revalidate_owner_changes() {
    use crate::command_system::{
        CommandSystem, ModifierKeys, MouseButton, MouseCommandContext,
        PresentationSelectedUnitHint, PresentationTargetHint,
    };

    let mut game_logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "USA local", true);
    local.alliance_team = 7;
    let mut same_faction_enemy = Player::new(1, Team::USA, "USA enemy", false);
    same_faction_enemy.alliance_team = 9;
    let mut cross_faction_ally = Player::new(2, Team::China, "China ally", false);
    cross_faction_ally.alliance_team = 7;
    game_logic.add_player(local);
    game_logic.add_player(same_faction_enemy);
    game_logic.add_player(cross_faction_ally);

    ensure_test_tank_template(&mut game_logic);
    let mut service_pad = ThingTemplate::new("OwnerRelationServicePad");
    service_pad.docking.repair_dock_frames_for_full_heal = Some(150.0);
    service_pad
        .add_kind_of(KindOf::Structure)
        // The active service authority is C++ KINDOF_REPAIR_PAD, not the
        // legacy BuildingType presentation fixture below.
        .add_kind_of(KindOf::RepairPad)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1_000.0)
        .set_cost(500, -1);
    game_logic
        .definitions.templates
        .insert("OwnerRelationServicePad".to_string(), service_pad);

    let tank_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(8.0, 0.0, 0.0))
        .expect("local tank");
    let same_faction_enemy_pad = game_logic
        .create_object_for_player("OwnerRelationServicePad", 1, Vec3::ZERO)
        .expect("same-faction enemy pad");
    let cross_faction_ally_pad = game_logic
        .create_object_for_player("OwnerRelationServicePad", 2, Vec3::ZERO)
        .expect("cross-faction allied pad");
    for pad_id in [same_faction_enemy_pad, cross_faction_ally_pad] {
        game_logic
            .host_object_mut(pad_id)
            .expect("service pad")
            .work.building_data = Some(Box::new(BuildingData::new(BuildingType::RepairPad)));
    }
    {
        // Keep the service command test independent of a coupled GameWorld
        // damage writeback: command authority observes this host HP directly.
        let tank = game_logic.host_object_mut(tank_id).expect("tank");
        tank.active_body_ledger.health.current = (tank.active_body_ledger.health.maximum - 80.0).max(1.0);
    }

    let selected_hint = || PresentationSelectedUnitHint {
        id: tank_id,
        is_alive: true,
        is_resource_collector: false,
        is_worker: false,
        can_attack: false,
        can_move: true,
        can_request_service: true,
        can_capture: false,
        template_name: "TestTank".to_string(),
        can_repair: false,
        is_damaged: true,
        is_vehicle: true,
        is_aircraft: false,
        is_above_terrain: false,
        is_infantry: false,
        transport_slot_count: 3,
        stored_supplies: 0,
        has_authored_supply: false,
        is_controlled_by_local: true,
        capture_power: CapturePowerKind::None,
        authors_hijacked_vehicle_crate_collide: false,
        capture_power_ready: false,
        is_salvager: false,
        can_override_special_power_destination: false,

        pilot_promotion_source_owner: None,
        reject_unmanned: false,
    };
    let service_context =
        |target_id, team, is_enemy_of_local, is_friendly_of_local| MouseCommandContext {
            world_position: Vec3::ZERO,
            target_object: Some(target_id),
            target_presentation: Some(PresentationTargetHint {
                id: target_id,
                is_alive: true,
                is_structure: true,
                is_resource: false,
                under_construction: false,
                sold: false,
                team,
                is_enemy_of_local,
                is_neutral: false,
                template_name: "OwnerRelationServicePad".to_string(),
                can_be_entered: false,
                enter_available_capacity: 0,
                enter_uses_transport_slots: false,
                enter_requires_infantry: false,
                enter_forbids_aircraft: false,
                pilot_promotion_target_owner: None,
                enter_disabled_subdued: false,
                enter_is_rider_change: false,
                rider_change_allowed_templates: Vec::new(),
                is_damaged: false,
                is_friendly_of_local,
                provides_vehicle_repair: true,
                provides_aircraft_repair: false,
                provides_heal: false,
                can_provide_service: true,
                dock_kind: DockKind::None,
                dock_controller_is_local: false,
                stored_supplies: 0,
                has_authored_supply: false,
                capturable: false,
                immune_to_capture: false,
                capture_garrisonable: false,
                capture_nonstealthed_garrison_count: 0,
                capture_friendly_garrison_count: 0,
                capture_target_effectively_stealthed: false,
                is_crate: false,
                is_salvage_crate: false,
                is_vehicle: false,
                is_aircraft: false,
                is_drone: false,
                is_carbomb: false,
                is_unmanned: false,
                is_mine: false,

                authors_carbomb_weapon_set: false,
            }),
            selected_presentation: vec![selected_hint()],
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };

    let mut command_system = CommandSystem::new();
    let enemy_click = command_system
        .process_mouse_input(
            &service_context(same_faction_enemy_pad, Team::USA, true, false),
            &[tank_id],
            0,
            Some(&game_logic),
        )
        .expect("physical right click command");
    assert!(
        matches!(
            enemy_click.command_type,
            crate::command_system::CommandType::MoveTo { .. }
        ),
        "same-faction enemy service pad must not classify as a friendly repair command"
    );

    // A stale/malicious service command cannot bypass the frozen RMB result.
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetRepaired {
            target_id: same_faction_enemy_pad,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: ModifierKeys::default(),
    });
    game_logic.process_commands();
    let tank = game_logic
        .host_object(tank_id)
        .expect("tank after rejected command");
    assert_ne!(tank.ai_state(), AIState::SeekingRepair);
    assert_ne!(tank.targeting.target, Some(same_faction_enemy_pad));

    let ally_click = command_system
        .process_mouse_input(
            &service_context(cross_faction_ally_pad, Team::China, false, true),
            &[tank_id],
            0,
            Some(&game_logic),
        )
        .expect("physical allied right click command");
    assert!(
        matches!(
            ally_click.command_type,
            crate::command_system::CommandType::GetRepaired { target_id }
                if target_id == cross_faction_ally_pad
        ),
        "cross-faction allied repair pad must issue GetRepaired"
    );
    game_logic.queue_command(ally_click);
    game_logic.process_commands();
    let tank = game_logic
        .host_object(tank_id)
        .expect("tank after allied command");
    assert_eq!(tank.ai_state(), AIState::SeekingRepair);
    assert_eq!(tank.targeting.target, Some(cross_faction_ally_pad));

    // Revalidate while moving/docked: a captured or reassigned repair pad may
    // no longer service this tank even if its original RMB was legal.
    assert!(game_logic.transfer_object_to_player(cross_faction_ally_pad, 1).unwrap());
    game_logic
        .update_ai(&[tank_id, cross_faction_ally_pad], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let tank = game_logic
        .host_object(tank_id)
        .expect("tank after owner change");
    assert_ne!(tank.targeting.target, Some(cross_faction_ally_pad));
}

#[test]
fn get_repaired_command_targets_only_damaged_vehicles() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_repair_pad_template(&mut game_logic);

    let repair_bay_id = game_logic
        .create_object("TestRepairPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repair bay should be created");
    let vehicle_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("vehicle should be created");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(9.0, 0.0, 0.0))
        .expect("infantry should be created");

    {
        let (vehicle, health_events) = game_logic
            .host_object_and_health_events_mut(vehicle_id)
            .expect("vehicle should exist");
        let _ = vehicle.take_damage(80.0, 0, health_events);
    }
    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry should exist");
        let _ = infantry.take_damage(20.0, 0, health_events);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetRepaired {
            target_id: repair_bay_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![vehicle_id, infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let vehicle = game_logic
        .host_object(vehicle_id)
        .expect("vehicle should exist");
    let infantry = game_logic
        .host_object(infantry_id)
        .expect("infantry should exist");
    assert_eq!(vehicle.ai_state(), AIState::SeekingRepair);
    assert_ne!(infantry.ai_state(), AIState::SeekingRepair);
}

#[test]
fn get_repaired_command_requires_repair_destination_type() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let non_repair_structure = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("support structure should be created");
    let vehicle_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("vehicle should be created");
    {
        let (vehicle, health_events) = game_logic
            .host_object_and_health_events_mut(vehicle_id)
            .expect("vehicle should exist");
        let _ = vehicle.take_damage(80.0, 0, health_events);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetRepaired {
            target_id: non_repair_structure,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![vehicle_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let vehicle = game_logic
        .host_object(vehicle_id)
        .expect("vehicle should exist");
    assert_ne!(vehicle.ai_state(), AIState::SeekingRepair);
    assert_ne!(vehicle.targeting.target, Some(non_repair_structure));
}

#[test]
fn get_repaired_command_rejects_under_construction_destination() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_repair_pad_template(&mut game_logic);

    let repair_pad_id = game_logic
        .create_object("TestRepairPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repair pad should be created");
    let vehicle_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("vehicle should be created");
    {
        let (vehicle, health_events) = game_logic
            .host_object_and_health_events_mut(vehicle_id)
            .expect("vehicle should exist");
        let _ = vehicle.take_damage(80.0, 0, health_events);
    }
    {
        let repair_pad = game_logic
            .host_object_mut(repair_pad_id)
            .expect("repair pad should exist");
        repair_pad.set_status_under_construction(true);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetRepaired {
            target_id: repair_pad_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![vehicle_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let vehicle = game_logic
        .host_object(vehicle_id)
        .expect("vehicle should exist");
    assert_ne!(vehicle.ai_state(), AIState::SeekingRepair);
    assert_ne!(vehicle.targeting.target, Some(repair_pad_id));
}

#[test]
fn get_repaired_command_aircraft_requires_airfield() {
    let mut game_logic = GameLogic::new();
    ensure_test_aircraft_template(&mut game_logic);
    ensure_test_repair_pad_template(&mut game_logic);
    ensure_test_airfield_template(&mut game_logic);

    let repair_pad_id = game_logic
        .create_object("TestRepairPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repair pad should be created");
    let airfield_id = game_logic
        .create_object("TestAirfield", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("airfield should be created");
    let aircraft_id = game_logic
        .create_object("TestAircraft", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("aircraft should be created");
    {
        let (aircraft, health_events) = game_logic
            .host_object_and_health_events_mut(aircraft_id)
            .expect("aircraft should exist");
        let _ = aircraft.take_damage(100.0, 0, health_events);
        // C++ canGetRepairedAt (ActionManager.cpp:164-171) requires the
        // aircraft to be above terrain (`isAboveTerrain`) before the airfield
        // branch; the host proof-of-altitude channel is the airborne status.
        aircraft.status.airborne_target = true;
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetRepaired {
            target_id: repair_pad_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![aircraft_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    let aircraft = game_logic
        .host_object(aircraft_id)
        .expect("aircraft should exist");
    assert_ne!(aircraft.ai_state(), AIState::SeekingRepair);

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetRepaired {
            target_id: airfield_id,
        },
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![aircraft_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    let aircraft = game_logic
        .host_object(aircraft_id)
        .expect("aircraft should exist");
    // C++ MSG_GET_REPAIRED for an airframe resolves through
    // JetAIUpdate::doLandingCommand (JetAIUpdate.cpp:2277) — the jet flies the
    // landing approach instead of entering the generic ground-vehicle
    // SeekingRepair dock state, and the jet path binds landing/RTB fields
    // rather than the generic order target. The contract under test is that
    // the airfield ACCEPTS the above-terrain aircraft (command not refused).
    assert_ne!(
        aircraft.ai_state(),
        AIState::Idle,
        "airfield must accept GetRepaired for an above-terrain aircraft"
    );
}

#[test]
fn get_healed_command_targets_only_injured_infantry() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_heal_pad_template(&mut game_logic);

    let heal_pad_id = game_logic
        .create_object("TestHealPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("heal pad should be created");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("infantry should be created");
    let vehicle_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(9.0, 0.0, 0.0))
        .expect("vehicle should be created");

    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry should exist");
        let _ = infantry.take_damage(20.0, 0, health_events);
    }
    {
        let (vehicle, health_events) = game_logic
            .host_object_and_health_events_mut(vehicle_id)
            .expect("vehicle should exist");
        let _ = vehicle.take_damage(80.0, 0, health_events);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetHealed {
            target_id: heal_pad_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id, vehicle_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic
        .host_object(infantry_id)
        .expect("infantry should exist");
    let vehicle = game_logic
        .host_object(vehicle_id)
        .expect("vehicle should exist");
    assert_eq!(infantry.ai_state(), AIState::Entering);
    assert_ne!(vehicle.ai_state(), AIState::Entering);
}

#[test]
fn get_healed_command_requires_heal_destination_type() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let non_heal_structure = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("non-heal destination should be created");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("infantry should be created");
    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry should exist");
        let _ = infantry.take_damage(20.0, 0, health_events);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetHealed {
            target_id: non_heal_structure,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic
        .host_object(infantry_id)
        .expect("infantry should exist");
    assert_ne!(infantry.ai_state(), AIState::Entering);
    assert_ne!(infantry.targeting.target, Some(non_heal_structure));
}

#[test]
fn get_healed_command_rejects_under_construction_destination() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_heal_pad_template(&mut game_logic);

    let heal_pad_id = game_logic
        .create_object("TestHealPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("heal pad should be created");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("infantry should be created");
    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry should exist");
        let _ = infantry.take_damage(20.0, 0, health_events);
    }
    {
        let heal_pad = game_logic
            .host_object_mut(heal_pad_id)
            .expect("heal pad should exist");
        heal_pad.set_status_under_construction(true);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetHealed {
            target_id: heal_pad_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic
        .host_object(infantry_id)
        .expect("infantry should exist");
    assert_ne!(infantry.ai_state(), AIState::Entering);
    assert_ne!(infantry.targeting.target, Some(heal_pad_id));
}
