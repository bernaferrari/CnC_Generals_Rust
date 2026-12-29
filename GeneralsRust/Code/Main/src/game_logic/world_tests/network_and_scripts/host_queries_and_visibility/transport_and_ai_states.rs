use super::*;

#[test]
fn entering_state_docks_unit_into_transport_when_close() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    // C++ dock authority revalidates through the ContainModule at arrival
    // (can_unit_enter_normal_target); a bare TestTank authors no Transport
    // module, so the container must be the residual TestTransport fixture.
    // C++ TransportContain admits only its own controller's units
    // (TransportContain.cpp isValidContainerFor). Both fixtures are
    // ownerless Team::USA objects, whose controlling player resolves through
    // the registered USA player — register it so the exact-controller gate
    // can match. 4 slots: the TestTank rider authors TransportSlotCount 3
    // (helpers.rs) and C++ TransportContain admits a rider only when its
    // slot cost fits getContainMax (TransportContain.cpp:105,183-186) —
    // 2 slots refuse it.
    game_logic.add_player(Player::new(0, Team::USA, "USA", false));
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 4);
    let unit_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let unit = game_logic
            .host_object_mut(unit_id)
            .expect("unit should exist");
        unit.targeting.target = Some(transport_id);
        unit.set_ai_state(
            AIState::Entering,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_status_moving(true);
    }

    game_logic
        .update_ai(&[transport_id, unit_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport should exist");
    assert!(
        transport.contained_units().contains(&unit_id),
        "entering unit should be registered as transport occupant"
    );

    let unit = game_logic.host_object(unit_id).expect("unit should exist");
    assert_eq!(unit.ai_state(), AIState::Docked);
    assert_eq!(unit.targeting.target, Some(transport_id));
    assert!(!unit.can_move(), "docked units should not be movable");
    assert!(
        !unit.can_attack(),
        "docked units should not be independently attackable"
    );
}

#[test]
fn docking_state_moves_unit_toward_transport_when_far() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let transport_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("transport should be created");
    let unit_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(120.0, 0.0, 0.0))
        .expect("unit should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let unit = game_logic
            .host_object_mut(unit_id)
            .expect("unit should exist");
        unit.targeting.target = Some(transport_id);
        unit.set_ai_state(
            AIState::Docking,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic
        .update_ai(&[transport_id, unit_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let unit = game_logic.host_object(unit_id).expect("unit should exist");
    let destination = unit
        .movement
        .target_position
        .expect("docking unit should move toward transport");
    assert!(destination.distance(Vec3::new(0.0, 0.0, 0.0)) < 0.01);
    assert_eq!(unit.ai_state(), AIState::Docking);
}

#[test]
fn enter_command_rejects_enemy_occupied_transport() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_transport_template(&mut game_logic);

    let friendly_unit_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(-10.0, 0.0, 0.0))
        .expect("friendly unit should be created");
    let enemy_transport_id = game_logic
        .create_object("TestTransport", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("enemy transport should be created");
    let enemy_occupant_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("enemy occupant should be created");

    {
        let enemy_transport = game_logic
            .host_object_mut(enemy_transport_id)
            .expect("enemy transport should exist");
        assert!(
            enemy_transport.add_occupant(enemy_occupant_id),
            "enemy transport should hold an occupant for legality test"
        );
    }
    {
        let ai_entry_frame = game_logic.timing.frame;
        let enemy_occupant = game_logic
            .host_object_mut(enemy_occupant_id)
            .expect("enemy occupant should exist");
        enemy_occupant.targeting.target = Some(enemy_transport_id);
        enemy_occupant.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Enter {
            target_id: enemy_transport_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![friendly_unit_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let friendly = game_logic
        .host_object(friendly_unit_id)
        .expect("friendly unit should exist");
    assert_ne!(
        friendly.targeting.target,
        Some(enemy_transport_id),
        "enter command should not target occupied enemy transport"
    );
    assert_ne!(
        friendly.ai_state(),
        AIState::Entering,
        "unit should not start entering an occupied enemy transport"
    );
}

#[test]
fn enter_command_allows_empty_enemy_non_faction_structure() {
    let mut game_logic = GameLogic::new();
    // Residual: structure garrison accepts infantry (not vehicles).
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let friendly_unit_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(-10.0, 0.0, 0.0))
        .expect("friendly unit should be created");
    let enemy_garrison_id = game_logic
        .create_object("TestBunker", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("enemy garrison should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Enter {
            target_id: enemy_garrison_id,
        },
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![friendly_unit_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let friendly = game_logic
        .host_object(friendly_unit_id)
        .expect("friendly unit should exist");
    assert_eq!(friendly.targeting.target, Some(enemy_garrison_id));
    assert_eq!(friendly.ai_state(), AIState::Entering);
}

#[test]
fn entering_state_clears_enemy_structure_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_barracks_template(&mut game_logic);

    let unit_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit should be created");
    let enemy_barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("enemy barracks should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let unit = game_logic
            .host_object_mut(unit_id)
            .expect("unit should exist");
        unit.targeting.target = Some(enemy_barracks_id);
        unit.set_ai_state(
            AIState::Entering,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_status_moving(true);
    }

    game_logic
        .update_ai(&[unit_id, enemy_barracks_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let unit = game_logic.host_object(unit_id).expect("unit should exist");
    assert!(
        unit.targeting.target.is_none(),
        "entering should clear enemy structure targets"
    );
    assert_eq!(
        unit.ai_state(),
        AIState::Idle,
        "unit should return to idle when enter legality fails"
    );
}

#[test]
fn entering_state_allows_empty_enemy_non_faction_structure() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let unit_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit should be created");
    let enemy_garrison_id = game_logic
        .create_object("TestBunker", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("enemy garrison should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let unit = game_logic
            .host_object_mut(unit_id)
            .expect("unit should exist");
        unit.targeting.target = Some(enemy_garrison_id);
        unit.set_ai_state(
            AIState::Entering,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_status_moving(true);
    }

    game_logic
        .update_ai(&[unit_id, enemy_garrison_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let garrison = game_logic
        .host_object(enemy_garrison_id)
        .expect("garrison should exist");
    assert!(garrison.contained_units().contains(&unit_id));

    let unit = game_logic.host_object(unit_id).expect("unit should exist");
    assert_eq!(unit.ai_state(), AIState::Garrisoned);
    assert_eq!(unit.targeting.target, Some(enemy_garrison_id));
    assert_eq!(unit.transit.contained_by, Some(enemy_garrison_id));
}

#[test]
fn guard_state_engages_nearby_enemy() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let guard_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("guard should be created");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(25.0, 0.0, 0.0))
        .expect("enemy should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let guard = game_logic
            .host_object_mut(guard_id)
            .expect("guard should exist");
        // A guard only engages with a weapon its WeaponSet authors.
        crate::fixture_content::arm_with_stats(
            guard,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                ..crate::game_logic::Weapon::default()
            },
        );
        guard.set_ai_state(
            AIState::GuardingArea,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        guard.set_guard_position_data(Some(Vec3::new(0.0, 0.0, 0.0)));
        guard.orders.guard_radius = 100.0;
    }
    let scan_deadline = game_logic.timing.frame;
    game_logic
        .unit_ai_runtime_mut(guard_id)
        .expect("unit")
        .set_guard_scan_deadline(Some(scan_deadline));
    game_logic
        .update_ai(&[guard_id, enemy_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let guard = game_logic
        .host_object(guard_id)
        .expect("guard should exist");
    assert_eq!(guard.ai_state(), AIState::Attacking);
    assert_eq!(guard.targeting.target, Some(enemy_id));
}

#[test]
fn process_ai_behavior_idle_defers_to_mood_auto_acquire() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker should be created");
    let _enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy should be created");
    {
        let attacker = game_logic
            .host_object_mut(attacker_id)
            .expect("attacker should exist");
        attacker.armament.weapon = Some(Weapon {
            range: 150.0,
            ..Weapon::default()
        });
    }

    let (pos, team, can_attack) = {
        let attacker = game_logic
            .host_object(attacker_id)
            .expect("attacker should exist");
        (
            attacker.get_position(),
            attacker.team,
            attacker.can_attack(),
        )
    };
    let command = game_logic.process_ai_behavior(
        attacker_id,
        AIState::Idle,
        None,
        pos,
        team,
        can_attack,
        30,
        1.0 / 60.0,
    );

    assert!(
        command.is_none(),
        "Idle acquire is mood-gated; process_ai_behavior must not 200-scan, got {command:?}"
    );
}

#[test]
fn process_ai_behavior_attacking_fallback_stops_without_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker should be created");
    let (pos, team, can_attack) = {
        let attacker = game_logic
            .host_object(attacker_id)
            .expect("attacker should exist");
        (
            attacker.get_position(),
            attacker.team,
            attacker.can_attack(),
        )
    };

    let command = game_logic.process_ai_behavior(
        attacker_id,
        AIState::Attacking,
        None,
        pos,
        team,
        can_attack,
        0,
        1.0 / 60.0,
    );

    match command {
        Some(AICommand::StopAttack { object_id }) => assert_eq!(object_id, attacker_id),
        other => panic!("expected attacking fallback to stop attack, got {other:?}"),
    }
}

#[test]
fn process_ai_behavior_hunt_seeks_map_wide_not_100_circle() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let unit_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, -20.0))
        .expect("unit should be created");
    // C++ PartitionFilterSameMapStatus (mood.rs find_closest_enemy): an
    // off-map victim can never be acquired. 240wu keeps the enemy on the
    // default 512×512 map while still far beyond the old 200-bubble scan.
    let far_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(240.0, 0.0, 0.0))
        .expect("far enemy should be created");
    {
        let unit = game_logic.host_object_mut(unit_id).expect("unit");
        // The hunter acquires only through a weapon its WeaponSet authors.
        crate::fixture_content::arm_with_stats(
            unit,
            Weapon {
                damage: 10.0,
                range: 150.0,
                ..Weapon::default()
            },
        );
    }
    let (start, team, can_attack) = {
        let unit = game_logic.host_object(unit_id).expect("unit should exist");
        (unit.get_position(), unit.team, unit.can_attack())
    };
    game_logic
        .unit_ai_runtime_mut(unit_id)
        .expect("unit")
        .set_hunt_scan_deadline(Some(30));

    let command = game_logic.process_ai_behavior(
        unit_id,
        AIState::Patrolling,
        None,
        start,
        team,
        can_attack,
        30,
        1.0 / 60.0,
    );

    match command {
        Some(AICommand::AttackTarget {
            object_id,
            target_id,
        }) => {
            assert_eq!(object_id, unit_id);
            assert_eq!(
                target_id, far_id,
                "Hunt must seek map-wide, not a 200 bubble"
            );
        }
        Some(AICommand::MoveTo { position, .. }) => {
            panic!(
                "Hunt must not wander a 100-circle, dest dist={}",
                start.distance(position)
            );
        }
        other => panic!("expected hunt to attack far enemy, got {other:?}"),
    }
}

#[test]
fn repairing_state_heals_target_in_range() {
    let mut game_logic = GameLogic::new();
    ensure_test_dozer_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let repairer_id = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repairer should be created");
    let damaged_id = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("target should be created");

    {
        let (damaged, health_events) = game_logic
            .host_object_and_health_events_mut(damaged_id)
            .expect("damaged unit should exist");
        let _ = damaged.take_damage(80.0, 0, health_events);
    }
    {
        let ai_entry_frame = game_logic.timing.frame;
        let repairer = game_logic
            .host_object_mut(repairer_id)
            .expect("repairer should exist");
        repairer.targeting.target = Some(damaged_id);
        repairer.set_ai_state(
            AIState::Repairing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let before = game_logic
        .host_object(damaged_id)
        .expect("damaged unit should exist")
        .active_body_ledger.health
        .current;

    // Live-clock stamp: the C++-faithful sole-benefactor gate
    // (Object.cpp:1905 `now > expirationFrame`) refuses frame-0 healers, and
    // the refused heal cancels the dozer task; the real clock has advanced
    // past frame 0 before any player-issued repair tick.
    game_logic.timing.frame = 1;
    game_logic
        .update_ai(&[repairer_id, damaged_id], 1.0)
        .expect("receiving AI operation succeeds");

    let after = game_logic
        .host_object(damaged_id)
        .expect("damaged unit should exist")
        .active_body_ledger.health
        .current;
    assert!(
        after > before,
        "repairing state should restore target health"
    );
}

#[test]
fn seeking_repair_state_heals_self_in_range() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_repair_pad_template(&mut game_logic);

    let repair_bay_id = game_logic
        .create_object("TestRepairPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repair source should be created");
    let unit_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(6.0, 0.0, 0.0))
        .expect("unit should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit should exist");
        let _ = unit.take_damage(90.0, 0, health_events);
        unit.targeting.target = Some(repair_bay_id);
        unit.set_ai_state(
            AIState::SeekingRepair,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit should exist")
        .active_body_ledger.health
        .current;

    game_logic
        .update_ai(&[repair_bay_id, unit_id], 1.0)
        .expect("receiving AI operation succeeds");

    let after = game_logic
        .host_object(unit_id)
        .expect("unit should exist")
        .active_body_ledger.health
        .current;
    assert!(
        after > before,
        "seeking repair should heal the damaged unit"
    );
}

#[test]
fn seeking_repair_state_clears_under_construction_destination() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_repair_pad_template(&mut game_logic);

    let repair_bay_id = game_logic
        .create_object("TestRepairPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repair source should be created");
    let unit_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(6.0, 0.0, 0.0))
        .expect("unit should be created");

    {
        let repair_bay = game_logic
            .host_object_mut(repair_bay_id)
            .expect("repair source should exist");
        repair_bay.set_status_under_construction(true);
    }
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit should exist");
        let _ = unit.take_damage(90.0, 0, health_events);
        unit.targeting.target = Some(repair_bay_id);
        unit.set_ai_state(
            AIState::SeekingRepair,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_status_moving(true);
    }

    game_logic
        .update_ai(&[repair_bay_id, unit_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let unit = game_logic.host_object(unit_id).expect("unit should exist");
    assert!(
        unit.targeting.target.is_none(),
        "seeking repair should clear under-construction destinations"
    );
    assert_eq!(unit.ai_state(), AIState::Idle);
}

#[test]
fn evacuate_command_unloads_selected_transport_occupants() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_transport_template(&mut game_logic);

    let transport_id = game_logic
        .create_object("TestTransport", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("transport should be created");
    let unit_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit should be created");

    {
        let transport = game_logic
            .host_object_mut(transport_id)
            .expect("transport should exist");
        assert!(transport.add_occupant(unit_id));
    }
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(unit_id)
            .expect("unit should exist");
        unit.set_contained_by_with_partition_owner(Some(transport_id), true, fixture_partition_unit);
        unit.targeting.target = Some(transport_id);
        unit.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_position_with_partition_owner(
            Vec3::new(0.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Evacuate,
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![transport_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // The rider is told to leave, then drives out on its own next AI update.
    assert_eq!(
        game_logic.host_object(unit_id).unwrap().ai_state(),
        AIState::Exiting
    );
    game_logic.update_ai(&[unit_id], 1.0 / 30.0).unwrap();

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport should exist");
    assert!(
        !transport.contained_units().contains(&unit_id),
        "evacuate should remove occupants from selected transport"
    );
    let unit = game_logic.host_object(unit_id).expect("unit should exist");
    // C++ OpenContain::exitObjectViaDoor (OpenContain.cpp:1006) issues
    // aiFollowPath through ExitStart/End — NumberOfExitPaths defaults to 1 —
    // so the exiting rider walks out in the host Moving state, not Idle.
    assert_eq!(unit.ai_state(), AIState::Moving);
    assert!(unit.targeting.target.is_none());
    assert!(unit.can_move());
}
