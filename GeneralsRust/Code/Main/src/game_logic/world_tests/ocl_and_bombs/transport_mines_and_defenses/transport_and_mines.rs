use super::*;

#[test]
fn dozer_acquires_admitted_mine_not_retail_named_non_mine() {
    let source = "Object TestDozer\n  KindOf = VEHICLE SELECTABLE DOZER SCORE\n  Body = ActiveBody BodyTag\n    MaxHealth = 300\n    InitialHealth = 300\n  End\nEnd\nObject RenamedBuriedCharge\n  KindOf = MINE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\n  Behavior = MinefieldBehavior MineTag\n    NumVirtualMines = 3\n  End\nEnd\nObject ChinaStandardMine\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\nEnd\n";
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(source, "mine-acquire.ini").unwrap();
    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    ensure_test_player_for_team(&mut world, Team::GLA);
    world.get_player_mut(0).unwrap().set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    world.get_player_mut(2).unwrap().set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
    for name in ["TestDozer", "RenamedBuriedCharge", "ChinaStandardMine"] {
        let definition = parser.get_definition(name).unwrap();
        let template = GameLogic::build_template_from_object_definition(name, definition, None);
        world.definitions.templates.insert(name.into(), template);
    }
    world.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([
            ("mine-acquire.ini".into(), source.to_owned()),
        ]).unwrap(),
    ).unwrap();
    let dozer = world.create_object("TestDozer", Team::USA, Vec3::ZERO).unwrap();
    assert!(world.host_object(dozer).unwrap().is_alive());
    let impostor = world.create_object("ChinaStandardMine", Team::GLA, Vec3::new(5.0, 0.0, 0.0)).unwrap();
    assert!(world.host_object(impostor).unwrap().effects.mine_data.is_none());
    assert_eq!(world.find_dozer_bored_mine_target(dozer), None);
    let allied = world.create_object("RenamedBuriedCharge", Team::USA, Vec3::new(6.0, 0.0, 0.0)).unwrap();
    assert_eq!(world.host_object(allied).unwrap().effects.mine_data.as_ref().unwrap().num_virtual_mines, 3);
    assert_eq!(world.find_dozer_bored_mine_target(dozer), None);
    let enemy = world.create_object("RenamedBuriedCharge", Team::GLA, Vec3::new(10.0, 0.0, 0.0)).unwrap();
    assert!(world.host_object(enemy).unwrap().is_alive());
    assert_eq!(world.find_dozer_bored_mine_target(dozer), Some(enemy));
}

#[test]
fn listening_outpost_transport_load_unload() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_TRANSPORT_SLOTS;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    let outpost_id = create_test_listening_outpost(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));

    // Evacuate InitialPayload residual TankHunters to free slots for transport test.
    {
        let occupants = game_logic
            .host_object(outpost_id)
            .map(|o| o.contained_units())
            .unwrap_or_default();
        assert_eq!(occupants.len(), 2, "the outpost must start with both passengers");
        for id in &occupants {
            assert_eq!(game_logic.host_object(*id).unwrap().motion.locomotor.cur_locomotor_name.as_deref(),
                Some(crate::game_logic::locomotor_bootstrap::MISSILE_DEFENDER_LOCOMOTOR));
        }
        {
            game_logic.queue_command(GameCommand {
                command_type: CommandType::Evacuate,
                player_id: 1,
                command_id: 1,
                timestamp: std::time::SystemTime::now(),
                selected_units: vec![outpost_id],
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
            game_logic.process_commands();
            // C++ TransportContain files riders out over frames (door
            // reservation, TransportContain.cpp orderAllPassengersToExit);
            // each passenger polls its own AI_EXIT state. Mirror
            // the tick until the InitialPayload riders are all out.
            for _ in 0..30 {
                game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
                game_logic.drain_pending_transport_exits_for_test();
                let riders = game_logic.host_object(outpost_id).unwrap().contained_units();
                game_logic.update_ai(&riders, 1.0 / 30.0).expect("rider AI_EXIT update");
            }
        }
    }
    {
        let outpost = game_logic.host_object(outpost_id).expect("outpost");
        assert_eq!(
            outpost.transport_count(),
            0,
            "evacuate must free Listening Outpost residual slots"
        );
    }

    let unit_a = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit b");

    for unit_id in [unit_a, unit_b] {
        {
            let ai_entry_frame = game_logic.timing.frame;
            let unit = game_logic.host_object_mut(unit_id).expect("unit mut");
            crate::fixture_content::arm_with_stats(
                unit,
                crate::game_logic::Weapon {
                    damage: 20.0,
                    range: 80.0,
                    reload_time: 0.5,
                    ..Default::default()
                },
            );
            unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
            unit.targeting.target = Some(outpost_id);
            unit.set_ai_state(
                AIState::Entering,
                ai_entry_frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, outpost_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let outpost = game_logic.host_object(outpost_id).expect("outpost loaded");
    assert!(
        outpost.contained_units().contains(&unit_a) && outpost.contained_units().contains(&unit_b),
        "both infantry must load into Listening Outpost residual"
    );
    assert_eq!(outpost.transport_count(), LISTENING_OUTPOST_TRANSPORT_SLOTS);
    assert_eq!(game_logic.listening_outpost_loads(), 2);
    assert!(
        outpost.test_weapon_condition(3),
        "armed riders must upgrade Listening Outpost weapon set"
    );
    assert!(
        outpost
            .armament.weapon
            .as_ref()
            .map(|w| { crate::game_logic::host_combat_chinook::is_passenger_dummy_weapon(w) })
            .unwrap_or(false),
        "ListeningOutpostUpgradedDummyWeapon residual bind"
    );
    assert!(
        game_logic.listening_outpost_weapon_set_upgrades() >= 1,
        "weapon-set upgrade counter"
    );

    // Capacity full: third infantry rejected residual.
    let unit_c = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(3.0, 0.0, 0.0))
        .expect("unit c");
    {
        let ai_entry_frame = game_logic.timing.frame;
        let unit = game_logic.host_object_mut(unit_c).unwrap();
        unit.targeting.target = Some(outpost_id);
        unit.set_ai_state(
            AIState::Entering,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[unit_c, outpost_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    {
        let outpost = game_logic.host_object(outpost_id).expect("full");
        assert_eq!(outpost.transport_count(), LISTENING_OUTPOST_TRANSPORT_SLOTS);
        assert!(!outpost.contained_units().contains(&unit_c));
    }

    // Unload residual.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![outpost_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // Door-reservation residual files the second rider out over frames
    // (drain_pending_transport_exits, world_tick/movement.rs); each exited
    // rider then walks out its exit-door order to completion like the world
    // tick's movement update before going Idle. C++ AIExitState hands the
    // rider to aiFollowPath (OpenContain.cpp:915-1020 exitObjectViaDoor) and
    // the walk-out completes into AI_IDLE only when the path finishes
    // (AIFollowPathState SUCCESS), so tick until both riders settle.
    for _ in 0..120 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        game_logic.drain_pending_transport_exits_for_test();
        game_logic.update_movement_for_test(&[unit_a, unit_b], 1.0 / 30.0);
        game_logic
            .update_ai(&[unit_a, unit_b], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        let both_idle = [unit_a, unit_b].iter().all(|&id| {
            game_logic
                .host_object(id)
                .map(|u| u.ai_state() == AIState::Idle)
                .unwrap_or(true)
        });
        if both_idle {
            break;
        }
    }

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("free unit");
        assert_eq!(unit.ai_state(), AIState::Idle);
        assert!(unit.transit.contained_by.is_none());
        assert!(unit.can_move());
    }
    {
        let outpost = game_logic.host_object(outpost_id).expect("empty");
        assert_eq!(outpost.transport_count(), 0);
        assert!(
            !outpost.test_weapon_condition(3),
            "no armed riders → clear PLAYER_UPGRADE residual"
        );
    }
    assert!(
        game_logic.listening_outpost_unloads() >= 2,
        "unload residual honesty counter"
    );
    assert!(
        game_logic.listening_outpost_loads() == 2
            && game_logic.listening_outpost_unloads() >= 2,
        "load/unload counters"
    );
}

#[test]
fn listening_outpost_rejects_vehicle_enter() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    let outpost_id = create_test_listening_outpost(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));

    // Free InitialPayload residual slots.
    {
        let occupants = game_logic
            .host_object(outpost_id)
            .map(|o| o.contained_units())
            .unwrap_or_default();
        if !occupants.is_empty() {
            use crate::command_system::{CommandType, GameCommand};
            game_logic.queue_command(GameCommand {
                command_type: CommandType::Evacuate,
                player_id: 1,
                command_id: 1,
                timestamp: std::time::SystemTime::now(),
                selected_units: vec![outpost_id],
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
            game_logic.process_commands();
        }
    }

    let loads_before = game_logic.listening_outpost_loads();
    let tank_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("tank");
    {
        let ai_entry_frame = game_logic.timing.frame;
        let unit = game_logic.host_object_mut(tank_id).unwrap();
        unit.targeting.target = Some(outpost_id);
        unit.set_ai_state(
            AIState::Entering,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[tank_id, outpost_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let outpost = game_logic.host_object(outpost_id).expect("outpost");
    assert!(
        !outpost.contained_units().contains(&tank_id),
        "vehicles must not enter Listening Outpost residual"
    );
    assert_eq!(
        game_logic.listening_outpost_loads(),
        loads_before,
        "vehicle enter must not count as Listening Outpost load"
    );
}

#[test]
fn mine_place_enemy_triggers_damage() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mine_id = game_logic
        .place_land_mine(Team::USA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("place mine");
    assert_eq!(game_logic.mine_places(), 1);

    let mine = game_logic.host_object(mine_id).expect("mine object");
    assert!(
        mine.effects.mine_data.is_some(),
        "placed mine must carry residual mine_data"
    );
    let trigger = mine.effects.mine_data.as_ref().unwrap().trigger_range;
    assert!(trigger > 0.0);

    // Enemy infantry outside range: no detonation.
    let enemy_id = game_logic
        .create_object(
            "TestInfantry",
            Team::GLA,
            Vec3::new(trigger + 50.0, 0.0, 0.0),
        )
        .expect("enemy");
    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        game_logic.mine_proximity_detonations(),
        0,
        "out-of-range enemy must not trigger"
    );
    assert!(game_logic.host_object(mine_id).unwrap().is_alive());

    // Move enemy into trigger range.
    {
        let (enemy, fixture_partition_enemy) =
            game_logic.host_object_and_partition_mut(enemy_id).unwrap();
        enemy.set_position_with_partition_owner(
            Vec3::new(trigger * 0.25, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_enemy,
        );
    }
    game_logic.update_mines_and_demo_traps().unwrap();

    assert_eq!(
        game_logic.mine_proximity_detonations(),
        1,
        "in-range enemy must proximity-detonate"
    );
    assert!(
        game_logic.mine_places() > 0
        && game_logic.mine_proximity_detonations() > 0,
        "place+trigger honesty"
    );

    let enemy = game_logic.host_object(enemy_id).expect("enemy after");
    assert!(
        enemy.active_body_ledger.health.current < health_before || !enemy.is_alive() || enemy.status.destroyed,
        "enemy must take residual mine damage"
    );

    // Mine marked detonated / destroyed.
    if let Some(mine) = game_logic.host_object(mine_id) {
        assert!(
            mine.effects.mine_data.as_ref().map(|d| d.detonated).unwrap_or(true) || mine.status.destroyed
        );
    }
}

#[test]
fn mine_ally_does_not_trigger_land_mine() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mine_id = game_logic
        .place_land_mine(Team::USA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("mine");
    let ally_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("ally");

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(game_logic.mine_proximity_detonations(), 0);
    assert!(game_logic.host_object(mine_id).unwrap().is_alive());
    assert!(game_logic.host_object(ally_id).unwrap().is_alive());
}

#[test]
fn mine_same_faction_enemy_triggers_land_mine() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut usa_a = Player::new(0, Team::USA, "USA-A", true);
    usa_a.alliance_team = 1;
    game_logic.add_player(usa_a);
    let mut usa_b = Player::new(1, Team::USA, "USA-B", false);
    usa_b.alliance_team = 2;
    game_logic.add_player(usa_b);

    let mine_id = game_logic
        .create_object_for_player("TestLandMine", 0, Vec3::new(0.0, 0.0, 0.0))
        .or_else(|| {
            game_logic.ensure_mine_template(
                "TestLandMine",
                crate::game_logic::host_mines::HostMineKind::LandMine,
            );
            game_logic.create_object_for_player("TestLandMine", 0, Vec3::new(0.0, 0.0, 0.0))
        })
        .expect("mine");
    {
        let mine = game_logic.host_object_mut(mine_id).expect("mine mut");
        mine.effects.mine_data = Some(Box::new(crate::game_logic::host_mines::HostMineData::land_mine()));
    }
    let enemy_id = game_logic
        .create_object_for_player("TestInfantry", 1, Vec3::new(1.0, 0.0, 0.0))
        .expect("same-faction enemy");

    assert_eq!(
        game_logic.player_relationship(0, 1),
        game_engine::common::game_common::Relationship::Enemies
    );

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        game_logic.mine_proximity_detonations(),
        1,
        "same-faction ENEMIES must proximity-detonate"
    );
    let _ = enemy_id;
    assert!(
        game_logic.host_object(mine_id).is_none_or(|mine| mine
            .effects.mine_data
            .as_ref()
            .is_some_and(|d| d.detonated)
            || mine.status.destroyed),
        "same-faction ENEMIES must trip the mine"
    );
}

#[test]
fn cluster_mines_special_power_places_mines() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::{
        SpecialPowerModuleKind, SpecialPowerModuleMetadata, host_mines::CLUSTER_MINE_COUNT,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_structure_template(&mut game_logic);
    // C++ SpecialPower.cpp:308 canUseSpecialPower: the caster must carry the
    // SpecialPowerModule for the command; stamp ClusterMines on the template.
    if let Some(t) = game_logic.definitions.templates.get_mut("TestBuilding") {
        t.powers.special_power_modules.push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_SpecialPowerClusterMines".into()),
            module_kind: SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: "SpecialPowerClusterMines".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::ClusterMines),
            reload_time_frames: 0,
            required_science: Some("SCIENCE_ClusterMines".into()),
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    }

    // Ensure controlling player + science (SCIENCE_ClusterMines gate).
    if game_logic.get_player(0).is_none() {
        game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    }
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_ClusterMines");
    }

    // Caster that can fire special powers (player_id 0 → Team::USA ownership).
    let caster_id = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).unwrap();
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
    }

    // Mirror cluster_mines_flight_places_field geometry: the cargo bomb impact
    // must land far enough from the caster that no SmartBorder spot is
    // structure-skipped (mine_spot_blocked under-structure residual).
    let target = Vec3::new(180.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::ClusterMines,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // DeliverPayload residual: cargo plane drops bomb then mines place on impact.
    assert!(
        game_logic.special_ops.deliveries.cluster_mines.transports_spawned >= 1
            || game_logic.mine_places() as usize >= 1,
        "ClusterMines must spawn cargo residual or place mines"
    );
    for f in 0..400 {
        game_logic.timing.frame = f;
        let _ = game_logic.update_cluster_mines_flights();
        if game_logic.special_ops.deliveries.cluster_mines.minefields_placed >= 1
            || game_logic.mine_places() as usize >= CLUSTER_MINE_COUNT
        {
            break;
        }
    }

    assert!(
        game_logic.mine_places() as usize >= CLUSTER_MINE_COUNT,
        "ClusterMines must place residual mine ring (got {})",
        game_logic.mine_places()
    );

    let mine_count = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| {
            o.effects.mine_data
                .as_ref()
                .map(|d| {
                    d.kind == crate::game_logic::host_mines::HostMineKind::LandMine && d.is_active()
                })
                .unwrap_or(false)
        })
        .count();
    assert!(
        mine_count >= CLUSTER_MINE_COUNT,
        "expected live residual mines, got {mine_count}"
    );
}
