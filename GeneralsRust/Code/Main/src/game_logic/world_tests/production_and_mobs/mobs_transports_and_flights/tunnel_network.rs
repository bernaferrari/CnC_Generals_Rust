use super::*;

#[test]
fn tunnel_network_flags_and_capacity_installed() {
    let mut game_logic = GameLogic::new();
    let tunnel_id = create_test_tunnel_network(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let tunnel = game_logic.host_object(tunnel_id).expect("tunnel");
    assert!(tunnel.is_tunnel_network_style_container());
    assert!(tunnel.can_contain());
    assert_eq!(
        tunnel.garrison_capacity(),
        game_logic.economy.infrastructure.tunnel_network.capacity() as usize
    );
}

#[test]
fn tunnel_network_enter_sets_garrisoned_and_shared_pool() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // C++ objects always have a controlling player; register GLA so the
    // enter relationship resolves Allies (TransportContain owner gates).
    // Author the TestInfantry metadata (KindOf + TransportSlotCount=1): C++
    // Object::getTransportSlotCount (Object.cpp:700-717) is the raw INI value
    // and a zero-slot source can never board a capacity-checked container.
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let tunnel_id = create_test_tunnel_network(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: tunnel_id,
        },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[infantry_id, tunnel_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let tunnel = game_logic.host_object(tunnel_id).expect("tunnel after");
    assert!(
        tunnel.contained_units().contains(&infantry_id),
        "entry tunnel must list occupant"
    );
    let pool_key = tunnel.tunnel_system_key();
    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    // C++ TunnelContain::isGarrisonable is FALSE — occupants are DISABLED_HELD
    // and never shoot out of an entrance, so the host parks them Docked.
    assert_eq!(infantry.ai_state(), AIState::Docked);
    assert_eq!(infantry.transit.contained_by, Some(tunnel_id));
    assert!(!infantry.can_move());
    assert_eq!(game_logic.tunnel_network_enters(), 1);
    assert!(
        game_logic
            .tunnel_network_registry()
            .is_in_network(pool_key, infantry_id)
    );
}

#[test]
fn tunnel_control_bar_inventory_is_shared_player_pool() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    let tunnel_a = create_test_tunnel_network(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let tunnel_b = create_test_tunnel_network(&mut game_logic, Vec3::new(50.0, 0.0, 0.0));
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let key = game_logic
        .host_object(tunnel_a)
        .expect("a")
        .tunnel_system_key();
    game_logic.economy.infrastructure.tunnel_network.on_tunnel_created(key, tunnel_a);
    game_logic.economy.infrastructure.tunnel_network.on_tunnel_created(key, tunnel_b);
    assert!(
        game_logic
            .economy.infrastructure.tunnel_network
            .record_enter(key, infantry_id, tunnel_a)
    );
    assert_eq!(
        game_logic.host_authoritative_occupant_count(tunnel_a),
        Some(1)
    );
    assert_eq!(
        game_logic.host_authoritative_occupant_count(tunnel_b),
        Some(1)
    );
    assert_eq!(
        game_logic.host_authoritative_contained_units(tunnel_b),
        vec![infantry_id]
    );
}

#[test]
fn tunnel_network_cross_exit_enter_a_evacuate_b() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // Author TestInfantry metadata: C++ Object::getTransportSlotCount
    // (Object.cpp:700-717) is the raw INI value and a zero-slot source can
    // never board a capacity-checked container.
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let tunnel_a = create_test_tunnel_network(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let tunnel_b = create_test_tunnel_network(&mut game_logic, Vec3::new(200.0, 0.0, 0.0));
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    // Enter A.
    {
        let ai_entry_frame = game_logic.timing.frame;
        let unit = game_logic.host_object_mut(infantry_id).unwrap();
        unit.targeting.target = Some(tunnel_a);
        unit.set_ai_state(
            AIState::Entering,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[infantry_id, tunnel_a, tunnel_b], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    // C++ TunnelContain::isGarrisonable is FALSE — occupants are DISABLED_HELD.
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Docked
    );
    assert_eq!(game_logic.tunnel_network_enters(), 1);
    assert_eq!(game_logic.tunnel_network_cross_exits(), 0);

    // Evacuate B dumps shared pool at B (cross-tunnel residual).
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 2,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tunnel_b],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // The exit order reserves the door on the passenger's next AI tick.
    assert_eq!(game_logic.host_object(infantry_id).unwrap().ai_state(), AIState::Exiting);
    game_logic.update_ai(&[infantry_id], 1.0 / 30.0).unwrap();
    let infantry = game_logic.host_object(infantry_id).expect("exited");
    assert_eq!(
        infantry.ai_state(),
        AIState::Moving,
        "TunnelContain inherits OpenContain ExitStart/End walk"
    );
    assert!(infantry.transit.contained_by.is_none());
    assert!(infantry.can_move());
    // Dropped near tunnel B, not tunnel A.
    let pos = infantry.get_position();
    let b_pos = game_logic.host_object(tunnel_b).unwrap().get_position();
    let a_pos = game_logic.host_object(tunnel_a).unwrap().get_position();
    assert!(
        pos.distance(b_pos) < 20.0,
        "cross-exit must place unit near tunnel B (got dist {})",
        pos.distance(b_pos)
    );
    assert!(
        pos.distance(a_pos) > 100.0,
        "cross-exit must not leave unit at tunnel A"
    );
    assert!(
        !game_logic
            .host_object(tunnel_a)
            .unwrap()
            .contained_units()
            .contains(&infantry_id),
        "entry tunnel A capacity freed"
    );
    assert_eq!(game_logic.tunnel_network_exits(), 1);
    assert_eq!(game_logic.tunnel_network_cross_exits(), 1);
}

#[test]
fn tunnel_network_shared_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // Author TestInfantry metadata: C++ Object::getTransportSlotCount
    // (Object.cpp:700-717) is the raw INI value and a zero-slot source can
    // never board a capacity-checked container.
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let tunnel_a = create_test_tunnel_network(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let tunnel_b = create_test_tunnel_network(&mut game_logic, Vec3::new(50.0, 0.0, 0.0));

    let cap = game_logic.economy.infrastructure.tunnel_network.capacity() as usize;
    let mut unit_ids = Vec::new();
    for i in 0..cap {
        // Fill half via A, half via B to prove shared pool.
        // Spawn near the chosen tunnel so enter-range residual succeeds.
        let tunnel = if i < cap / 2 { tunnel_a } else { tunnel_b };
        let base = if i < cap / 2 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            Vec3::new(51.0, 0.0, 0.0)
        };
        let id = game_logic
            .create_object(
                "TestInfantry",
                Team::GLA,
                base + Vec3::new(i as f32 * 0.1, 0.0, 0.0),
            )
            .expect("infantry");
        unit_ids.push(id);
        {
            let ai_entry_frame = game_logic.timing.frame;
            let unit = game_logic.host_object_mut(id).unwrap();
            unit.targeting.target = Some(tunnel);
            unit.set_ai_state(
                AIState::Entering,
                ai_entry_frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[id, tunnel_a, tunnel_b], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
    assert_eq!(game_logic.tunnel_network_enters() as usize, cap);
    let pool_key = game_logic
        .host_object(tunnel_a)
        .expect("tunnel a")
        .tunnel_system_key();
    assert!(!game_logic.tunnel_network_registry().has_capacity(pool_key));

    let overflow = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(3.0, 0.0, 0.0))
        .expect("overflow");
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: tunnel_a,
        },
        player_id: 2,
        command_id: 99,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![overflow],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // Enter command may still set Entering, but AI must reject capacity.
    game_logic
        .update_ai(&[overflow, tunnel_a, tunnel_b], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let overflow_obj = game_logic.host_object(overflow).unwrap();
    assert_ne!(
        overflow_obj.ai_state(),
        AIState::Garrisoned,
        "11th unit must not enter shared tunnel pool"
    );
    assert_eq!(
        game_logic.tunnel_network_enters() as usize,
        cap,
        "enter counter must not grow past capacity"
    );
}

#[test]
fn tunnel_network_rejects_aircraft() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_aircraft_template(&mut game_logic);
    let tunnel_id = create_test_tunnel_network(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let air_id = game_logic
        .create_object("TestAircraft", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("aircraft");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: tunnel_id,
        },
        player_id: 2,
        command_id: 5,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![air_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let air = game_logic.host_object(air_id).expect("aircraft");
    assert_ne!(
        air.ai_state(),
        AIState::Entering,
        "aircraft must not enter tunnel residual"
    );
    assert_eq!(game_logic.tunnel_network_enters(), 0);
}

#[test]
fn a_rally_point_on_a_tunnel_leads_inside_even_before_it_is_finished() {
    let mut game_logic = GameLogic::new();
    game_logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let flag = Vec3::new(200.0, 0.0, 200.0);
    let factory = create_test_tunnel_network(&mut game_logic, Vec3::new(600.0, 0.0, 600.0));
    let tunnel = create_test_tunnel_network(&mut game_logic, flag);
    let door = Vec3::new(202.0, 0.0, 200.0);
    let rebel = game_logic.create_object("TestInfantry", Team::GLA, door).unwrap();
    let stopped = game_logic.create_object("TestInfantry", Team::GLA, door + Vec3::Z * 5.0).unwrap();

    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    game_logic.objects.get_mut(&tunnel).unwrap().status.under_construction = true;
    assert_eq!(game_logic.shelter_at(factory, flag), Some(tunnel));
    assert!(game_logic.send_inside(rebel, factory, flag, door));
    assert!(game_logic.send_inside(stopped, factory, flag, door));
    game_logic.tick_shelters().unwrap();
    assert_eq!(game_logic.logistics.field_operations.fieldcraft.inbound.len(), 2, "both wait for the tunnel to open");
    assert_ne!(game_logic.host_object(rebel).unwrap().ai_state(), AIState::Entering);

    assert!(game_logic.unit_command_stop(stopped).unwrap());
    assert_eq!(game_logic.logistics.field_operations.fieldcraft.inbound.len(), 1, "Stop cancels only this unit's rally");
    game_logic.objects.get_mut(&tunnel).unwrap().status.under_construction = false;
    game_logic.tick_shelters().unwrap();
    assert!(game_logic.logistics.field_operations.fieldcraft.inbound.is_empty());
    assert_eq!(game_logic.host_object(rebel).unwrap().ai_state(), AIState::Entering);
    let stopped = game_logic.host_object(stopped).unwrap();
    assert_eq!(stopped.ai_state(), AIState::Idle);
    assert!(stopped.targeting.target.is_none() && stopped.motion.navigation.requested_destination.is_none());
}
