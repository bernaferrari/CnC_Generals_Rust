use super::*;

#[test]
fn troop_crawler_assault_keeps_wounded_and_retrieves_outside() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    // Clear payload and load two controlled infantry.
    let old_occ = game_logic
        .host_object(crawler_id)
        .map(|c| c.transit.occupants.clone())
        .unwrap_or_default();
    for oid in old_occ {
        if let Some((c, ownership_events, fixture_partition_c)) =
            game_logic.host_object_ownership_partition_mut(crawler_id)
        {
            c.remove_occupant_with_partition_owner(oid, ownership_events, fixture_partition_c);
        }
        if let Some((u, fixture_partition_u)) = game_logic.host_object_and_partition_mut(oid) {
            u.set_contained_by_with_partition_owner(None, true, fixture_partition_u);
        }
        game_logic.destroy_object(oid).unwrap();
    }
    let healthy_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("healthy");
    let wounded_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("wounded");
    {
        let h = game_logic.host_object_mut(healthy_id).unwrap();
        h.active_body_ledger.health.maximum = 100.0;
        h.active_body_ledger.health.current = 100.0;
    }
    {
        let w = game_logic.host_object_mut(wounded_id).unwrap();
        w.active_body_ledger.health.maximum = 100.0;
        w.active_body_ledger.health.current = 40.0; // < 0.5 ratio
    }
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(healthy_id));
        assert!(c.add_occupant(wounded_id));
    }
    {
        let (h, fixture_partition_h) = game_logic
            .host_object_and_partition_mut(healthy_id)
            .unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
    }
    {
        let (w, fixture_partition_w) = game_logic
            .host_object_and_partition_mut(wounded_id)
            .unwrap();
        w.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_w);
    }

    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");

    let ordered = game_logic.apply_troop_crawler_assault_deploy_for_test(crawler_id, enemy);
    assert_eq!(ordered, 1, "only healthy member should eject");
    assert!(
        game_logic
            .host_object(healthy_id)
            .map(|u| u.transit.contained_by.is_none())
            .unwrap_or(false),
        "healthy outside"
    );
    assert_eq!(
        game_logic
            .host_object(wounded_id)
            .and_then(|u| u.transit.contained_by),
        Some(crawler_id),
        "wounded stays aboard"
    );

    // Wound the outside healthy fighter → aiEnter walk, not teleport-board.
    let outside_pos = game_logic
        .host_object(healthy_id)
        .map(|u| u.get_position())
        .unwrap_or(Vec3::ZERO);
    {
        let h = game_logic.host_object_mut(healthy_id).unwrap();
        h.active_body_ledger.health.current = 30.0;
    }
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    {
        let h = game_logic.host_object(healthy_id).expect("wounded walker");
        assert!(
            h.transit.contained_by.is_none(),
            "wounded retrieve must not teleport-board"
        );
        assert_eq!(
            h.ai_state(),
            AIState::Entering,
            "wounded retrieve issues aiEnter"
        );
        assert_eq!(h.targeting.target, Some(crawler_id));
        assert!(
            (h.get_position() - outside_pos).length() < 0.5,
            "aiEnter must not snap the fighter onto the hull"
        );
    }
    assert!(game_logic.logistics.transports.troop_crawler.wounded_retrieves >= 1);
    // Second tick must not re-issue (already AI_ENTER).
    let retrieves = game_logic.logistics.transports.troop_crawler.wounded_retrieves;
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    assert_eq!(
        game_logic.logistics.transports.troop_crawler.wounded_retrieves, retrieves,
        "already-Entering members skip a second aiEnter"
    );

    // Complete the board, then full heal → aiExit walk (not 6wu pop).
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(healthy_id));
    }
    {
        let frame = game_logic.timing.frame;
        let (h, fixture_partition_h) = game_logic
            .host_object_and_partition_mut(healthy_id)
            .unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
        h.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        h.active_body_ledger.health.current = 100.0;
    }
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    {
        let crawler_pos = game_logic
            .host_object(crawler_id)
            .map(|c| c.get_position())
            .unwrap_or(Vec3::ZERO);
        let h = game_logic.host_object(healthy_id).expect("re-exit");
        assert!(h.transit.contained_by.is_none(), "full health re-exits to fight");
        assert_eq!(
            h.ai_state(),
            AIState::Moving,
            "healthy eject must walk ExitStart/End"
        );
        assert!(
            (h.get_position() - crawler_pos).length() < 1.0,
            "ExitStart is the hull, not a 6wu teleport"
        );
        let dest = h.movement.target_position.expect("ExitEnd dest");
        assert!(
            (dest - crawler_pos).length() > 6.5,
            "ExitEnd is past the old 6wu pop: dest={dest:?}"
        );
    }
    assert!(game_logic.logistics.transports.troop_crawler.healthy_redeploys > 0);
}

#[test]
fn troop_crawler_death_gives_final_orders() {
    use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    strip_troop_crawler_payload(&mut game_logic, crawler_id);
    let healthy_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("healthy");
    {
        let h = game_logic.host_object_mut(healthy_id).unwrap();
        h.active_body_ledger.health.maximum = 100.0;
        h.active_body_ledger.health.current = 100.0;
    }
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(healthy_id));
    }
    {
        let (h, fixture_partition_h) = game_logic
            .host_object_and_partition_mut(healthy_id)
            .unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
    }
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");

    assert_eq!(
        game_logic.apply_troop_crawler_assault_deploy_for_test(crawler_id, enemy),
        1
    );
    // The authored callback is onDie; direct destroyObject does not invoke it.
    let _ = game_logic.apply_owned_kill(
        crawler_id,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
    );
    let member = game_logic.host_object(healthy_id).expect("member");
    assert_eq!(
        member.orders.last_command_source, HUNT_CMD_FROM_PLAYER,
        "giveFinalOrders must stamp CMD_FROM_PLAYER"
    );
    assert!(
        member.targeting.target == Some(enemy)
            || matches!(member.ai_state(), AIState::Attacking | AIState::AttackMoving),
        "dead crawler hands the assault attack to the squad"
    );
}

#[test]
fn troop_crawler_new_members_do_not_eject_until_new_attack() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    strip_troop_crawler_payload(&mut game_logic, crawler_id);
    let fighter_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("fighter");
    let extra_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("extra");
    for id in [fighter_id, extra_id] {
        let u = game_logic.host_object_mut(id).unwrap();
        u.active_body_ledger.health.maximum = 100.0;
        u.active_body_ledger.health.current = 100.0;
    }
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(fighter_id));
    }
    {
        let (h, fixture_partition_h) = game_logic
            .host_object_and_partition_mut(fighter_id)
            .unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
    }
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    assert_eq!(
        game_logic.apply_troop_crawler_assault_deploy_for_test(crawler_id, enemy),
        1
    );

    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(extra_id));
    }
    {
        let (e, fixture_partition_e) = game_logic.host_object_and_partition_mut(extra_id).unwrap();
        e.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_e);
    }
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    assert_eq!(
        game_logic
            .host_object(extra_id)
            .and_then(|u| u.transit.contained_by),
        Some(crawler_id),
        "new members stay aboard during the current assault"
    );

    game_logic.assault_transport_on_player_attack(crawler_id);
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    assert!(
        game_logic
            .host_object(extra_id)
            .map(|u| u.transit.contained_by.is_none())
            .unwrap_or(false),
        "a fresh attack order ejects the boarded extras"
    );
}

#[test]
fn troop_crawler_target_death_retrieves_members() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    strip_troop_crawler_payload(&mut game_logic, crawler_id);
    let healthy_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("healthy");
    {
        let h = game_logic.host_object_mut(healthy_id).unwrap();
        h.active_body_ledger.health.maximum = 100.0;
        h.active_body_ledger.health.current = 100.0;
    }
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(healthy_id));
    }
    {
        let (h, fixture_partition_h) = game_logic
            .host_object_and_partition_mut(healthy_id)
            .unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
    }
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    assert_eq!(
        game_logic.apply_troop_crawler_assault_deploy_for_test(crawler_id, enemy),
        1
    );
    assert!(
        game_logic
            .host_object(healthy_id)
            .map(|u| u.transit.contained_by.is_none())
            .unwrap_or(false)
    );

    game_logic.destroy_object(enemy).unwrap();
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    {
        let h = game_logic.host_object(healthy_id).expect("retrieve");
        assert!(
            h.transit.contained_by.is_none(),
            "retrieveMembers must not teleport-board"
        );
        assert_eq!(
            h.ai_state(),
            AIState::Entering,
            "attack-object target death must retrieveMembers via aiEnter"
        );
        assert_eq!(h.targeting.target, Some(crawler_id));
    }
}

#[test]
fn troop_crawler_attack_move_continues_after_target_death() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    strip_troop_crawler_payload(&mut game_logic, crawler_id);
    let healthy_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("healthy");
    {
        let h = game_logic.host_object_mut(healthy_id).unwrap();
        h.active_body_ledger.health.maximum = 100.0;
        h.active_body_ledger.health.current = 100.0;
    }
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(healthy_id));
    }
    {
        let (h, fixture_partition_h) = game_logic
            .host_object_and_partition_mut(healthy_id)
            .unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
    }
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    game_logic.assault_transport_on_player_attack_move(crawler_id, Vec3::new(80.0, 0.0, 0.0));
    assert_eq!(
        game_logic.apply_troop_crawler_assault_deploy_for_test(crawler_id, enemy),
        1
    );

    game_logic.destroy_object(enemy).unwrap();
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    let crawler = game_logic.host_object(crawler_id).expect("crawler");
    assert!(
        matches!(crawler.ai_state(), AIState::AttackMoving),
        "attack-move assault continues toward the goal after the target dies"
    );
    assert!(
        game_logic
            .host_object(healthy_id)
            .map(|u| u.transit.contained_by.is_none())
            .unwrap_or(false),
        "attack-move does not retrieveMembers on target death"
    );
}

#[test]
fn troop_crawler_stop_retrieves_members() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    strip_troop_crawler_payload(&mut game_logic, crawler_id);
    let healthy_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("healthy");
    {
        let h = game_logic.host_object_mut(healthy_id).unwrap();
        h.active_body_ledger.health.maximum = 100.0;
        h.active_body_ledger.health.current = 100.0;
    }
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(healthy_id));
    }
    {
        let (h, fixture_partition_h) = game_logic
            .host_object_and_partition_mut(healthy_id)
            .unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
    }
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    assert_eq!(
        game_logic.apply_troop_crawler_assault_deploy_for_test(crawler_id, enemy),
        1
    );

    assert!(
        game_logic
            .unit_command_stop(crawler_id)
            .expect("checked Stop operation")
    );
    {
        let h = game_logic.host_object(healthy_id).expect("stop retrieve");
        assert!(
            h.transit.contained_by.is_none(),
            "Stop retrieveMembers must not teleport-board"
        );
        assert_eq!(
            h.ai_state(),
            AIState::Entering,
            "Stop on the crawler must retrieveMembers via aiEnter"
        );
        assert_eq!(h.targeting.target, Some(crawler_id));
    }
}

#[test]
fn troop_crawler_assault_walks_enter_and_exit() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);

    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    strip_troop_crawler_payload(&mut game_logic, crawler_id);
    let fighter = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("fighter");
    {
        let h = game_logic.host_object_mut(fighter).unwrap();
        h.active_body_ledger.health.maximum = 100.0;
        h.active_body_ledger.health.current = 100.0;
    }
    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(fighter));
    }
    {
        let (h, fixture_partition_h) = game_logic.host_object_and_partition_mut(fighter).unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
    }
    let enemy = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    assert_eq!(
        game_logic.apply_troop_crawler_assault_deploy_for_test(crawler_id, enemy),
        1
    );

    let ring_pos = game_logic
        .host_object(fighter)
        .map(|u| u.get_position())
        .unwrap_or(Vec3::ZERO);
    {
        let h = game_logic.host_object_mut(fighter).unwrap();
        h.active_body_ledger.health.current = 20.0;
    }
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    {
        let h = game_logic.host_object(fighter).expect("enter walk");
        assert!(h.transit.contained_by.is_none());
        assert_eq!(h.ai_state(), AIState::Entering);
        assert_eq!(h.targeting.target, Some(crawler_id));
        assert!(
            (h.get_position() - ring_pos).length() < 0.5,
            "wounded retrieve must not snap to hull"
        );
    }

    {
        let c = game_logic.host_object_mut(crawler_id).unwrap();
        assert!(c.add_occupant(fighter));
    }
    {
        let frame = game_logic.timing.frame;
        let (h, fixture_partition_h) = game_logic.host_object_and_partition_mut(fighter).unwrap();
        h.set_contained_by_with_partition_owner(Some(crawler_id), true, fixture_partition_h);
        h.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        h.active_body_ledger.health.current = 100.0;
    }
    game_logic
        .tick_assault_transport_updates()
        .expect("valid assault transport fixture");
    let crawler_pos = game_logic
        .host_object(crawler_id)
        .map(|c| c.get_position())
        .unwrap_or(Vec3::ZERO);
    let h = game_logic.host_object(fighter).expect("exit walk");
    assert!(h.transit.contained_by.is_none());
    assert_eq!(h.ai_state(), AIState::Moving);
    assert!((h.get_position() - crawler_pos).length() < 1.0);
    assert!((h.get_position() - (crawler_pos + Vec3::new(6.0, 0.0, 0.0))).length() > 1.0);
    let dest = h.movement.target_position.expect("ExitEnd");
    assert!((dest - crawler_pos).length() > 6.5);
}

#[test]
fn troop_crawler_rejects_vehicle_enter() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));

    // Free InitialPayload residual slots.
    {
        let occupants = game_logic
            .host_object(crawler_id)
            .map(|o| o.contained_units())
            .unwrap_or_default();
        if !occupants.is_empty() {
            use crate::command_system::{CommandType, GameCommand};
            game_logic.queue_command(GameCommand {
                command_type: CommandType::Evacuate,
                player_id: 1,
                command_id: 1,
                timestamp: std::time::SystemTime::now(),
                selected_units: vec![crawler_id],
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
            game_logic.process_commands();
        }
    }

    let loads_before = game_logic.troop_crawler_loads();
    let tank_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("tank");
    {
        let frame = game_logic.timing.frame;
        let unit = game_logic.host_object_mut(tank_id).unwrap();
        unit.targeting.target = Some(crawler_id);
        unit.set_ai_state(
            AIState::Entering,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[tank_id, crawler_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let crawler = game_logic.host_object(crawler_id).expect("crawler");
    assert!(
        !crawler.contained_units().contains(&tank_id),
        "vehicles must not enter Troop Crawler residual"
    );
    assert_eq!(
        game_logic.troop_crawler_loads(),
        loads_before,
        "vehicle enter must not count as troop crawler residual load"
    );
}
