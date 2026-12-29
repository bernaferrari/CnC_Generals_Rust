use super::*;

#[test]
fn transport_enter_sets_docked_state_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 5);
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    let transport = game_logic.host_object(transport_id).expect("transport");
    assert!(
        transport.can_contain() && transport.transport_capacity() == 5,
        "TestTransport must expose residual capacity"
    );
    assert_eq!(transport.transport_count(), 0);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: transport_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry cmd");
    assert_eq!(
        infantry.ai_state(),
        AIState::Entering,
        "Enter command must start residual transport enter"
    );
    assert_eq!(infantry.targeting.target, Some(transport_id));

    game_logic
        .update_ai(&[infantry_id, transport_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport after");
    assert!(
        transport.contained_units().contains(&infantry_id),
        "transport must list loaded infantry"
    );
    assert_eq!(transport.transport_count(), 1);
    assert!(transport.transport_count() <= transport.transport_capacity());

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(
        infantry.ai_state(),
        AIState::Docked,
        "infantry must be Docked after transport residual load"
    );
    assert_eq!(infantry.transit.contained_by, Some(transport_id));
    assert!(!infantry.can_move(), "loaded units cannot move freely");
    assert_eq!(game_logic.transport_loads(), 1);
    assert_eq!(
        game_logic.garrison_enters(),
        0,
        "vehicle load must not count as structure garrison"
    );
}

#[test]
fn transport_load_two_unload_both_free() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 5);

    let unit_a = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit b");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    // Load both via Enter (walk-into-range completes same frame).
    for unit_id in [unit_a, unit_b] {
        {
            let unit = game_logic.host_object_mut(unit_id).expect("unit mut");
            unit.targeting.target = Some(transport_id);
            unit.set_ai_state(
                AIState::Entering,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, transport_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport loaded");
    assert!(
        transport.contained_units().contains(&unit_a)
            && transport.contained_units().contains(&unit_b),
        "both infantry must be loaded"
    );
    assert_eq!(transport.transport_count(), 2);
    assert_eq!(game_logic.transport_loads(), 2);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("loaded unit");
        assert_eq!(unit.ai_state(), AIState::Docked);
        assert_eq!(unit.transit.contained_by, Some(transport_id));
        assert!(!unit.can_move());
    }

    // Unload all (selected transport Evacuate / Exit residual).
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![transport_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    for unit_id in [unit_a, unit_b] {
        assert_eq!(game_logic.host_object(unit_id).unwrap().ai_state(), AIState::Exiting);
        assert_eq!(game_logic.host_object(unit_id).unwrap().transit.contained_by, Some(transport_id));
    }
    game_logic.update_ai(&[unit_a, unit_b], 1.0 / 30.0).unwrap();

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport empty");
    assert!(
        transport.contained_units().is_empty(),
        "evacuate must clear all transport occupants"
    );
    assert_eq!(transport.transport_count(), 0);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("freed unit");
        // C++ OpenContain::exitObjectViaDoor places the rider at ExitStart
        // and issues aiFollowPath to ExitEnd (OpenContain.cpp:915-1020);
        // the freed rider walks out instead of Idling in place.
        assert_eq!(
            unit.ai_state(),
            AIState::Moving,
            "unloaded unit must walk its exit path (C++ aiFollowPath)"
        );
        assert!(unit.transit.contained_by.is_none(), "contained_by must clear");
        assert!(unit.targeting.target.is_none());
        assert!(unit.can_move(), "unloaded unit must be free to move");
    }

    assert_eq!(game_logic.transport_unloads(), 2);
    assert_eq!(
        game_logic.garrison_exits(),
        0,
        "transport unload must not count as garrison exit"
    );
}

#[test]
fn transport_exit_command_unloads_all() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 4);
    let unit_a = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("b");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    for unit_id in [unit_a, unit_b] {
        {
            let unit = game_logic.host_object_mut(unit_id).unwrap();
            unit.targeting.target = Some(transport_id);
            unit.set_ai_state(
                AIState::Entering,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, transport_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
    assert_eq!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .transport_count(),
        2
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Exit,
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![transport_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    for unit_id in [unit_a, unit_b] {
        assert_eq!(game_logic.host_object(unit_id).unwrap().ai_state(), AIState::Exiting);
        assert_eq!(game_logic.host_object(unit_id).unwrap().transit.contained_by, Some(transport_id));
    }
    game_logic.update_ai(&[unit_a, unit_b], 1.0 / 30.0).unwrap();

    assert!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert!(game_logic.host_object(unit_a).unwrap().can_move());
    assert!(game_logic.host_object(unit_b).unwrap().can_move());
    assert_eq!(game_logic.transport_unloads(), 2);
}

#[test]
fn transport_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 1);
    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();

    let first_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("first");
    {
        let unit = game_logic.host_object_mut(first_id).unwrap();
        unit.targeting.target = Some(transport_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[first_id, transport_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .contained_units()
            .contains(&first_id)
    );

    let second_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("second");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: transport_id,
        },
        player_id: 0,
        command_id: 4,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![second_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let second = game_logic.host_object(second_id).expect("second after");
    assert_ne!(
        second.ai_state(),
        AIState::Entering,
        "full transport must reject Enter"
    );
    assert_ne!(second.targeting.target, Some(transport_id));
    assert_eq!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .transport_count(),
        1
    );
}

#[test]
fn overlord_bunker_without_bunker_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    // No portable rider means no redirected infantry container.
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), None);
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    let overlord = game_logic.host_object(overlord_id).expect("overlord");
    assert!(
        overlord.is_overlord_style_container(),
        "TestOverlord must mark overlord-style residual"
    );
    assert!(overlord.transit.passengers.overlord_portable_occupant.is_none());
    assert!(
        overlord.can_contain(),
        "unupgraded Overlord retains its literal portable payload interface"
    );
    assert_eq!(overlord.transport_capacity(), 1);
    assert!(!game_logic.can_unit_enter_normal_target(infantry_id, overlord_id));

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry");
    assert_ne!(
        infantry.ai_state(),
        AIState::Entering,
        "enter must be rejected without bunker residual"
    );
    assert_ne!(infantry.targeting.target, Some(overlord_id));
    assert_eq!(game_logic.overlord_bunker_enters(), 0);
}

#[test]
fn overlord_bunker_enter_sets_docked_state_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // C++ TransportContain requires the rider's controlling player to equal
    // the transport's; fixtures model that with a live China player.
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    // C++ ChinaTankOverlordBattleBunker TransportContain Slots = 5.
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .transit.passengers.overlord_portable_occupant
        .unwrap();
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    let overlord = game_logic.host_object(overlord_id).expect("overlord");
    assert!(overlord.can_contain());
    assert_eq!(overlord.transport_capacity(), 1);
    assert_eq!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .transport_capacity(),
        5
    );
    assert_eq!(overlord.transport_count(), 1);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry cmd");
    assert_eq!(
        infantry.ai_state(),
        AIState::Entering,
        "Enter command must start residual Overlord bunker enter"
    );
    assert_eq!(infantry.targeting.target, Some(overlord_id));

    game_logic
        .update_ai(&[infantry_id, overlord_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let overlord = game_logic.host_object(overlord_id).expect("overlord after");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id),
        "Overlord bunker residual must list loaded infantry"
    );
    assert_eq!(overlord.transport_count(), 1);
    assert!(overlord.transport_count() <= overlord.transport_capacity());

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(
        infantry.ai_state(),
        AIState::Docked,
        "infantry must be Docked after Overlord bunker residual load"
    );
    assert_eq!(infantry.transit.contained_by, Some(payload_id));
    assert!(!infantry.can_move(), "loaded units cannot move freely");
    assert_eq!(game_logic.overlord_bunker_enters(), 1);
    assert_eq!(
        game_logic.transport_loads(),
        0,
        "Overlord bunker enter must not count as generic transport load"
    );
    assert_eq!(
        game_logic.garrison_enters(),
        0,
        "Overlord bunker enter must not count as structure garrison"
    );
}

#[test]
fn overlord_bunker_payload_sink_does_not_transfer_ordinary_infantry_experience() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .transit.passengers.overlord_portable_occupant
        .unwrap();
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    {
        let overlord = game_logic.host_object_mut(overlord_id).expect("overlord");
        overlord.template_mut().veterancy.is_trainable = true;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[infantry_id, overlord_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let infantry = game_logic.host_object(infantry_id).expect("rider");
    assert_eq!(
        infantry.veterancy.experience_sink, None,
        "TransportContain infantry do not inherit the outer payload experience sink"
    );

    game_logic
        .host_object_mut(infantry_id)
        .unwrap()
        .template_mut()
        .veterancy.is_trainable = true;
    game_logic.award_experience(infantry_id, 40.0);
    let infantry = game_logic.host_object(infantry_id).expect("rider after xp");
    let overlord = game_logic.host_object(overlord_id).expect("tank after xp");
    assert_eq!(
        infantry.veterancy.experience.current, 40.0,
        "ordinary bunker infantry retain their kill XP"
    );
    assert_eq!(
        overlord.veterancy.experience.current, 0.0,
        "tank receives payload XP, not ordinary infantry XP"
    );
    assert_eq!(
        game_logic.host_object(payload_id).unwrap().veterancy.experience_sink,
        Some(overlord_id)
    );
    game_logic
        .host_object_mut(payload_id)
        .unwrap()
        .template_mut()
        .veterancy.is_trainable = true;
    game_logic.award_experience(payload_id, 20.0);
    assert_eq!(
        game_logic
            .host_object(overlord_id)
            .unwrap()
            .veterancy.experience
            .current,
        20.0
    );
}

#[test]
fn overlord_bunker_load_two_unload_both_free() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .transit.passengers.overlord_portable_occupant
        .unwrap();

    let unit_a = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit b");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    for unit_id in [unit_a, unit_b] {
        {
            let unit = game_logic.host_object_mut(unit_id).expect("unit mut");
            unit.targeting.target = Some(overlord_id);
            unit.set_ai_state(
                AIState::Entering,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, overlord_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let overlord = game_logic
        .host_object(overlord_id)
        .expect("overlord loaded");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .contains(&unit_a)
            && game_logic
                .host_object(payload_id)
                .unwrap()
                .contained_units()
                .contains(&unit_b),
        "both infantry must be loaded into Overlord bunker residual"
    );
    assert_eq!(overlord.transport_count(), 1);
    assert_eq!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .transport_count(),
        2
    );
    assert_eq!(game_logic.overlord_bunker_enters(), 2);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("loaded unit");
        assert_eq!(unit.ai_state(), AIState::Docked);
        assert_eq!(unit.transit.contained_by, Some(payload_id));
        assert!(!unit.can_move());
    }

    // Unload all (selected Overlord Evacuate residual).
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![overlord_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    for unit_id in [unit_a, unit_b] {
        assert_eq!(game_logic.host_object(unit_id).unwrap().ai_state(), AIState::Exiting);
        assert_eq!(game_logic.host_object(unit_id).unwrap().transit.contained_by, Some(payload_id));
    }
    game_logic.update_ai(&[unit_a, unit_b], 1.0 / 30.0).unwrap();

    let overlord = game_logic.host_object(overlord_id).expect("overlord empty");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .is_empty(),
        "evacuate must clear all Overlord bunker residual occupants"
    );
    assert_eq!(overlord.transport_count(), 1);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("freed unit");
        // C++ OpenContain::exitObjectViaDoor places the rider at ExitStart
        // and issues aiFollowPath to ExitEnd (OpenContain.cpp:915-1020);
        // the freed rider walks out instead of Idling in place.
        assert_eq!(
            unit.ai_state(),
            AIState::Moving,
            "unloaded unit must walk its exit path (C++ aiFollowPath)"
        );
        assert!(unit.transit.contained_by.is_none(), "contained_by must clear");
        assert!(unit.targeting.target.is_none());
        assert!(unit.can_move(), "unloaded unit must be free to move");
    }

    assert_eq!(game_logic.overlord_bunker_exits(), 2);
    assert_eq!(
        game_logic.transport_unloads(),
        0,
        "Overlord bunker unload must not count as generic transport unload"
    );
    assert_eq!(
        game_logic.garrison_exits(),
        0,
        "Overlord bunker unload must not count as garrison exit"
    );
}

#[test]
fn overlord_bunker_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(1));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .transit.passengers.overlord_portable_occupant
        .unwrap();

    let first_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("first");
    {
        let unit = game_logic.host_object_mut(first_id).unwrap();
        unit.targeting.target = Some(overlord_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[first_id, overlord_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .contains(&first_id)
    );

    let second_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(3.0, 0.0, 0.0))
        .expect("second");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 4,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![second_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let second = game_logic.host_object(second_id).expect("second after");
    assert_ne!(
        second.ai_state(),
        AIState::Entering,
        "full Overlord bunker residual must reject Enter"
    );
    assert_ne!(second.targeting.target, Some(overlord_id));
    assert_eq!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .transport_count(),
        1
    );
}

#[test]
fn overlord_bunker_rejects_vehicle_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .transit.passengers.overlord_portable_occupant
        .unwrap();
    let tank_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("tank");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 5,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let tank = game_logic.host_object(tank_id).expect("tank");
    assert_ne!(
        tank.ai_state(),
        AIState::Entering,
        "vehicles must not enter Overlord BattleBunker residual"
    );
    assert_eq!(game_logic.overlord_bunker_enters(), 0);
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .is_empty()
    );
}
