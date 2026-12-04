//! Behavior suite extracted from `network_and_scripts`.
use super::*;

fn admit_test_infiltrator(game_logic: &mut GameLogic) {
    game_logic.admit_default_locomotors_if_unadmitted();
    let source = r#"
Object TestInfiltrator
 KindOf = INFANTRY SELECTABLE
 Locomotor = SET_NORMAL BasicHumanLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = HijackerUpdate ModuleTag_HijackerUpdate
 End
 Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_HijackCollide
 End
End
Object TestTank
 KindOf = VEHICLE SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 250
  InitialHealth = 250
 End
End
"#;
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "hijack-chain-infiltrator.ini".into(),
        source.to_owned(),
    )])
    .expect("hijack chain infantry parses");
    game_logic
        .admit_receiving_module_content(content)
        .expect("hijack chain infantry admitted");
}

#[test]
fn capturing_state_does_not_transfer_under_construction_building() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("captor should be created");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    {
        let building = game_logic
            .host_object_mut(building_id)
            .expect("building should exist");
        building.set_status_under_construction(true);
    }
    {
        let ai_entry_frame = game_logic.frame;
        let captor = game_logic
            .host_object_mut(captor_id)
            .expect("captor should exist");
        captor.target = Some(building_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic
        .update_ai(&[captor_id, building_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let building = game_logic
        .host_object(building_id)
        .expect("building should exist");
    assert_eq!(building.team, Team::GLA);

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor should exist");
    assert_eq!(captor.ai_state(), AIState::Idle);
    assert!(captor.target.is_none());
}

#[test]
fn capture_command_rejects_non_infantry_units() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(6.0, 0.0, 0.0))
        .expect("tank should be created");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let tank = game_logic.host_object(tank_id).expect("tank should exist");
    assert_ne!(tank.ai_state(), AIState::Capturing);
    assert_ne!(tank.target, Some(building_id));

    let building = game_logic
        .host_object(building_id)
        .expect("building should exist");
    assert_eq!(building.team, Team::GLA);
}

#[test]
fn repair_command_sets_all_selected_repairers_to_repairing() {
    use generals_sim::dozer::DozerTask;
    let mut game_logic = admitted_dozer_world();

    let repairer_a = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repairer A should be created");
    let repairer_b = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .expect("repairer B should be created");
    let target_id = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("repair target should be created");

    {
        let (target, health_events) = game_logic
            .host_object_and_health_events_mut(target_id)
            .expect("target should exist");
        let _ = target.take_damage(50.0, 0, health_events);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Repair { target_id: target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![repairer_a, repairer_b],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // DozerAIUpdate::privateRepair -> newTask (DozerAIUpdate.cpp:1948-2008):
    // every selected dozer records the REPAIR request; the dozer machine only
    // resets, so no task is current until its next update picks one.
    for id in [repairer_a, repairer_b] {
        let dozer = game_logic.host_object(id).expect("repairer should exist");
        assert_eq!(dozer.dozer_tasks.requests[1].target, Some(target_id));
        assert_eq!(dozer.dozer_tasks.current, DozerTask::Invalid);
    }
    drive_dozer_frame(&mut game_logic, &[repairer_a, repairer_b, target_id]);
    for id in [repairer_a, repairer_b] {
        let dozer = game_logic.host_object(id).expect("repairer should exist");
        assert_eq!(dozer.dozer_tasks.current, DozerTask::Repair);
    }
    // DozerActionPickActionPosState -> move state aims each dozer at the target.
    drive_dozer_frame(&mut game_logic, &[repairer_a, repairer_b, target_id]);
    for id in [repairer_a, repairer_b] {
        let dozer = game_logic.host_object(id).expect("repairer should exist");
        assert_eq!(dozer.target, Some(target_id));
    }
}

#[test]
fn repair_command_ignores_non_worker_units() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tank should be created");
    let target_id = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("repair target should be created");

    {
        let (target, health_events) = game_logic
            .host_object_and_health_events_mut(target_id)
            .expect("target should exist");
        let _ = target.take_damage(75.0, 0, health_events);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Repair { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let tank = game_logic.host_object(tank_id).expect("tank should exist");
    assert_ne!(
        tank.ai_state(),
        AIState::Repairing,
        "non-worker units should not enter repairing state from repair commands"
    );
}

#[test]
fn repair_command_allows_repairing_neutral_structures() {
    use generals_sim::dozer::DozerTask;
    let mut game_logic = admitted_dozer_world();

    let repairer_id = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repairer should be created");
    let target_id = game_logic
        .create_object("TestBuilding", Team::Neutral, Vec3::new(6.0, 0.0, 0.0))
        .expect("neutral target should be created");

    {
        let (target, health_events) = game_logic
            .host_object_and_health_events_mut(target_id)
            .expect("target should exist");
        let _ = target.take_damage(60.0, 0, health_events);
    }

    let before = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Repair { target_id: target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![repairer_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic
            .host_object(repairer_id)
            .expect("repairer should exist")
            .dozer_tasks
            .requests[1]
            .target,
        Some(target_id),
        "ActionManager::canRepairObject admits a non-enemy (neutral) structure"
    );
    for _ in 0..8 {
        drive_dozer_frame(&mut game_logic, &[repairer_id, target_id]);
    }

    let repairer = game_logic
        .host_object(repairer_id)
        .expect("repairer should exist");
    assert_eq!(repairer.dozer_tasks.current, DozerTask::Repair);
    assert_eq!(repairer.target, Some(target_id));

    let after = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .health
        .current;
    assert!(after > before, "before={before} after={after}");
}

#[test]
fn dozer_structure_repair_residual_recovers_hp_over_time() {
    let mut game_logic = admitted_dozer_world();

    // Place dozer in interact range so heal starts once the action is entered.
    let dozer_id = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("dozer");
    // Explicit WarFactory-authored structure so residual covers "repair WarFactory".
    let structure_id = game_logic
        .create_object("USA_WarFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("war factory structure");

    {
        let (structure, health_events) = game_logic
            .host_object_and_health_events_mut(structure_id)
            .expect("structure");
        let _ = structure.take_damage(400.0, 0, health_events);
        assert!(
            structure.health.current + 0.01 < structure.health.maximum,
            "structure must be damaged before repair"
        );
    }
    let before = game_logic
        .host_object(structure_id)
        .expect("structure")
        .health
        .current;

    assert_eq!(game_logic.repair_residual_structure_commands(), 0);
    assert!(game_logic.repair_residual_structure_commands() == 0
        || game_logic.repair_residual_structure_heals() == 0);

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Repair { target_id: structure_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![dozer_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic.repair_residual_structure_commands(),
        1,
        "successful Repair command must record honesty"
    );
    assert_eq!(
        game_logic.host_object(dozer_id).expect("dozer").dozer_tasks.requests[1].target,
        Some(structure_id)
    );

    // Several logic frames: HP must increase over time.
    for _ in 0..30 {
        drive_dozer_frame(&mut game_logic, &[dozer_id, structure_id]);
    }

    let after = game_logic
        .host_object(structure_id)
        .expect("structure")
        .health
        .current;
    assert!(
        after > before,
        "dozer Repair must restore structure HP over time (before={before}, after={after})"
    );
    assert!(
        game_logic.repair_residual_structure_heals() > 0,
        "must record structure heal honesty ticks"
    );
    assert!(
        game_logic.repair_residual_structure_commands() > 0
        && game_logic.repair_residual_structure_heals() > 0,
        "structure repair residual honesty path"
    );
    assert!((game_logic.repair_residual_structure_commands() > 0
        && game_logic.repair_residual_structure_heals() > 0)
        || game_logic.repair_residual_vehicle_heals() > 0, "combined repair honesty");
}

#[test]
fn dozer_structure_repair_residual_walk_into_range_recovers_hp() {
    let mut game_logic = admitted_dozer_world();

    // DozerAIUpdate.cpp:44/320–322 uses bounding-sphere distance with
    // MIN_ACTION_TOLERANCE=70, not the UI interaction range. Start well outside.

    let dozer_id = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(200.0, 0.0, 0.0))
        .expect("dozer");
    let structure_id = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("structure");

    {
        let (structure, health_events) = game_logic
            .host_object_and_health_events_mut(structure_id)
            .expect("structure");
        // This regression is about the selected dozer's Repair order.  Disable
        // the independent BaseRegenerateUpdate fixture module so autonomous
        // structure regeneration cannot masquerade as an in-range repair tick.
        structure.base_regenerate = None;
        let _ = structure.take_damage(300.0, 0, health_events);
    }
    let before = game_logic
        .host_object(structure_id)
        .expect("structure")
        .health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Repair {
            target_id: structure_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![dozer_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic.host_object(dozer_id).expect("dozer").dozer_tasks.requests[1].target,
        Some(structure_id)
    );
    // Must not heal while still out of range on first short step.
    game_logic.update();
    let mid = game_logic
        .host_object(structure_id)
        .expect("structure")
        .health
        .current;
    assert_eq!(
        mid, before,
        "a still-distant dozer must not heal on its first step"
    );

    let mut recovered = false;
    for _ in 0..900 {
        game_logic.update();
        if game_logic
            .host_object(structure_id)
            .map(|s| s.health.current > before + 0.5)
            .unwrap_or(false)
        {
            recovered = true;
            break;
        }
    }
    let dozer_after_walk = game_logic.host_object(dozer_id).expect("dozer after walk");
    assert!(
        recovered,
        "dozer must walk into repair range and restore structure HP; pos={:?}, state={:?}, target={:?}, moving={}, path_index={}, path_len={}, movement_target={:?}",
        dozer_after_walk.get_position(),
        dozer_after_walk.ai_state(),
        dozer_after_walk.target,
        dozer_after_walk.status.moving,
        dozer_after_walk.movement.path.cursor_ordinal(&dozer_after_walk.movement.path_cursor),
        dozer_after_walk.movement.path.len(),
        dozer_after_walk.movement.target_position,
    );
    assert!(
        game_logic.repair_residual_structure_commands() > 0
        && game_logic.repair_residual_structure_heals() > 0,
        "walk-in repair residual honesty (commands={}, heals={})",
        game_logic.repair_residual_structure_commands(),
        game_logic.repair_residual_structure_heals(),
    );

    // The REPAIR task stays current through the approach (DozerAIUpdate.cpp
    // keeps m_currentTask until internalTaskComplete).
    let dozer = game_logic.host_object(dozer_id).expect("dozer");
    assert_eq!(
        dozer.dozer_tasks.current,
        generals_sim::dozer::DozerTask::Repair
    );
}

#[test]
fn war_factory_vehicle_repair_residual_recovers_hp() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let mut war_factory_tpl = crate::game_logic::ThingTemplate::new("China_WarFactory");
    war_factory_tpl.repair_dock_frames_for_full_heal = Some(150.0);
    war_factory_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        // C++ ActionManager::canGetRepairedAt (ActionManager.cpp:159-163):
        // a ground vehicle may only GetRepaired at KINDOF_REPAIR_PAD — the
        // FS_WARFACTORY token alone does not authorize the service dock.
        .add_kind_of(KindOf::RepairPad)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(2000.0)
        .set_cost(2000, -2);
    game_logic
        .templates
        .insert("China_WarFactory".to_string(), war_factory_tpl);

    let war_factory_id = game_logic
        .create_object("China_WarFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("war factory");
    {
        let wf = game_logic.host_object(war_factory_id).expect("wf");
        assert_eq!(
            wf.building_data.as_ref().map(|b| b.building_type),
            Some(BuildingType::WarFactory)
        );
    }

    let vehicle_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(6.0, 0.0, 0.0))
        .expect("vehicle");
    {
        let (vehicle, health_events) = game_logic
            .host_object_and_health_events_mut(vehicle_id)
            .expect("vehicle");
        let _ = vehicle.take_damage(120.0, 0, health_events);
    }
    let before = game_logic
        .host_object(vehicle_id)
        .expect("vehicle")
        .health
        .current;

    assert!(game_logic.repair_residual_vehicle_heals() == 0);

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::GetRepaired {
            target_id: war_factory_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![vehicle_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    {
        let vehicle = game_logic.host_object(vehicle_id).expect("vehicle");
        assert_eq!(
            vehicle.ai_state(),
            AIState::SeekingRepair,
            "WarFactory must accept GetRepaired for vehicles"
        );
        assert_eq!(vehicle.target, Some(war_factory_id));
    }
    // Live-clock stamp for the dock heal window (C++ sole-benefactor
    // expiration semantics refuse frame-0 healers).
    game_logic.frame = 1;

    for _ in 0..30 {
        game_logic
            .update_ai(&[war_factory_id, vehicle_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let after = game_logic
        .host_object(vehicle_id)
        .expect("vehicle")
        .health
        .current;
    assert!(
        after > before,
        "WarFactory vehicle repair residual must restore HP (before={before}, after={after})"
    );
    assert!(
        game_logic.repair_residual_vehicle_heals() > 0,
        "must record vehicle heal honesty"
    );
    assert!(
        game_logic.repair_residual_vehicle_heals() > 0,
        "vehicle repair residual honesty"
    );
}

#[test]
fn ambulance_auto_heal_residual_recovers_infantry_hp() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut ambulance_tpl = crate::game_logic::ThingTemplate::new("AmericaVehicleMedic");
    ambulance_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0)
        .set_cost(600, 0);
    game_logic
        .templates
        .insert("AmericaVehicleMedic".to_string(), ambulance_tpl);

    let ambulance_id = game_logic
        .create_object("AmericaVehicleMedic", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("infantry");

    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry");
        let _ = infantry.take_damage(40.0, 0, health_events);
        assert!(
            infantry.health.current + 0.01 < infantry.health.maximum,
            "infantry must be damaged before ambulance heal"
        );
    }
    let before = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .health
        .current;

    assert_eq!(game_logic.heal_residual_ambulance_heals(), 0);
    assert!(game_logic.heal_residual_ambulance_heals() == 0);
    assert!(game_logic.heal_residual_ambulance_heals() == 0
        && game_logic.heal_residual_heal_pad_heals() == 0);

    // Live-clock stamp: the C++-faithful sole-benefactor gate
    // (Object.cpp:1905 `now > m_soleHealingBenefactorExpirationFrame`)
    // refuses frame-0 healers, so the fixture clock must sit past frame 0.
    game_logic.frame = 1;
    // Several logic frames of residual AutoHeal (no command required — StartsActive).
    for _ in 0..30 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }

    let after = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .health
        .current;
    assert!(
        after > before,
        "ambulance AutoHeal residual must restore infantry HP (before={before}, after={after})"
    );
    assert!(
        game_logic.heal_residual_ambulance_heals() > 0,
        "must record ambulance heal honesty ticks"
    );
    assert!(
        game_logic.heal_residual_ambulance_heals() > 0,
        "ambulance heal residual honesty path"
    );
    assert!(game_logic.heal_residual_ambulance_heals() > 0
        || game_logic.heal_residual_heal_pad_heals() > 0, "combined heal honesty");

    // Ambulance itself still present (not self-healed as infantry residual).
    assert!(
        game_logic
            .host_object(ambulance_id)
            .map(|a| a.is_alive())
            .unwrap_or(false),
        "ambulance must remain alive"
    );
}

#[test]
fn ambulance_auto_heal_residual_out_of_range_then_in_range() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut ambulance_tpl = crate::game_logic::ThingTemplate::new("USA_Ambulance");
    ambulance_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0)
        .set_cost(600, 0);
    game_logic
        .templates
        .insert("USA_Ambulance".to_string(), ambulance_tpl);

    let _ambulance_id = game_logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(200.0, 0.0, 0.0))
        .expect("infantry");
    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry");
        let _ = infantry.take_damage(30.0, 0, health_events);
    }
    let before = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .health
        .current;

    // Out of residual radius (100): no heal.
    for _ in 0..15 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }
    let mid = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .health
        .current;
    assert!(
        (mid - before).abs() < 0.01,
        "out-of-range infantry must not receive ambulance heal"
    );
    assert!(game_logic.heal_residual_ambulance_heals() == 0);

    // Move into radius.
    {
        let (infantry, fixture_partition_infantry) = game_logic
            .host_object_and_partition_mut(infantry_id)
            .expect("infantry");
        infantry.set_position_with_partition_owner(
            Vec3::new(30.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_infantry,
        );
    }
    // Live-clock stamp past frame 0 (C++ sole-benefactor expiration gate).
    game_logic.frame = 1;
    for _ in 0..30 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }
    let after = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .health
        .current;
    assert!(
        after > before,
        "in-range infantry must recover HP from ambulance residual"
    );
    assert!(game_logic.heal_residual_ambulance_heals() > 0);
}

#[test]
fn ambulance_auto_heal_residual_skips_enemy_infantry() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut ambulance_tpl = crate::game_logic::ThingTemplate::new("AmericaVehicleMedic");
    ambulance_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0)
        .set_cost(600, 0);
    game_logic
        .templates
        .insert("AmericaVehicleMedic".to_string(), ambulance_tpl);

    let _ambulance_id = game_logic
        .create_object("AmericaVehicleMedic", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy infantry");
    {
        let (enemy, health_events) = game_logic
            .host_object_and_health_events_mut(enemy_id)
            .expect("enemy");
        let _ = enemy.take_damage(40.0, 0, health_events);
    }
    let before = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .health
        .current;

    for _ in 0..30 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }
    let after = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .health
        .current;
    assert!(
        (after - before).abs() < 0.01,
        "enemy infantry must not be healed by USA ambulance residual"
    );
    assert!(game_logic.heal_residual_ambulance_heals() == 0);
}

#[test]
fn propaganda_tower_residual_recovers_hp_and_sets_enthusiastic() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    let tower_id = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(30.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );

    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(40.0, 0, health_events);
        assert!(
            unit.health.current + 0.01 < unit.health.maximum,
            "unit must be damaged before propaganda heal"
        );
        assert!(!unit.weapon_bonus_enthusiastic);
        assert!(!unit.weapon_bonus_subliminal);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .health
        .current;

    assert_eq!(game_logic.propaganda_residual_heals(), 0);
    assert_eq!(game_logic.propaganda_residual_buffs(), 0);
    assert!(game_logic.propaganda_residual_heals() == 0
        && game_logic.propaganda_residual_buffs() == 0);

    // Several logic frames of residual pulse (no command — continuous AoE).
    // C++ attemptHealingFromSoleBenefactor needs now > expiration (0) to claim;
    // frame 60 is also the first scan for a tower present since frame zero.
    game_logic.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }

    let unit = game_logic.host_object(unit_id).expect("unit");
    assert!(
        unit.health.current > before,
        "propaganda residual must restore HP (before={before}, after={})",
        unit.health.current
    );
    assert!(
        unit.weapon_bonus_enthusiastic,
        "in-range unit must receive ENTHUSIASTIC residual buff"
    );
    assert!(
        !unit.weapon_bonus_subliminal,
        "base tower without upgrade must not grant SUBLIMINAL"
    );
    assert!(
        game_logic.propaganda_residual_heals() > 0,
        "must record propaganda heal honesty ticks"
    );
    assert!(
        game_logic.propaganda_residual_buffs() > 0,
        "must record propaganda buff honesty ticks"
    );
    assert!(game_logic.propaganda_residual_heals() > 0);
    assert!(game_logic.propaganda_residual_buffs() > 0);
    assert!(game_logic.propaganda_residual_heals() > 0
        || game_logic.propaganda_residual_buffs() > 0);

    assert!(
        game_logic
            .host_object(tower_id)
            .map(|t| t.is_alive())
            .unwrap_or(false),
        "tower must remain alive"
    );
}

#[test]
fn propaganda_two_towers_heal_through_sole_benefactor_claim() {
    // C++ PropagandaTowerBehavior.cpp:313 attemptHealingFromSoleBenefactor
    // (amount, tower, scanDelay) + Object.cpp:1883-1910: the first tower to
    // reach the unit claims it; the second cannot heal until the claim expires.
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);
    let a = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower a");
    let b = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(60.0, 0.0, 0.0))
        .expect("tower b");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(30.0, 0.0, 0.0))
        .expect("unit");
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(60.0, 0, health_events);
    }
    let before = game_logic.host_object(unit_id).unwrap().health.current;
    // C++ attemptHealingFromSoleBenefactor needs now > expiration (0) to claim;
    // frame 60 is also the first scan for a tower present since frame zero.
    game_logic.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    let unit = game_logic.host_object(unit_id).unwrap();
    let claimant = unit.sole_healing_benefactor;
    assert!(
        claimant == Some(a) || claimant == Some(b),
        "propaganda heal must claim a tower as sole benefactor, got {claimant:?}"
    );
    assert!(unit.sole_healing_benefactor_expiration_frame > 0);
    let one_frame = unit.health.current - before;
    let max_hp = unit.health.maximum.max(unit.max_health);
    let single = crate::game_logic::host_propaganda::propaganda_heal_amount(
        max_hp,
        false,
        1.0 / 30.0,
    );
    assert!(one_frame > 0.0);
    assert!(
        (one_frame - single).abs() < 1e-3,
        "two towers must not stack: healed {one_frame}, single-tower {single}"
    );
}

#[test]
fn propaganda_tower_residual_out_of_range_then_in_range() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    let _tower_id = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(250.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(30.0, 0, health_events);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .health
        .current;

    // Out of residual radius (150): no heal / no buff.
    game_logic.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..15 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            (unit.health.current - before).abs() < 0.01,
            "out-of-range unit must not receive propaganda heal"
        );
        assert!(!unit.weapon_bonus_enthusiastic);
    }
    assert!(game_logic.propaganda_residual_heals() == 0
        && game_logic.propaganda_residual_buffs() == 0);

    // Move into radius — membership waits for the next 2s scan.
    {
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(unit_id)
            .expect("unit");
        unit.set_position_with_partition_owner(
            Vec3::new(40.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
    }
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            !unit.weapon_bonus_enthusiastic,
            "enter waits for next scan (C++ m_scanDelayInFrames)"
        );
    }
    game_logic.frame = game_logic.frame.saturating_add(
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES,
    );
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            unit.health.current > before,
            "in-range unit must recover HP from propaganda residual"
        );
        assert!(unit.weapon_bonus_enthusiastic);
    }
    assert!(game_logic.propaganda_residual_heals() > 0
        || game_logic.propaganda_residual_buffs() > 0);

    // Leave radius: buff sticks until the next scan.
    {
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(unit_id)
            .expect("unit");
        unit.set_position_with_partition_owner(
            Vec3::new(300.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
    }
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            unit.weapon_bonus_enthusiastic,
            "leave keeps ENTHUSIASTIC until next scan"
        );
    }
    game_logic.frame = game_logic.frame.saturating_add(
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES,
    );
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            !unit.weapon_bonus_enthusiastic,
            "next scan after leave must clear ENTHUSIASTIC"
        );
        assert!(!unit.weapon_bonus_subliminal);
    }
}

#[test]
fn propaganda_tower_residual_skips_enemy_units() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    let _tower_id = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy");
    {
        let (enemy, health_events) = game_logic
            .host_object_and_health_events_mut(enemy_id)
            .expect("enemy");
        let _ = enemy.take_damage(40.0, 0, health_events);
    }
    let before = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .health
        .current;

    game_logic.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    let enemy = game_logic.host_object(enemy_id).expect("enemy");
    assert!(
        (enemy.health.current - before).abs() < 0.01,
        "enemy unit must not be healed by China speaker tower residual"
    );
    assert!(!enemy.weapon_bonus_enthusiastic);
    assert!(game_logic.propaganda_residual_heals() == 0
        && game_logic.propaganda_residual_buffs() == 0);
}

#[test]
fn propaganda_tower_residual_subliminal_upgrade_buff_and_faster_heal() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    // C++ PropagandaTowerBehavior::effectLogic:275 reads
    // getControllingPlayer()->hasUpgradeComplete(m_upgradeRequired): the
    // subliminal upgrade lives on the tower's controlling PLAYER (owner + team
    // provenance), never on the tower object, so the fixture registers the
    // China player, completes the upgrade there, and owner-stamps the tower.
    ensure_test_player_for_team(&mut game_logic, Team::China);
    {
        let player = game_logic.get_player_mut(1).expect("china player");
        player.completed_upgrades.insert(
            crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING.to_string(),
        );
    }
    let tower_id = game_logic
        .create_object_for_player("ChinaSpeakerTower", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");

    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(40.0, 0, health_events);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .health
        .current;

    // A scan grants the buff immediately; advance past frame zero so the
    // sole healing benefactor can claim the recipient as well.
    game_logic.frame = game_logic.frame.saturating_add(
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES,
    );
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }

    let unit = game_logic.host_object(unit_id).expect("unit");
    assert!(unit.weapon_bonus_enthusiastic);
    assert!(
        unit.weapon_bonus_subliminal,
        "upgraded tower must grant SUBLIMINAL residual buff"
    );
    // 4% of max (80) per second * 1s = ~3.2 HP; base would be ~1.6.
    assert!(
        unit.health.current > before + 2.5,
        "upgraded heal rate residual should exceed base (before={before}, after={})",
        unit.health.current
    );
    assert!(game_logic.propaganda_residual_heals() > 0
        || game_logic.propaganda_residual_buffs() > 0);
}

#[test]
fn propaganda_tower_name_residual_helix_propaganda_heals() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaHelixPropagandaTower");
    tower_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0)
        .set_cost(0, 0);
    game_logic
        .templates
        .insert("ChinaHelixPropagandaTower".to_string(), tower_tpl);

    let _tower_id = game_logic
        .create_object(
            "ChinaHelixPropagandaTower",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("helix prop tower");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(25.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(30.0, 0, health_events);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .health
        .current;

    // C++ attemptHealingFromSoleBenefactor needs now > expiration (0) to claim;
    // frame 60 is also the first scan for a tower present since frame zero.
    game_logic.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    let unit = game_logic.host_object(unit_id).expect("unit");
    assert!(unit.health.current > before);
    assert!(unit.weapon_bonus_enthusiastic);
    assert!(game_logic.propaganda_residual_heals() > 0
        || game_logic.propaganda_residual_buffs() > 0);
}

#[test]
fn heal_pad_seeking_healing_residual_recovers_infantry_hp() {
    let _env_guard = host_state_residual_test_env_lock();

    // Host-state residual honesty without shadow writeback: authority
    // channels default off on the fresh GameLogic context.

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_heal_pad_template(&mut game_logic);

    let heal_pad_id = game_logic
        .create_object("TestHealPad", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("heal pad");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(5.0, 0.0, 0.0))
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
        .health
        .current;

    assert!(game_logic.heal_residual_heal_pad_heals() == 0);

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
        assert_eq!(infantry.ai_state(), AIState::SeekingHealing);
        assert_eq!(infantry.target, Some(heal_pad_id));
    }

    for _ in 0..30 {
        game_logic
            .update_ai(&[heal_pad_id, infantry_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let after = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .health
        .current;
    assert!(
        after > before,
        "HealPad SeekingHealing residual must restore infantry HP (before={before}, after={after})"
    );
    assert!(
        game_logic.heal_residual_heal_pad_heals() > 0,
        "must record heal-pad honesty ticks"
    );
    assert!(game_logic.heal_residual_heal_pad_heals() > 0);
    assert!(game_logic.heal_residual_ambulance_heals() > 0
        || game_logic.heal_residual_heal_pad_heals() > 0);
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
    service_pad.repair_dock_frames_for_full_heal = Some(150.0);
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
        .templates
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
            .building_data = Some(BuildingData::new(BuildingType::RepairPad));
    }
    {
        // Keep the service command test independent of a coupled GameWorld
        // damage writeback: command authority observes this host HP directly.
        let tank = game_logic.host_object_mut(tank_id).expect("tank");
        tank.health.current = (tank.health.maximum - 80.0).max(1.0);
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
    assert_ne!(tank.target, Some(same_faction_enemy_pad));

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
    assert_eq!(tank.target, Some(cross_faction_ally_pad));

    // Revalidate while moving/docked: a captured or reassigned repair pad may
    // no longer service this tank even if its original RMB was legal.
    assert!(game_logic.transfer_object_to_player(cross_faction_ally_pad, 1).unwrap());
    game_logic
        .update_ai(&[tank_id, cross_faction_ally_pad], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let tank = game_logic
        .host_object(tank_id)
        .expect("tank after owner change");
    assert_ne!(tank.target, Some(cross_faction_ally_pad));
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
    assert_ne!(vehicle.target, Some(non_repair_structure));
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
    assert_ne!(vehicle.target, Some(repair_pad_id));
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
    assert_eq!(infantry.ai_state(), AIState::SeekingHealing);
    assert_ne!(vehicle.ai_state(), AIState::SeekingHealing);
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
    assert_ne!(infantry.ai_state(), AIState::SeekingHealing);
    assert_ne!(infantry.target, Some(non_heal_structure));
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
    assert_ne!(infantry.ai_state(), AIState::SeekingHealing);
    assert_ne!(infantry.target, Some(heal_pad_id));
}

#[test]
fn special_ability_state_without_pending_order_resets_to_idle() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let actor_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("actor should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(3.0, 0.0, 0.0))
        .expect("target should be created");

    {
        let ai_entry_frame = game_logic.frame;
        let actor = game_logic
            .host_object_mut(actor_id)
            .expect("actor should exist");
        actor.target = Some(target_id);
        actor.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic
        .update_ai(&[actor_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let actor = game_logic
        .host_object(actor_id)
        .expect("actor should exist");
    assert_eq!(actor.ai_state(), AIState::Idle);
    assert!(actor.target.is_none());
}

#[test]
fn build_command_rejects_non_worker_constructor() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tank should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DozerConstruct {
            template_name: "TestBuilding".to_string(),
            location: Vec3::new(20.0, 0.0, 20.0),
            orientation: 0.0,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let created_structures = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name == "TestBuilding")
        .count();
    assert_eq!(created_structures, 0);

    let tank = game_logic.host_object(tank_id).expect("tank should exist");
    assert_ne!(tank.ai_state(), AIState::Constructing);
}

#[test]
fn dozer_line_ordinary_scaffolds_use_one_constructor_in_selection_order() {
    let mut game_logic = GameLogic::new();
    super::line_build_tests::admit_retail_line_build_rules(&mut game_logic);
    // C++ BuildAssistant::buildObjectLineNow tiles the line at
    // majorRadius*2 (BuildAssistant.cpp:441) and pre-checks each tile with
    // isLocationLegalToBuild during tiling (BuildAssistant.cpp:1173-1181);
    // buildObjectNow then places each tile with NO legality re-check. The
    // spacing/overlap contract under test is therefore geometry-driven, and
    // every retail structure template authors Geometry rows — author the
    // 10wu footprint so tiles sit at majorRadius*2 = 20wu, exactly touching
    // (dist 20 is NOT < place_r 10 + neighbour r 10), C++ isLocationClearOfObjects.
    // The constructor is an authored Dozer (DozerAIUpdate + Locomotor).
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    game_logic.admit_default_locomotors_if_unadmitted();
    crate::fixture_content::admit_fixture_objects(
        &mut game_logic,
        &[
            crate::fixture_content::FixtureObject::new("TestDozer")
                .kind_of("VEHICLE SELECTABLE DOZER SCORE")
                .health(300.0)
                .build_cost(1000)
                .field("Locomotor = SET_NORMAL AmericaVehicleDozerLocomotor")
                .dozer(),
            crate::fixture_content::FixtureObject::new("TestBuilding")
                .kind_of("STRUCTURE SELECTABLE")
                .health(1200.0)
                .build_cost(500)
                .field("Geometry = CYLINDER\n GeometryIsSmall = No\n GeometryHeight = 20\n GeometryMajorRadius = 10\n GeometryMinorRadius = 10\nEnd"),
        ],
    );

    // place_line_build_segment enforces the C++ exact-controller ownership
    // (builder.owner == issuing player), so the fixtures must spawn with the
    // player binding instead of faction-only ownerless spawns.
    let dozer_a = game_logic
        .create_object_for_player("TestDozer", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("dozer A should be created");
    let dozer_b = game_logic
        .create_object_for_player("TestDozer", 0, Vec3::new(-100.0, 0.0, 100.0))
        .expect("dozer B should be created");

    super::line_build_tests::admit_constructor_commands(
        &mut game_logic,
        dozer_a,
        "OrdinaryLineScaffoldOwner61",
        "TestBuilding",
    );
    let funds_before = game_logic.get_player(0).unwrap().resources.supplies;
    let start = Vec3::new(10.0, 0.0, 10.0);
    let end = Vec3::new(30.0, 0.0, 10.0);
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DozerConstructLine {
            template_name: "TestBuilding".to_string(),
            start,
            end,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![dozer_a, dozer_b],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let dozer_a_state = game_logic
        .host_object(dozer_a)
        .expect("dozer A should exist");
    let dozer_b_state = game_logic
        .host_object(dozer_b)
        .expect("dozer B should exist");
    // C++ reuses the first selected constructor for every ordinary tile.
    // Each construct retargets it; no task is assigned to the second worker.
    assert_eq!(dozer_b_state.ai_state(), AIState::Idle);

    assert!(dozer_b_state.movement.target_position.is_none());
    assert!(dozer_b_state.dozer_task_build_target().is_none());
    let mut tiles = game_logic
        .host_objects()
        .registered_values()
        .filter(|object| object.template_name == "TestBuilding")
        .collect::<Vec<_>>();
    tiles.sort_by(|a, b| a.get_position().x.total_cmp(&b.get_position().x));
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].get_position(), start);
    assert_eq!(tiles[1].get_position(), end);
    assert_eq!(dozer_a_state.dozer_task_build_target(), Some(tiles[1].id));
    for tile in tiles {
        assert!(tile.status.under_construction);
        assert_eq!(tile.health.current, 1.0);
        assert_eq!(tile.construction_percent, 0.0);
        assert_eq!(tile.builder_id, Some(dozer_a));
        assert_eq!(tile.producer_id, Some(dozer_a));
    }
    assert_eq!(
        game_logic.get_player(0).unwrap().resources.supplies,
        funds_before - 2 * 500
    );

    let created_structures = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name == "TestBuilding")
        .count();
    assert_eq!(created_structures, 2);
}

#[test]
fn hijack_transfers_vehicle_and_updates_team_color() {
    let mut game_logic = GameLogic::new();

    // C++ hijack authority keys on the authored
    // ConvertToHijackedVehicleCrateCollide module, never the object name.  This
    // chain fixture deliberately uses a non-hijacker template spelling.
    admit_test_infiltrator(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    let hijacker_id = game_logic
        .create_object("TestInfiltrator", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // The hijacker walks its Locomotor to the vehicle before C++ HijackerUpdate
    // can take it, so advance real frames until the hijack lands.
    for _ in 0..180 {
        game_logic.frame += 1;
        game_logic.update_movement_for_test(&[hijacker_id, target_id], 1.0 / 30.0);
        game_logic
            .update_ai(&[hijacker_id, target_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        if game_logic
            .host_object(target_id)
            .is_some_and(|target| target.status.hijacked)
        {
            break;
        }
    }

    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(target.team, Team::USA);
    assert_eq!(target.team_color, Team::USA.get_color());
    assert!(
        target.status.hijacked,
        "hijack residual must set OBJECT_STATUS_HIJACKED"
    );
    assert!(target.is_hijacked(), "hijack residual is_hijacked helper");
    assert_eq!(game_logic.car_bomb_residual().hijacks, 1, "hijack counter");
    assert_eq!(
        game_logic.car_bomb_residual().hijacks,
        1,
        "hijack honesty counter"
    );

    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert!(
        hijacker.status.destroyed,
        "hijacker infantry consumed after steal"
    );
}

#[test]
fn hijack_rejects_already_hijacked_vehicle() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_slice78_hijacker_template(&mut game_logic);

    let hijacker_id = game_logic
        .create_object("Slice78Hijacker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
        .expect("target should be created");
    let frame = game_logic.frame;
    {
        let (target, fixture_partition_target) = game_logic
            .host_object_and_partition_mut(target_id)
            .expect("target should exist");
        target.apply_hijacked_from_with_partition_owner(
            None,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            fixture_partition_target,
        );
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target.team,
        Team::GLA,
        "already-hijacked vehicle must not re-transfer"
    );
    assert_eq!(game_logic.car_bomb_residual().hijacks, 0);
    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert!(
        !hijacker.status.destroyed,
        "failed re-hijack must not consume infantry"
    );
}

#[test]
fn hijack_command_applies_only_after_unit_reaches_target() {
    let mut game_logic = GameLogic::new();

    admit_test_infiltrator(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    let hijacker_id = game_logic
        .create_object("TestInfiltrator", Team::USA, Vec3::new(150.0, 0.0, 0.0))
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let target_after_command = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_command.team,
        Team::GLA,
        "hijack should not transfer target immediately on command issue"
    );

    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    let target_after_far_update = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_far_update.team,
        Team::GLA,
        "hijack should stay pending while hijacker is out of range"
    );

    {
        let ai_entry_frame = game_logic.frame;
        let (hijacker, fixture_partition_hijacker) = game_logic
            .host_object_and_partition_mut(hijacker_id)
            .expect("hijacker should exist");
        hijacker.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_hijacker,
        );
        hijacker.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        hijacker.target = Some(target_id);
    }
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target_after_contact = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(target_after_contact.team, Team::USA);

    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert!(hijacker.status.destroyed);
}

#[test]
fn sabotage_command_applies_only_after_unit_reaches_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_saboteur_template(&mut game_logic);
    ensure_test_power_plant_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    game_logic.get_player_mut(0).unwrap().add_radar(false);

    let saboteur_id = game_logic
        .create_object("GLAInfantrySaboteur", Team::GLA, Vec3::new(150.0, 0.0, 0.0))
        .expect("saboteur should be created");
    let target_id = game_logic
        .create_object("AmericaPowerPlant", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![saboteur_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // Not yet: out of range.
    assert_eq!(game_logic.saboteur.power_plants, 0);
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::USA)
            .map(|p| p.power_sabotaged_till_frame)
            .unwrap_or(0),
        0
    );

    game_logic
        .update_ai(&[saboteur_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(game_logic.saboteur.power_plants, 0);

    {
        let ai_entry_frame = game_logic.frame;
        let (saboteur, fixture_partition_saboteur) = game_logic
            .host_object_and_partition_mut(saboteur_id)
            .expect("saboteur should exist");
        saboteur.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_saboteur,
        );
        saboteur.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        saboteur.target = Some(target_id);
    }
    game_logic.frame = 30;
    game_logic
        .update_ai(&[saboteur_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    assert!(
        game_logic.saboteur.power_plants >= 1,
        "power sabotage residual must apply on reach"
    );
    let until = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.power_sabotaged_till_frame)
        .unwrap_or(0);
    assert!(
        until > 30,
        "power_sabotaged_till_frame must be set (until={until})"
    );
    assert!(
        !game_logic.get_player(0).unwrap().has_radar(),
        "sabotage contact restricts radar before any resource or player update"
    );
    // Saboteur consumed residual.
    let sab_alive = game_logic
        .host_object(saboteur_id)
        .map(|s| s.is_alive() && !s.status.destroyed)
        .unwrap_or(false);
    assert!(!sab_alive, "saboteur must be consumed on success");
}

#[test]
fn sabotage_command_rejects_non_structure_targets() {
    let mut game_logic = GameLogic::new();
    ensure_test_saboteur_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    let saboteur_id = game_logic
        .create_object("GLAInfantrySaboteur", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("saboteur should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![saboteur_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let saboteur = game_logic
        .host_object(saboteur_id)
        .expect("saboteur should exist");
    assert_ne!(saboteur.ai_state(), AIState::SpecialAbility);
    assert_ne!(saboteur.target, Some(target_id));
}

#[test]
fn saboteur_military_factory_residual_disables_production() {
    let mut game_logic = GameLogic::new();
    ensure_test_saboteur_template(&mut game_logic);
    ensure_test_war_factory_template(&mut game_logic);

    let saboteur_id = game_logic
        .create_object("GLAInfantrySaboteur", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("saboteur");
    let target_id = game_logic
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("factory");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![saboteur_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.frame;
        let (s, fixture_partition_s) = game_logic
            .host_object_and_partition_mut(saboteur_id)
            .unwrap();
        s.set_position_with_partition_owner(
            Vec3::new(1.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_s,
        );
        s.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        s.target = Some(target_id);
    }
    game_logic.frame = 10;
    game_logic
        .update_ai(&[saboteur_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    assert!(
        game_logic.saboteur.military_disables >= 1,
        "military factory sabotage counter"
    );
    let factory = game_logic.host_object(target_id).expect("factory");
    assert!(
        factory.is_hacked_disabled() || factory.status.disabled_hacked,
        "factory must be DISABLED_HACKED residual"
    );
    assert!(
        factory.status.disabled_hacked_until_frame > 10,
        "disable timer residual"
    );
}

#[test]
fn sabotage_command_rejects_non_saboteur_units() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_power_plant_template(&mut game_logic);

    let tank_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("tank");
    let target_id = game_logic
        .create_object("AmericaPowerPlant", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("plant");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    let tank = game_logic.host_object(tank_id).expect("tank");
    assert_ne!(tank.ai_state(), AIState::SpecialAbility);
    assert_eq!(game_logic.saboteur.sabotages, 0);
}

#[test]
fn snipe_vehicle_command_applies_only_after_unit_reaches_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let sniper_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(300.0, 0.0, 0.0))
        .expect("sniper should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    let initial_health = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::SnipeVehicle { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![sniper_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let target_after_command = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_command.health.current, initial_health,
        "snipe should not apply immediately on command issue"
    );
    assert!(
        !target_after_command.is_unmanned(),
        "vehicle must remain manned until sniper resolves"
    );

    game_logic
        .update_ai(&[sniper_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    let target_after_far_update = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_far_update.health.current, initial_health,
        "snipe should be pending while sniper is out of KILLPILOT range"
    );
    assert!(!target_after_far_update.is_unmanned());

    {
        let ai_entry_frame = game_logic.frame;
        let (sniper, fixture_partition_sniper) = game_logic
            .host_object_and_partition_mut(sniper_id)
            .expect("sniper should exist");
        // C++ MSG_DO_WEAPON_AT_OBJECT uses GLAJarmenKellVehiclePilotSniperRifle
        // AttackRange 225, not contact radii+4.
        sniper.set_position_with_partition_owner(
            Vec3::new(200.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_sniper,
        );
        sniper.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sniper.target = Some(target_id);
    }
    game_logic
        .update_ai(&[sniper_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target_after_contact = game_logic
        .host_object(target_id)
        .expect("target should exist");
    // C++ DAMAGE_KILLPILOT residual: no HP damage; vehicle unmanned + Neutral.
    assert_eq!(
        target_after_contact.health.current, initial_health,
        "kill-pilot residual must not damage vehicle HP"
    );
    assert!(
        target_after_contact.is_unmanned(),
        "snipe must leave vehicle unmanned"
    );
    assert_eq!(
        target_after_contact.team,
        Team::Neutral,
        "sniped vehicle becomes Neutral (gray/unowned)"
    );
    assert!(
        !target_after_contact.can_move(),
        "unmanned vehicle cannot move"
    );
    assert!(
        game_logic.hero_abilities().snipe_kills >= 1,
        "snipe counter must increment"
    );
}

#[test]
fn retail_pilot_metadata_drives_starting_veteran_and_same_owner_recrew() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::VeterancyLevel;

    fn selected_object_source(text: &str, name: &str) -> String {
        let lines = text.lines().collect::<Vec<_>>();
        let header = |line: &str| {
            let mut words = line.split(';').next().unwrap_or("").split_whitespace();
            let kind = words.next()?;
            let name = words.next()?;
            (["Object", "ChildObject", "ObjectReskin"].contains(&kind) && name != "=")
                .then_some(name.to_string())
        };
        let start = lines
            .iter()
            .position(|line| header(line).as_deref() == Some(name))
            .expect("actual retail Object declaration");
        let end = (start + 1..lines.len())
            .find(|&index| header(lines[index]).is_some())
            .unwrap_or(lines.len());
        format!("{}\n", lines[start..end].join("\n"))
    }

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // CPP VeterancyCrateCollide requires the receiving vehicle's authored
    // IsTrainable fact; the generic TestTank fixture deliberately omits it.
    game_logic
        .templates
        .get_mut("TestTank")
        .expect("TestTank definition")
        .is_trainable = true;

    game_logic.add_player(Player::new(0, Team::USA, "USA 0", true));
    game_logic.add_player(Player::new(1, Team::USA, "USA 1", true));

    let mut files = crate::fixture_content::retail_archive();
    let source = crate::fixture_content::read_retail_ini(&mut files, "Object/AmericaInfantry.ini");
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&source, "AmericaInfantry.ini")
        .expect("parse retail America infantry");
    let pilot_tpl = GameLogic::build_template_from_object_definition(
        "AmericaInfantryPilot",
        parser
            .get_definition("AmericaInfantryPilot")
            .expect("retail pilot definition"),
        None,
    );
    let metadata = pilot_tpl
        .veterancy_crate_collide
        .expect("retail IsPilot metadata");
    assert!(metadata.supports_pilot_recrew());
    assert_eq!(
        metadata.pilot_starting_level(),
        Some(VeterancyLevel::Veteran)
    );
    game_logic.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([
            ("AmericaInfantryPilot.ini".into(), selected_object_source(&source, "AmericaInfantryPilot")),
            ("pilot-companion-fixtures.ini".into(), "Object TestTank\nKindOf = VEHICLE SELECTABLE SCORE\nIsTrainable = Yes\nBuildCost = 600\nTransportSlotCount = 3\nBody = ActiveBody TankBody\nMaxHealth = 250\nInitialHealth = 250\nEnd\nEnd\nObject AmericaInfantryPilotNameOnly\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody NameBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n".into()),
        ]).unwrap(),
    ).unwrap();

    let pilot_id = game_logic
        .create_object_for_player("AmericaInfantryPilot", 0, Vec3::new(2.0, 0.0, 0.0))
        .expect("pilot");
    {
        let p = game_logic.host_object_mut(pilot_id).expect("pilot obj");
        assert_eq!(p.experience.level, VeterancyLevel::Veteran);
        assert_eq!(p.owner_player_id, Some(0));
    }

    // A pilot-named template with no parsed behavior remains ordinary
    // infantry: it starts Rookie and cannot create an Enter order.
    let name_only_id = game_logic
        .create_object_for_player("AmericaInfantryPilotNameOnly", 0, Vec3::new(2.0, 0.0, 2.0))
        .expect("name-only pilot");
    assert_eq!(
        game_logic
            .host_object(name_only_id)
            .expect("name-only object")
            .experience
            .level,
        VeterancyLevel::Rookie,
        "missing IsPilot metadata must fail closed for starting veterancy"
    );
    // A same-faction but different controlling player refuses the PILOT
    // RECREW flavor: C++ VeterancyCrateCollide::isValidToExecute requires
    // other->getControllingPlayer() == getObject()->getControllingPlayer()
    // for m_isPilot.  KillPilot neutralizes the target while preserving
    // owner #1 in ObjectStatus.  The generic Enter order itself is a
    // separate authority: C++ canEnterObject lets ANY non-REJECT_UNMANNED
    // infantry order-enter ANY DISABLED_UNMANNED husk with no controller
    // check (ActionManager.cpp:549-557), so the retail contract is asserted
    // on the two query gates without installing an order.
    let foreign_tank_id = game_logic
        .create_object_for_player("TestTank", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("foreign tank");
    {
        let (t, health_events, ownership_events, partition_manager) = {
            let crate::game_logic::GameLogic {
                objects,
                health_events,
                ownership_events,
                partition_manager,
                ..
            } = &mut game_logic;
            (
                objects
                    .get_mut(&foreign_tank_id)
                    .expect("foreign tank object"),
                health_events,
                ownership_events,
                partition_manager,
            )
        };
        t.apply_kill_pilot_unmanned(
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        t.set_team_with_partition_owner(Team::Neutral, ownership_events, partition_manager);
        t.experience.level = VeterancyLevel::Rookie;
        assert_eq!(t.status.unmanned_owner_player_id, Some(1));
    }
    assert!(
        !game_logic.can_execute_pilot_recrew(pilot_id, foreign_tank_id),
        "pilot recrew flavor must refuse a foreign controlling player"
    );
    assert!(
        game_logic.can_execute_infantry_unmanned_recrew(pilot_id, foreign_tank_id),
        "generic infantry husk takeover stays available (retail any-infantry steal)"
    );
    assert!(
        game_logic
            .host_object(foreign_tank_id)
            .unwrap()
            .is_unmanned(),
        "precondition: unmanned vehicle, no order installed"
    );

    // The name-only impostor has no parsed IsPilot authority, so the PILOT
    // RECREW flavor refuses it even for a same-controller target
    // (VeterancyCrateCollide.cpp:56-61: no module data → no levelsToGain →
    // invalid).  The generic husk-takeover order itself stays available —
    // C++ canEnterObject authorizes ANY non-REJECT_UNMANNED infantry into a
    // DISABLED_UNMANNED husk (ActionManager.cpp:549-557) — so the retail
    // split is asserted on the two query gates without installing an order.
    let tank_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("own tank");
    {
        let (t, health_events, ownership_events, partition_manager) = {
            let crate::game_logic::GameLogic {
                objects,
                health_events,
                ownership_events,
                partition_manager,
                ..
            } = &mut game_logic;
            (
                objects.get_mut(&tank_id).expect("own tank object"),
                health_events,
                ownership_events,
                partition_manager,
            )
        };
        t.apply_kill_pilot_unmanned(
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        t.set_team_with_partition_owner(Team::Neutral, ownership_events, partition_manager);
        t.experience.level = VeterancyLevel::Rookie;
        assert_eq!(t.status.unmanned_owner_player_id, Some(0));
    }
    assert!(
        !game_logic.can_execute_pilot_recrew(name_only_id, tank_id),
        "a template name is not IsPilot authority"
    );
    assert!(
        game_logic.can_execute_infantry_unmanned_recrew(name_only_id, tank_id),
        "generic infantry husk takeover stays available (retail any-infantry steal)"
    );
    assert!(
        game_logic.host_object(tank_id).unwrap().is_unmanned(),
        "precondition: unmanned vehicle, no order installed"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: tank_id },
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![pilot_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let p = game_logic.host_object(pilot_id).expect("pilot after cmd");
        assert_eq!(p.ai_state(), AIState::Entering);
        assert_eq!(p.target, Some(tank_id));
    }

    game_logic
        .update_ai(&[pilot_id, tank_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let tank = game_logic.host_object(tank_id).expect("tank after recrew");
    assert!(!tank.is_unmanned(), "recrew must clear DISABLED_UNMANNED");
    assert_eq!(tank.team, Team::USA, "recrew transfers pilot team");
    assert_eq!(
        tank.owner_player_id,
        Some(0),
        "recrew restores the exact controlling player, not only its faction"
    );
    assert_eq!(
        tank.experience.level,
        VeterancyLevel::Veteran,
        "pilot veterancy must transfer onto vehicle"
    );
    assert_eq!(
        game_logic.usa_pilot_residual().veterancy_transfers,
        1,
        "veterancy transfer counter"
    );
    assert_eq!(game_logic.usa_pilot_residual().recrews, 1);

    let pilot = game_logic
        .host_object(pilot_id)
        .expect("pilot after recrew");
    // `SlowDeathBehavior` can keep the corpse in the object map for its
    // authored delay, but it is no longer a live/controllable pilot.
    assert!(
        !pilot.is_alive(),
        "pilot infantry must be consumed even when its authored SlowDeath defers removal"
    );
}

#[test]
fn live_host_injects_completed_waypoint_labels_and_shroud_discovered_by() {
    use generals_sim::object::ObjectShroudStatus;
    use gamelogic::object::registry::OBJECT_REGISTRY;

    use gamelogic::system::shroud_manager::get_shroud_manager;

    OBJECT_REGISTRY.clear();

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));
    logic.add_player(Player::new(2, Team::China, "PlyrChina", false));
    let mut t = ThingTemplate::new("NamedScout");
    t.set_health(100.0);
    logic.templates.insert("NamedScout".into(), t);
    let id = logic
        .create_object_for_player("NamedScout", 2, Vec3::new(10.0, 0.0, 20.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.name = "MapNamedScout".into();
        o.completed_waypoint_labels = vec!["HeroPath".into()];
    }
    {
        let shroud_manager = get_shroud_manager();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.set_host_object_shroud_status(1, id.0, ObjectShroudStatus::Shrouded);
        shroud.set_host_object_shroud_status(2, id.0, ObjectShroudStatus::Clear);
    }
    logic.inject_host_script_query_snapshot();
    let obj = gamelogic::scripting::HostScriptQuery::of(&logic.world_services).host_script_query_object("MapNamedScout").expect("snapshot");
    assert_eq!(obj.waypoint_labels, vec!["HeroPath".to_string()]);
    assert!(
        obj.discovered_by
            .iter()
            .any(|n| n.eq_ignore_ascii_case("PlyrChina")),
        "owner is CLEAR"
    );
    assert!(
        !obj.discovered_by
            .iter()
            .any(|n| n.eq_ignore_ascii_case("PlyrAmerica")),
        "shrouded player must not discover"
    );
    assert_eq!(
        gamelogic::scripting::HostScriptQuery::of(&logic.world_services).host_script_query_object_by_id(id.0).map(|o| o.id),
        Some(id.0)
    );
    assert!(OBJECT_REGISTRY.is_empty());
}

#[test]
fn live_named_and_skirmish_conditions_use_receiving_driver() {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script,
    };
    use gamelogic::scripting::engine::ScriptEngine;

    fn world(completed: bool) -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(
            Player::new(1, Team::USA, "PlyrAmerica", true).with_script_identity("PlyrAmerica"),
        );
        logic.add_player(
            Player::new(2, Team::China, "PlyrChina", false).with_script_identity("PlyrChina"),
        );
        // The original named/team completion conditions require an actual AI
        // interface. Author that fixture capability rather than relying on a
        // global query snapshot which omitted the interface check.
        let mut template = ThingTemplate::new("NamedCannon");
        template.set_health(1000.0);
        template.set_authored_ai_update_interface(Some(true));
        logic.templates.insert("NamedCannon".into(), template);
        let team_id = {
            let mut factory = logic.team_factory.lock().unwrap();
            factory
                .init_team_owned(
                    "USA_Superweapons".into(),
                    "PlyrAmerica".into(),
                    true,
                    None,
                    Some(1),
                )
                .unwrap();
            let team = factory.find_team("USA_Superweapons").unwrap();
            let id = team.read().unwrap().get_id();
            id
        };
        let id = logic
            .create_object_on_exact_script_team_with_effects_checked(
                "NamedCannon",
                1,
                "USA_Superweapons",
                team_id,
                Vec3::new(5., 0., 5.),
                true,
                None,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
            .unwrap()
            .unwrap();
        assert!(logic.set_host_object_name(id, "ParticleCannon"));
        if completed {
            logic.host_object_mut(id).unwrap().completed_waypoint_labels =
                vec!["HeroPath".into(), String::new(), "OtherPath".into()];
        }
        logic.install_owned_script_engine(ScriptEngine::new_in_published_world().unwrap());
        logic.initialize_receiving_named_cache_for_fixture();
        (logic, id)
    }
    fn condition(kind: ConditionType, parameters: &[(ParameterType, &str)]) -> Condition {
        let mut value = Condition::new(kind);
        for &(kind, name) in parameters {
            value
                .add_parameter(Parameter::with_string(kind, name.into()))
                .unwrap();
        }
        value
    }
    fn evaluate(logic: &mut GameLogic, condition: Condition) -> bool {
        let mut branch = OrCondition::new();
        branch.set_first_and_condition(Some(Box::new(condition)));
        let mut script = Script::new();
        script.condition = Some(Box::new(branch));
        logic
            .with_owned_script_engine(|engine, world| {
                world.evaluate_owned_script_conditions(world.script_execution_for(engine), &mut script, None)
            })
            .unwrap()
    }
    fn named(path: &str) -> Condition {
        condition(
            ConditionType::NamedReachedWaypointsEnd,
            &[
                (ParameterType::Unit, "ParticleCannon"),
                (ParameterType::WaypointPath, path),
            ],
        )
    }
    fn team(path: &str) -> Condition {
        condition(
            ConditionType::TeamReachedWaypointsEnd,
            &[
                (ParameterType::Team, "USA_Superweapons"),
                (ParameterType::WaypointPath, path),
            ],
        )
    }
    fn triggered() -> Condition {
        condition(
            ConditionType::PlayerTriggeredSpecialPowerFromNamed,
            &[
                (ParameterType::Side, "PlyrAmerica"),
                (
                    ParameterType::SpecialPower,
                    "SuperweaponParticleUplinkCannon",
                ),
                (ParameterType::Unit, "ParticleCannon"),
            ],
        )
    }
    let (mut logic, id) = world(true);
    let (mut peer, peer_id) = world(false);
    assert_eq!(id, peer_id);
    assert_eq!(
        logic.host_object(id).unwrap().team_instance_name,
        "USA_Superweapons"
    );
    logic
        .with_owned_script_engine(|engine, _| {
            engine.notify_of_triggered_special_power(1, "SuperweaponParticleUplinkCannon", id.0)
        })
        .unwrap();
    // Original three positive gameplay assertions, now the real condition walk.
    assert!(evaluate(&mut logic, triggered()));
    assert!(evaluate(&mut logic, named("HeroPath")));
    assert!(evaluate(&mut logic, team("HeroPath")));
    assert!(
        evaluate(&mut logic, named("")),
        "empty label equality is not rejected"
    );
    assert!(
        !evaluate(&mut peer, named("")),
        "no completed waypoint is false"
    );
    assert!(
        !evaluate(&mut logic, triggered()),
        "original remove=true consumes this owner's event"
    );
    assert!(!evaluate(&mut peer, triggered()));
    assert!(!evaluate(&mut peer, named("HeroPath")));
    assert!(!evaluate(&mut peer, team("HeroPath")));
    assert!(
        !evaluate(&mut logic, named("heropath")),
        "C++ exact path label spelling"
    );
    assert!(!evaluate(
        &mut logic,
        condition(
            ConditionType::NamedReachedWaypointsEnd,
            &[
                (ParameterType::Unit, "MissingCannon"),
                (ParameterType::WaypointPath, "HeroPath")
            ]
        )
    ));
    logic
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .set_authored_ai_update_interface(Some(false));
    assert!(
        !evaluate(&mut logic, named("HeroPath")),
        "completed label without AI is false"
    );
    logic
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .set_authored_ai_update_interface(Some(true));
    assert!(evaluate(&mut logic, named("HeroPath")));
    assert!(
        !evaluate(&mut peer, named("HeroPath")),
        "same-ID peer remains incomplete"
    );
}

#[test]
fn live_named_set_attitude_updates_the_receiving_ai() {
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("Hero");
    template.set_health(100.0);
    template.set_authored_ai_update_interface(Some(true));
    logic.templates.insert("Hero".into(), template);
    let id = logic
        .create_object("Hero", Team::USA, Vec3::new(8.0, 0.0, 4.0))
        .expect("hero");
    assert!(logic.set_host_object_name(id, "ScriptHero"));
    assert!(logic.add_receiving_named_script_object(id));

    for mood in [2, 3] {
        let mut action = ScriptAction::new(ScriptActionType::NamedSetAttitude);
        action
            .add_parameter(Parameter::with_string(ParameterType::Unit, "ScriptHero".into()))
            .unwrap();
        action
            .add_parameter(Parameter::with_int(ParameterType::AiMood, mood))
            .unwrap();
        logic.execute_owned_script_action_for_test(&action);
        assert_eq!(i32::from(logic.host_object(id).unwrap().ai_attitude), mood);
    }
}

fn execute_script_stopping_distance(logic: &mut GameLogic, unit: &str, distance: f32) {
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

    let mut action = ScriptAction::new(ScriptActionType::NamedSetStoppingDistance);
    action
        .add_parameter(Parameter::with_string(ParameterType::Unit, unit.into()))
        .unwrap();
    action
        .add_parameter(Parameter::with_real(ParameterType::Real, distance))
        .unwrap();
    logic.execute_owned_script_action_for_test(&action);
}

#[test]
fn live_set_stopping_distance_arrives_at_scripted_band() {
    let mut logic = GameLogic::new();
    logic.admit_default_locomotors_if_unadmitted();
    let mut t = ThingTemplate::new("Scout");
    t.add_kind_of(KindOf::Infantry);
    t.set_health(100.0);
    t.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    logic.templates.insert("Scout".into(), t);
    let id = logic
        .create_object("Scout", Team::USA, Vec3::ZERO)
        .expect("scout");
    assert!(logic.set_host_object_name(id, "Scout"));
    assert!(logic.add_receiving_named_script_object(id));
    let object = logic.host_object_mut(id).unwrap();
    assert!(object.selected_locomotor_definition.is_some());
    object.request_path(Vec3::new(10.0, 0.0, 0.0), None);

    execute_script_stopping_distance(&mut logic, "Scout", 25.0);
    assert_eq!(logic.host_object(id).unwrap().close_enough_dist, Some(25.0));
    logic.update_movement(&[id], 1.0 / 30.0);
    assert!(
        logic.host_object(id).unwrap().movement.target_position.is_none(),
        "scripted closeEnoughDist 25 must stop a 10wu goal"
    );

    for distance in [0.25, f32::NAN] {
        execute_script_stopping_distance(&mut logic, "Scout", distance);
        assert_eq!(
            logic.host_object(id).unwrap().close_enough_dist,
            Some(25.0),
            "C++ only writes stoppingDistance >= 0.5"
        );
    }
}

#[test]
fn live_set_stopping_distance_requires_a_current_locomotor() {
    let mut logic = GameLogic::new();
    let mut scout = ThingTemplate::new("StopDistRanger");
    scout.add_kind_of(KindOf::Infantry);
    scout.set_health(100.0);
    logic.templates.insert("StopDistRanger".into(), scout);
    let id = logic
        .create_object("StopDistRanger", Team::USA, Vec3::ZERO)
        .expect("ranger");
    assert!(logic.set_host_object_name(id, "ScoutWithoutLocomotor"));
    assert!(logic.add_receiving_named_script_object(id));
    let object = logic.host_object_mut(id).unwrap();
    assert!(object.has_ai_update_interface());
    assert!(object.selected_locomotor_definition.is_none());
    object.close_enough_dist = Some(6.0);

    execute_script_stopping_distance(&mut logic, "ScoutWithoutLocomotor", 25.0);

    assert_eq!(logic.host_object(id).unwrap().close_enough_dist, Some(6.0));
}

#[test]
fn live_named_enter_and_exit_all_drain_ai_enter_evacuate() {
    use crate::game_logic::AIState;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;
    fn world(offset: f32) -> (GameLogic, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));
        let mut ranger = ThingTemplate::new("GarrEnterRanger");
        ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
        ranger.set_authored_ai_update_interface(Some(true));
        ranger.transport_slot_count = Some(1);
        logic.templates.insert("GarrEnterRanger".into(), ranger);
        let mut humvee = ThingTemplate::new("GarrEnterHumvee");
        humvee
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Transport)
            .set_health(400.0);
        humvee.set_authored_ai_update_interface(Some(true));
        humvee.contain_module = crate::game_logic::ContainModuleMetadata {
            kind: crate::game_logic::ContainModuleKind::Transport,
            slots: Some(8),
            admission: crate::game_logic::ContainAdmission::InfantryOnly,
            is_enclosing_container: true,
            allow_allies_inside: true,
            ..Default::default()
        };
        logic.templates.insert("GarrEnterHumvee".into(), humvee);
        let infantry = logic
            .create_object_for_player("GarrEnterRanger", 1, Vec3::new(50.0 + offset, 0.0, 50.0))
            .unwrap();
        let transport = logic
            .create_object_for_player("GarrEnterHumvee", 1, Vec3::new(80.0 + offset, 0.0, 50.0))
            .unwrap();
        logic.host_object_mut(infantry).unwrap().name = "NamedRanger".into();
        let unit = logic.host_object_mut(transport).unwrap();
        unit.name = "NamedHumvee".into();
        unit.max_transport = 8;
        (logic, infantry, transport)
    }
    fn execute(logic: &mut GameLogic, kind: ScriptActionType, names: &[&str]) {
        let mut action = ScriptAction::new(kind);
        for name in names {
            action
                .add_parameter(Parameter::with_string(ParameterType::Unit, (*name).into()))
                .unwrap();
        }
        let mut branch = OrCondition::new();
        branch
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "OwnedNamedContainmentAction".into();
        script.is_one_shot = true;
        script.condition = Some(Box::new(branch));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = ScriptEngine::new_in_published_world().unwrap();
        engine
            .set_script_list_for_player(0, Some(Box::new(list)))
            .unwrap();
        logic
            .update_local_script_engine_with_owner(&engine)
            .unwrap();
    }
    fn contain(logic: &mut GameLogic, infantry: ObjectId, transport: ObjectId) {
        logic
            .host_object_mut(transport)
            .unwrap()
            .occupants
            .push(infantry);
        let ai_entry_frame = logic.frame;
        let (infantry, fixture_partition_infantry) =
            logic.host_object_and_partition_mut(infantry).unwrap();
        infantry.set_contained_by_with_partition_owner(
            Some(transport),
            true,
            fixture_partition_infantry,
        );
        infantry.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        infantry.target = None;
    }
    let (mut logic, infantry, transport) = world(0.0);
    let (mut foreign, foreign_infantry, foreign_transport) = world(100.0);
    assert_eq!((infantry, transport), (foreign_infantry, foreign_transport));
    contain(&mut foreign, foreign_infantry, foreign_transport);
    let foreign_position = foreign
        .host_object(foreign_infantry)
        .unwrap()
        .get_position();
    logic
        .host_object_mut(infantry)
        .unwrap()
        .set_formation(37, glam::Vec2::new(3.0, 7.0));
    execute(
        &mut logic,
        ScriptActionType::NamedEnterNamed,
        &["NamedRanger", "NamedHumvee"],
    );
    let infantry_after = logic.host_object(infantry).expect("infantry after enter");
    assert_eq!(
        infantry_after.target,
        Some(transport),
        "NAMED_ENTER_NAMED must issue the owning aiEnter"
    );
    assert_eq!(infantry_after.ai_state(), AIState::Entering);
    assert_eq!(infantry_after.formation_id, 37);
    assert_eq!(infantry_after.formation_offset, glam::Vec2::new(3.0, 7.0));
    assert_eq!(
        infantry_after.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(foreign.host_object(foreign_infantry).unwrap().target, None);
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().ai_state(),
        AIState::Idle
    );
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().contained_by,
        Some(foreign_transport)
    );
    // Explicit stage setup retains the existing enter-order/evacuation contract;
    // this does not claim that the path arrival admitted the passenger.
    contain(&mut logic, infantry, transport);
    execute(&mut logic, ScriptActionType::NamedExitAll, &["NamedHumvee"]);
    // CPP privateEvacuate orders Exit; the following AI update performs
    // physical removal after observing the receiving container's readiness.
    assert_eq!(
        logic.host_object(infantry).unwrap().ai_state(),
        AIState::Exiting
    );
    assert_eq!(
        logic.host_object(infantry).unwrap().contained_by,
        Some(transport)
    );
    logic.update_owned_passenger_exit(infantry).unwrap();
    let infantry_after_exit = logic.host_object(infantry).expect("infantry after exit");
    assert!(
        infantry_after_exit.contained_by.is_none(),
        "NAMED_EXIT_ALL must issue the owning aiEvacuate"
    );
    assert!(logic.host_object(transport).unwrap().occupants.is_empty());
    assert_eq!(
        foreign.host_object(foreign_transport).unwrap().occupants,
        vec![foreign_infantry]
    );
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().contained_by,
        Some(foreign_transport)
    );
    assert_eq!(
        foreign
            .host_object(foreign_infantry)
            .unwrap()
            .get_position(),
        foreign_position
    );
    execute(
        &mut logic,
        ScriptActionType::NamedEnterNamed,
        &["Absent", "NamedHumvee"],
    );
    execute(&mut logic, ScriptActionType::NamedExitAll, &["Absent"]);
    assert!(logic.host_object(transport).unwrap().occupants.is_empty());
    logic.reset();
    drop(logic);
    assert_eq!(
        foreign.host_object(foreign_transport).unwrap().occupants,
        vec![foreign_infantry]
    );
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().contained_by,
        Some(foreign_transport)
    );
}

#[test]
fn live_team_garrison_specific_building_drains_ai_enter() {
    use crate::game_logic::AIState;
    use crate::game_logic::{BuildingData, BuildingType};
    use gamelogic::object::registry::OBJECT_REGISTRY;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;

    OBJECT_REGISTRY.clear();
    fn world() -> (GameLogic, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));
        let mut ranger = ThingTemplate::new("GarrBunkRanger");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.set_health(100.0);
        logic.templates.insert("GarrBunkRanger".into(), ranger);
        let mut bunker_t = ThingTemplate::new("GarrBunk");
        bunker_t.add_kind_of(KindOf::Structure);
        bunker_t.set_health(800.0);
        logic.templates.insert("GarrBunk".into(), bunker_t);

        let team_id = {
            let mut factory = logic.team_factory.lock().unwrap();
            let (_, effects) = factory
                .init_team_owned_with_effects(
                    "USA_Infantry".into(),
                    "PlyrAmerica".into(),
                    true,
                    None,
                    Some(1),
                )
                .unwrap();
            assert!(effects.is_empty());
            factory
                .find_team_instances("USA_Infantry")
                .into_iter()
                .next()
                .unwrap()
                .read()
                .unwrap()
                .get_id()
        };
        let infantry = logic
            .create_object_on_exact_script_team_with_effects_checked(
                "GarrBunkRanger",
                1,
                "USA_Infantry",
                team_id,
                Vec3::new(20.0, 0.0, 20.0),
                true,
                None,
                &mut Default::default(),
            )
            .unwrap()
            .expect("infantry on actual receiving Team");
        assert_eq!(
            logic.host_object(infantry).unwrap().team_instance_id,
            Some(team_id)
        );
        assert!(logic
            .team_factory
            .lock()
            .unwrap()
            .find_team_by_id(team_id)
            .unwrap()
            .read()
            .unwrap()
            .has_member(infantry.0));
        let bunker = logic
            .create_object("GarrBunk", Team::USA, Vec3::new(60.0, 0.0, 20.0))
            .expect("bunker");
        let obj = logic.host_object_mut(bunker).unwrap();
        obj.name = "NamedBunker".into();
        obj.owner_player_id = Some(1);
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        obj.building_data = Some(bd);
        logic.initialize_receiving_named_cache_for_fixture();
        (logic, infantry, bunker)
    }
    fn execute_team_garrison(logic: &mut GameLogic) {
        let mut action = ScriptAction::new(ScriptActionType::TeamGarrisonSpecificBuilding);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Team,
                "USA_Infantry".into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Unit,
                "NamedBunker".into(),
            ))
            .unwrap();
        let mut condition = OrCondition::new();
        condition
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "OwnedTeamGarrisonAction".into();
        script.is_one_shot = true;
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = ScriptEngine::new_in_published_world().unwrap();
        engine
            .set_script_list_for_player(0, Some(Box::new(list)))
            .unwrap();
        logic
            .update_local_script_engine_with_owner(&engine)
            .unwrap();
    }

    let (mut first, first_infantry, first_bunker) = world();
    let (mut second, second_infantry, second_bunker) = world();
    assert_eq!(first_infantry, second_infantry, "same-ID control");
    assert_eq!(first_bunker, second_bunker, "same-ID control");
    execute_team_garrison(&mut first);
    assert_eq!(
        first.host_object(first_infantry).unwrap().target,
        Some(first_bunker)
    );
    assert_eq!(
        first.host_object(first_infantry).unwrap().ai_state(),
        AIState::Entering
    );
    assert!(second
        .host_object(second_infantry)
        .unwrap()
        .target
        .is_none());
    assert!(second
        .host_object(second_infantry)
        .unwrap()
        .occupants
        .is_empty());
    execute_team_garrison(&mut second);
    assert_eq!(
        second.host_object(second_infantry).unwrap().target,
        Some(second_bunker)
    );
    assert_eq!(
        second.host_object(second_infantry).unwrap().ai_state(),
        AIState::Entering
    );
    assert_eq!(
        first.host_object(first_infantry).unwrap().target,
        Some(first_bunker)
    );
    assert!(OBJECT_REGISTRY.is_empty());
}

#[test]
fn live_team_garrison_nearest_preserves_roster_order_for_membership() {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;
    let mut logic = GameLogic::new();
    logic.add_player(
        Player::new(1, Team::USA, "RosterOwner", true).with_script_identity("RosterOwner"),
    );
    let mut infantry_template = ThingTemplate::new("RosterOrderInfantry");
    infantry_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0)
        .set_authored_ai_update_interface(Some(true));
    logic
        .templates
        .insert(infantry_template.name.clone(), infantry_template);
    let mut bunker_template = ThingTemplate::new("RosterOrderBunker");
    bunker_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(800.0);
    logic
        .templates
        .insert(bunker_template.name.clone(), bunker_template);

    // The lower-ID infantry is deliberately second in the admitted Team roster.
    let first_by_id = logic
        .create_object_for_player("RosterOrderInfantry", 1, Vec3::new(90.0, 0.0, 20.0))
        .unwrap();
    let first_by_roster = logic
        .create_object_for_player("RosterOrderInfantry", 1, Vec3::new(10.0, 0.0, 20.0))
        .unwrap();
    let bunker = logic
        .create_object_for_player("RosterOrderBunker", 1, Vec3::new(12.0, 0.0, 20.0))
        .unwrap();
    logic.host_object_mut(bunker).unwrap().building_data = Some({
        let mut data = BuildingData::new(BuildingType::Bunker);
        data.max_garrison = 1;
        data
    });

    let roster = {
        let mut factory = logic.team_factory.lock().unwrap();
        factory
            .init_team_owned("RosterOrderTeam".into(), "RosterOwner".into(), false, None, Some(1))
            .unwrap();
        factory.create_team("RosterOrderTeam").unwrap()
    };
    for id in [first_by_roster, first_by_id] {
        logic.host_object_mut(id).unwrap().team_instance_name = "RosterOrderTeam".into();
    }
    // C++ Object::setTeam prepends each member (Object.cpp:849), so the
    // head-of-list roster order is the reverse of admission order. The C++
    // action iterates the list from the head; pin the roster directly so
    // `first_by_roster` (the higher ID) really is the head member.
    roster
        .write()
        .unwrap()
        .restore_owned_members(&[first_by_roster.0, first_by_id.0]);
    roster.write().unwrap().set_active();

    let mut action = ScriptAction::new(ScriptActionType::TeamGarrisonNearestBuilding);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            "RosterOrderTeam".into(),
        ))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "RosterOrderedNearestGarrison".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = ScriptEngine::new_with_services(&logic.world_services).unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(scripts)))
        .unwrap();
    logic.update_local_script_engine_with_owner(&engine).unwrap();

    assert_eq!(
        logic.host_object(first_by_roster).unwrap().target,
        Some(bunker),
        "Team roster order chooses the first unit for the only garrison slot"
    );
    assert!(logic.host_object(first_by_id).unwrap().target.is_none());
}


fn ensure_slice78_hijacker_template(game_logic: &mut GameLogic) {
    if game_logic
        .templates
        .get("Slice78Hijacker")
        .is_some_and(|template| {
            template.authors_behavior_module("ConvertToHijackedVehicleCrateCollide")
        })
    {
        return;
    }
    game_logic.admit_default_locomotors_if_unadmitted();
    let source = r#"
Object Slice78Hijacker
 KindOf = INFANTRY SELECTABLE
 Locomotor = SET_NORMAL BasicHumanLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_HijackCollide
 End
End
Object TestTank
 KindOf = VEHICLE SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 250
  InitialHealth = 250
 End
End
Object Slice78OccupiedCargoVehicle
 KindOf = VEHICLE SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 200
  InitialHealth = 200
 End
End
Object Slice78OccupiedTransportVehicle
 KindOf = VEHICLE TRANSPORT SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 200
  InitialHealth = 200
 End
End
"#;
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "slice78-hijack-contact.ini".into(),
        source.to_owned(),
    )])
    .expect("slice78 hijack contact fixture parses");
    game_logic
        .admit_receiving_module_content(content)
        .expect("slice78 hijack contact fixture admitted");
}

fn queue_slice78_hijack_command(
    game_logic: &mut GameLogic,
    hijacker_id: crate::game_logic::ObjectId,
    target_id: crate::game_logic::ObjectId,
) {
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 78,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
}

#[test]
fn hijack_command_rejects_allied_vehicle_before_movement() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_slice78_hijacker_template(&mut game_logic);
    game_logic.admit_default_locomotors_if_unadmitted();
    game_logic
        .templates
        .get_mut("Slice78Hijacker")
        .expect("hijacker template")
        .set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);

    let mut source_player = Player::new(0, Team::USA, "source", true);
    source_player.alliance_team = 7;
    let mut target_player = Player::new(1, Team::GLA, "target", false);
    target_player.alliance_team = 7;
    game_logic.add_player(source_player);
    game_logic.add_player(target_player);

    let hijacker_id = game_logic
        .create_object_for_player("Slice78Hijacker", 0, Vec3::ZERO)
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object_for_player("TestTank", 1, Vec3::new(3.0, 0.0, 0.0))
        .expect("target should be created");

    queue_slice78_hijack_command(&mut game_logic, hijacker_id, target_id);

    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert_eq!(hijacker.ai_state(), AIState::Idle);
    assert_eq!(hijacker.target, None);
    assert!(
        !game_logic
            .pending_special_abilities
            .contains_key(&hijacker_id),
        "C++ ActionManager.cpp:849-854 rejects non-ENEMIES before aiEnter"
    );
    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(target.owner_player_id, Some(1));
    assert!(!target.status.hijacked);
}

#[test]
fn hijack_contact_revalidates_enemy_relationship() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_slice78_hijacker_template(&mut game_logic);

    let mut source_player = Player::new(0, Team::USA, "source", true);
    source_player.alliance_team = 0;
    let mut target_player = Player::new(1, Team::GLA, "target", false);
    target_player.alliance_team = 1;
    game_logic.add_player(source_player);
    game_logic.add_player(target_player);

    let hijacker_id = game_logic
        .create_object_for_player("Slice78Hijacker", 0, Vec3::ZERO)
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object_for_player("TestTank", 1, Vec3::ZERO)
        .expect("target should be created");
    game_logic.pending_special_abilities.insert(
        hijacker_id,
        crate::game_logic::PendingSpecialAbility::Hijack { target_id },
    );
    {
        let frame = game_logic.frame;
        let hijacker = game_logic
            .host_object_mut(hijacker_id)
            .expect("hijacker should exist");
        hijacker.target = Some(target_id);
        hijacker.set_ai_state(
            AIState::SpecialAbility,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    // Diplomacy changes after the order but before contact. C++ evaluates the
    // crate's ENEMIES gate at execution, so the collision must now refuse.
    for player in game_logic.get_players_mut().values_mut() {
        player.alliance_team = 7;
    }
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert!(!target.status.hijacked);
    assert_eq!(target.owner_player_id, Some(1));
    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("rejected hijacker is not consumed");
    assert!(!hijacker.status.destroyed);
    assert_eq!(hijacker.ai_state(), AIState::Idle);
    assert!(
        !game_logic
            .pending_special_abilities
            .contains_key(&hijacker_id)
    );
}

fn run_slice78_contact_hijack(template_name: &str, transport_kind: bool) -> (GameLogic, crate::game_logic::ObjectId, crate::game_logic::ObjectId) {
    let mut game_logic = GameLogic::new();
    ensure_slice78_hijacker_template(&mut game_logic);
    assert_eq!(
        transport_kind,
        template_name == "Slice78OccupiedTransportVehicle",
        "fixture selector must match the admitted transport KindOf"
    );
    let hijacker_id = game_logic
        .create_object("Slice78Hijacker", Team::USA, Vec3::ZERO)
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object(template_name, Team::GLA, Vec3::ZERO)
        .expect("target should be created");
    game_logic
        .host_object_mut(target_id)
        .expect("target should exist")
        .occupants
        .push(crate::game_logic::ObjectId(999_999));
    game_logic.pending_special_abilities.insert(
        hijacker_id,
        crate::game_logic::PendingSpecialAbility::Hijack { target_id },
    );
    {
        let frame = game_logic.frame;
        let hijacker = game_logic
            .host_object_mut(hijacker_id)
            .expect("hijacker should exist");
        hijacker.target = Some(target_id);
        hijacker.set_ai_state(
            AIState::SpecialAbility,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    (game_logic, hijacker_id, target_id)
}

#[test]
fn hijack_transport_occupancy_gate_is_kindof_exact() {
    let (ordinary_logic, _, ordinary_target) =
        run_slice78_contact_hijack("Slice78OccupiedCargoVehicle", false);
    assert!(
        ordinary_logic
            .host_object(ordinary_target)
            .expect("ordinary cargo vehicle")
            .status
            .hijacked,
        "C++ only vetoes passengers on KINDOF_TRANSPORT, not every container-like vehicle"
    );

    let (transport_logic, transport_hijacker, transport_target) =
        run_slice78_contact_hijack("Slice78OccupiedTransportVehicle", true);
    assert!(
        !transport_logic
            .host_object(transport_target)
            .expect("transport vehicle")
            .status
            .hijacked,
        "occupied KINDOF_TRANSPORT remains vetoed"
    );
    assert!(
        !transport_logic
            .host_object(transport_hijacker)
            .expect("transport hijacker")
            .status
            .destroyed,
        "a vetoed hijack must not consume the hijacker"
    );
}
