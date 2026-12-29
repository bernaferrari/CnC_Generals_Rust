use super::*;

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
        let ai_entry_frame = game_logic.timing.frame;
        let captor = game_logic
            .host_object_mut(captor_id)
            .expect("captor should exist");
        captor.targeting.target = Some(building_id);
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
    assert!(captor.targeting.target.is_none());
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
    assert_ne!(tank.targeting.target, Some(building_id));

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
        assert_eq!(dozer.work.dozer_tasks.requests[1].target, Some(target_id));
        assert_eq!(dozer.work.dozer_tasks.current, DozerTask::Invalid);
    }
    drive_dozer_frame(&mut game_logic, &[repairer_a, repairer_b, target_id]);
    for id in [repairer_a, repairer_b] {
        let dozer = game_logic.host_object(id).expect("repairer should exist");
        assert_eq!(dozer.work.dozer_tasks.current, DozerTask::Repair);
    }
    // DozerActionPickActionPosState -> move state aims each dozer at the target.
    drive_dozer_frame(&mut game_logic, &[repairer_a, repairer_b, target_id]);
    for id in [repairer_a, repairer_b] {
        let dozer = game_logic.host_object(id).expect("repairer should exist");
        assert_eq!(dozer.targeting.target, Some(target_id));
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
        .active_body_ledger.health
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
            .work.dozer_tasks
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
    assert_eq!(repairer.work.dozer_tasks.current, DozerTask::Repair);
    assert_eq!(repairer.targeting.target, Some(target_id));

    let after = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .active_body_ledger.health
        .current;
    assert!(after > before, "before={before} after={after}");
}

#[test]
fn dozer_structure_repair_recovers_hp_over_time() {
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
            structure.active_body_ledger.health.current + 0.01 < structure.active_body_ledger.health.maximum,
            "structure must be damaged before repair"
        );
    }
    let before = game_logic
        .host_object(structure_id)
        .expect("structure")
        .active_body_ledger.health
        .current;

    assert_eq!(game_logic.repair_structure_commands(), 0);
    assert!(game_logic.repair_structure_commands() == 0
        || game_logic.repair_structure_heals() == 0);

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
        game_logic.repair_structure_commands(),
        1,
        "successful Repair command must record honesty"
    );
    assert_eq!(
        game_logic.host_object(dozer_id).expect("dozer").work.dozer_tasks.requests[1].target,
        Some(structure_id)
    );

    // Several logic frames: HP must increase over time.
    for _ in 0..30 {
        drive_dozer_frame(&mut game_logic, &[dozer_id, structure_id]);
    }

    let after = game_logic
        .host_object(structure_id)
        .expect("structure")
        .active_body_ledger.health
        .current;
    assert!(
        after > before,
        "dozer Repair must restore structure HP over time (before={before}, after={after})"
    );
    assert!(
        game_logic.repair_structure_heals() > 0,
        "must record structure heal honesty ticks"
    );
    assert!(
        game_logic.repair_structure_commands() > 0
        && game_logic.repair_structure_heals() > 0,
        "structure repair residual honesty path"
    );
    assert!((game_logic.repair_structure_commands() > 0
        && game_logic.repair_structure_heals() > 0)
        || game_logic.repair_vehicle_heals() > 0, "combined repair honesty");
}

#[test]
fn dozer_structure_repair_walk_into_range_recovers_hp() {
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
        let _ = structure.take_damage(300.0, 0, health_events);
    }
    let before = game_logic
        .host_object(structure_id)
        .expect("structure")
        .active_body_ledger.health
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
        game_logic.host_object(dozer_id).expect("dozer").work.dozer_tasks.requests[1].target,
        Some(structure_id)
    );
    // Must not heal while still out of range on first short step.
    game_logic.update();
    let mid = game_logic
        .host_object(structure_id)
        .expect("structure")
        .active_body_ledger.health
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
            .map(|s| s.active_body_ledger.health.current > before + 0.5)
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
        dozer_after_walk.targeting.target,
        dozer_after_walk.status.moving,
        dozer_after_walk.movement.path.cursor_ordinal(&dozer_after_walk.movement.path_cursor),
        dozer_after_walk.movement.path.len(),
        dozer_after_walk.movement.target_position,
    );
    assert!(
        game_logic.repair_structure_commands() > 0
        && game_logic.repair_structure_heals() > 0,
        "walk-in repair residual honesty (commands={}, heals={})",
        game_logic.repair_structure_commands(),
        game_logic.repair_structure_heals(),
    );

    // The REPAIR task stays current through the approach (DozerAIUpdate.cpp
    // keeps m_currentTask until internalTaskComplete).
    let dozer = game_logic.host_object(dozer_id).expect("dozer");
    assert_eq!(
        dozer.work.dozer_tasks.current,
        generals_sim::dozer::DozerTask::Repair
    );
}

#[test]
fn war_factory_vehicle_repair_recovers_hp() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let mut war_factory_tpl = crate::game_logic::ThingTemplate::new("China_WarFactory");
    war_factory_tpl.docking.repair_dock_frames_for_full_heal = Some(150.0);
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
        .definitions.templates
        .insert("China_WarFactory".to_string(), war_factory_tpl);

    let war_factory_id = game_logic
        .create_object("China_WarFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("war factory");
    {
        let wf = game_logic.host_object(war_factory_id).expect("wf");
        assert_eq!(
            wf.work.building_data.as_ref().map(|b| b.building_type),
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
        .active_body_ledger.health
        .current;

    assert!(game_logic.repair_vehicle_heals() == 0);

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
        assert_eq!(vehicle.targeting.target, Some(war_factory_id));
    }
    // Live-clock stamp for the dock heal window (C++ sole-benefactor
    // expiration semantics refuse frame-0 healers).
    game_logic.timing.frame = 1;

    for _ in 0..30 {
        game_logic
            .update_ai(&[war_factory_id, vehicle_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let after = game_logic
        .host_object(vehicle_id)
        .expect("vehicle")
        .active_body_ledger.health
        .current;
    assert!(
        after > before,
        "WarFactory vehicle repair residual must restore HP (before={before}, after={after})"
    );
    assert!(
        game_logic.repair_vehicle_heals() > 0,
        "must record vehicle heal honesty"
    );
    assert!(
        game_logic.repair_vehicle_heals() > 0,
        "vehicle repair residual honesty"
    );
}
