use super::*;

#[test]
fn overlord_propaganda_addon_heals_allies() {

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    // The host hull, the ally and the portable tower are all admitted content.
    game_logic.admit_object_ini_sources([(
        "TestPortablePropaganda.ini".into(),
        "Object TestOverlord\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 1100\nInitialHealth = 1100\nEnd\nBehavior = OverlordContain OverlordTag\n Slots = 1\n AllowInsideKindOf = PORTABLE_STRUCTURE\nEnd\nEnd\nObject TestTank\nKindOf = VEHICLE SELECTABLE SCORE\nBody = ActiveBody Body\nMaxHealth = 250\nInitialHealth = 250\nEnd\nEnd\nObject TestPortablePropaganda\nKindOf = PORTABLE_STRUCTURE SCORE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = PropagandaTowerBehavior Tower\nRadius = 150\nDelayBetweenUpdates = 2000\nHealPercentEachSecond = 1%\nEnd\nEnd\n".into(),
    )]).unwrap();
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::ZERO, None);
    let portable = game_logic
        .create_object("TestPortablePropaganda", Team::China, Vec3::ZERO)
        .expect("portable tower");
    game_logic.attach_overlord_portable_occupant(overlord_id, portable);
    assert!(game_logic.host_object(portable).unwrap()
        .authors_behavior_module("PropagandaTowerBehavior"));
    assert_eq!(game_logic.host_object(overlord_id).unwrap().transit.passengers.overlord_portable_occupant, Some(portable));

    let ally_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("ally");
    {
        let a = game_logic.host_object_mut(ally_id).unwrap();
        a.active_body_ledger.health.current = a.active_body_ledger.health.maximum * 0.5;
    }
    let hp_before = game_logic.host_object(ally_id).unwrap().active_body_ledger.health.current;
    // Pulse residual for 1 second (30 frames @ 1/30); frame 60 is first scan.
    game_logic.timing.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    let hp_after = game_logic.host_object(ally_id).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after > hp_before + 0.01,
        "propaganda addon must heal ally (before={hp_before} after={hp_after})"
    );
    assert!(
        game_logic.propaganda_heals() > 0,
        "propaganda residual honesty"
    );
}

#[test]
fn overlord_portable_addon_mirrors_host_body_damage() {
    use generals_sim::object::BodyDamageType;
    let mut game_logic = GameLogic::new();
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::ZERO, None);
    let mut turret = ThingTemplate::new("TestPortableGattling");
    turret.add_kind_of(KindOf::PortableStructure).set_health(1100.0);
    game_logic.definitions.templates.insert(turret.name.clone(), turret);
    let occupant = game_logic.create_object("TestPortableGattling", Team::China, Vec3::ZERO)
        .expect("portable gun");
    game_logic.attach_overlord_portable_occupant(overlord_id, occupant);

    let occupant_id = {
        let o = game_logic.host_object(overlord_id).unwrap();
        o.transit.passengers.overlord_portable_occupant
            .expect("portable occupant spawned")
    };
    {
        let addon = game_logic.host_object(occupant_id).unwrap();
        assert!(addon.is_kind_of(KindOf::PortableStructure));
        assert_eq!(addon.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
        assert_eq!(addon.transit.contained_by, Some(overlord_id));
    }

    {
        let o = game_logic.host_object_mut(overlord_id).unwrap();
        o.internal_change_health(o.active_body_ledger.health.maximum * 0.5 - o.active_body_ledger.health.current);
        assert_eq!(o.active_body_ledger.body_damage_state, BodyDamageType::Damaged);
    }
    game_logic.mirror_overlord_addon_damage_to_occupant(overlord_id);
    {
        let addon = game_logic.host_object(occupant_id).unwrap();
        assert_eq!(
            addon.active_body_ledger.body_damage_state,
            BodyDamageType::Damaged,
            "gattling addon must go yellow with the hull"
        );
    }

    {
        let o = game_logic.host_object_mut(overlord_id).unwrap();
        o.internal_change_health(o.active_body_ledger.health.maximum * 0.2 - o.active_body_ledger.health.current);
        assert_eq!(o.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
    }
    game_logic.mirror_overlord_addon_damage_to_occupant(overlord_id);
    {
        let addon = game_logic.host_object(occupant_id).unwrap();
        assert_eq!(
            addon.active_body_ledger.body_damage_state,
            BodyDamageType::ReallyDamaged,
            "gattling addon must go red with the hull"
        );
    }

    {
        let o = game_logic.host_object_mut(overlord_id).unwrap();
        o.internal_change_health(-o.active_body_ledger.health.current);
        o.status.destroyed = true;
        o.refresh_model_condition_bits();
        assert_eq!(o.active_body_ledger.body_damage_state, BodyDamageType::Rubble);
    }
    game_logic.mirror_overlord_addon_damage_to_occupant(overlord_id);
    {
        let addon = game_logic.host_object(occupant_id).unwrap();
        assert_eq!(
            addon.active_body_ledger.body_damage_state,
            BodyDamageType::ReallyDamaged,
            "portable addon must not be set to rubble by the host state change"
        );
    }
}

#[test]
fn emperor_innate_propaganda_and_helix_transport() {
    use crate::game_logic::host_overlord_addons::HELIX_TRANSPORT_SLOTS;

    // Emperor innate tower is the authored PropagandaTowerBehavior
    // on an OverlordContain host (TankGeneral.ini), not a name peel.
    let mut game_logic = GameLogic::new();
    game_logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "emperor.ini".into(),
                "Object Tank_ChinaTankEmperor\nKindOf = VEHICLE SELECTABLE SCORE\nBody = ActiveBody Body\nMaxHealth = 1100\nInitialHealth = 1100\nEnd\nBehavior = OverlordContain ModuleTag_06\nSlots = 1\nEnd\nBehavior = PropagandaTowerBehavior ModulePropaganda_04\nRadius = 150.0\nDelayBetweenUpdates = 2000\nHealPercentEachSecond = 1%\nEnd\nEnd\nObject TestAllyTank\nKindOf = VEHICLE SELECTABLE SCORE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
                    .to_string(),
            )])
            .unwrap(),
        )
        .unwrap();
    game_logic.add_player(Player::new(1, Team::China, "owner", true));
    let spawn = |game_logic: &mut GameLogic, name: &str, pos: Vec3| {
        game_logic
            .create_object_for_player_with_effects_checked(
                name,
                1,
                pos,
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap()
    };

    let emp_id = spawn(&mut game_logic, "Tank_ChinaTankEmperor", Vec3::new(0.0, 0.0, 0.0));
    {
        let e = game_logic.host_object(emp_id).unwrap();
        assert!(e.authors_innate_propaganda_tower());
    }

    let ally_id = spawn(&mut game_logic, "TestAllyTank", Vec3::new(10.0, 0.0, 0.0));
    {
        let a = game_logic.host_object_mut(ally_id).unwrap();
        a.active_body_ledger.health.current = a.active_body_ledger.health.maximum * 0.5;
    }
    let hp_before = game_logic.host_object(ally_id).unwrap().active_body_ledger.health.current;
    // C++ attemptHealingFromSoleBenefactor needs now > expiration (0) to claim.
    game_logic.timing.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    let hp_after = game_logic.host_object(ally_id).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after > hp_before + 0.01,
        "emperor innate propaganda must heal (before={hp_before} after={hp_after})"
    );

    let mut game_logic = GameLogic::new();
    // Helix transport.
    let mut helix_tpl = crate::game_logic::ThingTemplate::new("ChinaVehicleHelix");
    helix_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0);
    helix_tpl.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
    helix_tpl.transport.contain_module.is_helix_contain = true;
    helix_tpl.transport.contain_module.slots = Some(HELIX_TRANSPORT_SLOTS);
    game_logic
        .definitions.templates
        .insert("ChinaVehicleHelix".to_string(), helix_tpl);
    let helix_id = game_logic
        .create_object("ChinaVehicleHelix", Team::China, Vec3::new(100.0, 0.0, 0.0))
        .expect("helix");
    {
        let h = game_logic.host_object(helix_id).unwrap();
        assert!(h.transit.passengers.is_helix_transport);
        assert_eq!(h.transport_capacity(), HELIX_TRANSPORT_SLOTS);
        assert!(
            !h.transit.passengers.passengers_allowed_to_fire,
            "stock Helix fire is gated on Battle Bunker"
        );
    }
}

#[test]
fn battle_bus_capacity_and_flags_installed() {
    let mut game_logic = GameLogic::new();
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let bus = game_logic.host_object(bus_id).expect("bus");
    assert!(bus.is_battle_bus_style_container());
    assert!(bus.can_contain());
    assert_eq!(
        bus.transport_capacity(),
        crate::game_logic::host_battle_bus::BATTLE_BUS_TRANSPORT_SLOTS
    );
    assert!(bus.transit.passengers.passengers_allowed_to_fire);
    assert!(bus.transit.passengers.armed_riders_upgrade_weapon_set);
    assert!(!bus.test_weapon_condition(3));
}

#[test]
fn battle_bus_enter_sets_docked_and_upgrades_weapon_set() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // C++ objects always have a controlling player; register GLA so
    // create_object stamps owner and Enter resolves Allies.  Author the
    // TestInfantry metadata (KindOf + TransportSlotCount=1): C++
    // Object::getTransportSlotCount (Object.cpp:700-717) is the raw INI value
    // and a zero-slot source can never board a capacity-checked transport.
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    // Armed rider (rifle) so ArmedRidersUpgradeMyWeaponSet applies.
    {
        let unit = game_logic.host_object_mut(infantry_id).unwrap();
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 25.0,
                range: 100.0,
                reload_time: 0.5,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: bus_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[infantry_id, bus_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let bus = game_logic.host_object(bus_id).expect("bus after");
    assert!(bus.contained_units().contains(&infantry_id));
    assert_eq!(bus.transport_count(), 1);
    assert!(
        bus.test_weapon_condition(3),
        "armed riders must upgrade weapon set"
    );
    assert!(
        bus.armament.weapon.is_some(),
        "PLAYER_UPGRADE residual binds passenger dummy weapon"
    );

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(infantry.ai_state(), AIState::Docked);
    assert_eq!(infantry.transit.contained_by, Some(bus_id));
    assert_eq!(game_logic.battle_bus_loads(), 1);
    assert_eq!(
        game_logic.transport_loads(),
        0,
        "Battle Bus load must not count as generic transport load"
    );
}

#[test]
fn battle_bus_load_two_unload_both_free() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let unit_a = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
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
            unit.targeting.target = Some(bus_id);
            unit.set_ai_state(
                AIState::Entering,
                ai_entry_frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, bus_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let bus = game_logic.host_object(bus_id).expect("bus loaded");
    assert!(
        bus.contained_units().contains(&unit_a) && bus.contained_units().contains(&unit_b),
        "both infantry must be loaded into Battle Bus residual"
    );
    assert_eq!(bus.transport_count(), 2);
    assert_eq!(game_logic.battle_bus_loads(), 2);
    assert!(bus.test_weapon_condition(3));

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("loaded unit");
        assert_eq!(unit.ai_state(), AIState::Docked);
        assert_eq!(unit.transit.contained_by, Some(bus_id));
        assert!(!unit.can_move());
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 2,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // C++ TransportContain does not dump riders synchronously: Evacuate calls
    // orderAllPassengersToExit → aiExit per rider (OpenContain.cpp:1353-1371)
    // and each exit is paced by the transport exit door (TransportContain
    // ExitDelay). Advance frames so the exit door cycles both riders out and
    // their exit walks settle, matching the C++ stream and the Combat Chinook
    // residual twin below.
    // Each freed rider is observed walking its exit path; with a real
    // Locomotor the short walk then completes and the rider returns to Idle.
    let mut walked: Vec<ObjectId> = Vec::new();
    for _ in 0..60 {
        game_logic.timing.frame += 1;
        game_logic.update_movement_for_test(&[bus_id, unit_a, unit_b], 1.0 / 30.0);
        game_logic
            .update_ai(&[bus_id, unit_a, unit_b], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        for rider in [unit_a, unit_b] {
            let unit = game_logic.host_object(rider).expect("rider");
            if unit.transit.contained_by.is_none()
                && unit.ai_state() == AIState::Moving
                && !walked.contains(&rider)
            {
                walked.push(rider);
            }
        }
    }
    let bus = game_logic.host_object(bus_id).expect("bus empty");
    assert!(
        bus.contained_units().is_empty(),
        "evacuate must clear all Battle Bus residual occupants"
    );
    assert_eq!(bus.transport_count(), 0);
    assert!(
        !bus.test_weapon_condition(3),
        "weapon set upgrade must clear when empty"
    );

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("freed unit");
        // C++ OpenContain::exitObjectViaDoor places the rider at ExitStart and
        // issues aiFollowPath to ExitEnd (OpenContain.cpp:915-1020); the freed
        // rider walks its exit path instead of Idling in place.
        assert!(
            walked.contains(&unit_id),
            "unloaded unit must walk its exit path (C++ aiFollowPath)"
        );
        assert!(unit.can_move(), "unloaded unit must be free to move");
    }

    assert_eq!(game_logic.battle_bus_unloads(), 2);
    assert_eq!(
        game_logic.transport_unloads(),
        0,
        "Battle Bus unload must not count as generic transport unload"
    );
    assert_eq!(
        game_logic.garrison_exits(),
        0,
        "Battle Bus unload must not count as garrison exit"
    );
}

#[test]
fn battle_bus_passenger_fire_damages_nearby_enemy() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(1.0, 0.0, 0.0))
        .expect("infantry");
    let enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(infantry_id)
            .unwrap();
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 40.0,
                range: 100.0,
                reload_time: 0.1,
                // Instant-hit sentinel: the default 200/s delays a 30-unit shot.
                projectile_speed: 0.0,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        unit.targeting.target = Some(bus_id);
        unit.set_contained_by_with_partition_owner(Some(bus_id), true, fixture_partition_unit);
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
    {
        let bus = game_logic.host_object_mut(bus_id).unwrap();
        assert!(bus.add_occupant(infantry_id));
    }
    game_logic.refresh_battle_bus_armed_riders_weapon_set(bus_id);
    // Fire readiness is the frame clock: the rider's weapon is ready now.
    game_logic
        .host_object_mut(infantry_id)
        .unwrap()
        .armament.weapon
        .as_mut()
        .unwrap()
        .next_fire_frame = 0;

    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);

    let _ = game_logic.update_combat(&[infantry_id, bus_id, enemy_id], 1.0 / 30.0);
    game_logic.drain_pending_projectiles_into_combat();

    let enemy_hp_after = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        enemy_hp_after < enemy_hp_before,
        "Battle Bus passenger residual fire must damage nearby enemy (before={enemy_hp_before}, after={enemy_hp_after})"
    );
    let rider = game_logic.host_object(infantry_id).unwrap();
    assert_eq!(
        rider.transit.contained_by,
        Some(bus_id),
        "firing must not eject Battle Bus passenger"
    );
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().transit.contained_by,
        Some(bus_id)
    );
}

#[test]
fn battle_bus_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    // Fill all 8 residual slots.
    let mut loaded = Vec::new();
    for i in 0..crate::game_logic::host_battle_bus::BATTLE_BUS_TRANSPORT_SLOTS {
        let id = game_logic
            .create_object(
                "TestInfantry",
                Team::GLA,
                Vec3::new(1.0 + i as f32 * 0.1, 0.0, 0.0),
            )
            .expect("infantry");
        {
            let ai_entry_frame = game_logic.timing.frame;
            let unit = game_logic.host_object_mut(id).unwrap();
            unit.targeting.target = Some(bus_id);
            unit.set_ai_state(
                AIState::Entering,
                ai_entry_frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[id, bus_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        loaded.push(id);
    }
    assert_eq!(
        game_logic.host_object(bus_id).unwrap().transport_count(),
        crate::game_logic::host_battle_bus::BATTLE_BUS_TRANSPORT_SLOTS
    );

    let extra_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
        .expect("extra");
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: bus_id },
        player_id: 2,
        command_id: 9,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![extra_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let extra = game_logic.host_object(extra_id).expect("extra after");
    assert_ne!(
        extra.ai_state(),
        AIState::Entering,
        "full Battle Bus residual must reject Enter"
    );
    assert_eq!(
        game_logic.host_object(bus_id).unwrap().transport_count(),
        crate::game_logic::host_battle_bus::BATTLE_BUS_TRANSPORT_SLOTS
    );
    let _ = loaded;
}

#[test]
fn battle_bus_rejects_vehicle_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let tank_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("tank");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: bus_id },
        player_id: 2,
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
        "vehicles must not enter Battle Bus residual"
    );
    assert_eq!(game_logic.battle_bus_loads(), 0);
    assert!(
        game_logic
            .host_object(bus_id)
            .unwrap()
            .contained_units()
            .is_empty()
    );
}

#[test]
fn battle_bus_undead_body_first_life_converts_to_second_life() {
    let mut game_logic = GameLogic::new();
    game_logic.add_player(Player::new(1, Team::GLA, "Bus owner", true));
    ensure_test_battle_bus_template(&mut game_logic);
    game_logic.definitions.templates.get_mut("GLAVehicleBattleBus").unwrap().power_plant.energy_production = Some(20);
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    assert_eq!(game_logic.get_player(1).unwrap().power_produced, 20);
    {
        let bus = game_logic.host_object_mut(bus_id).unwrap();
        bus.active_body_ledger.health.maximum = 400.0;
        bus.active_body_ledger.health.current = 50.0;
        bus.template_mut().body.armor = 0.0;
    }
    // Lethal explosion should intercept → second life 650 HP full.
    // BattleBusSlowDeathBehavior.cpp:119 arms the driving match frame + 10.
    let damage_type = crate::game_logic::combat::DamageType::Explosive;
    let killed = game_logic
        .apply_owned_damage(
            bus_id,
            500.0,
            None,
            damage_type,
            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(damage_type),
            None,
            &crate::game_logic::object::DamageHitContext::new(None, None, damage_type),
        )
        .expect("receiving BattleBus body")
        .expect("receiving BattleBus damage result")
        .destroyed();
    assert!(!killed, "UndeadBody must intercept first lethal hit");
    let bus = game_logic.host_object(bus_id).unwrap();
    assert!(bus.is_alive());
    assert!(
        (bus.active_body_ledger.health.maximum - 650.0).abs() < 0.1,
        "second life max {}",
        bus.active_body_ledger.health.maximum
    );
    assert!((bus.active_body_ledger.health.current - 650.0).abs() < 0.1);
    assert!(bus.armament.upgrades.armor_set_second_life);
    let body = bus.condition.damage.battle_bus_body.as_ref().expect("body");
    assert!(body.is_second_life);
    // Tick drains pending passenger damage + progresses air time / land.
    for f in 1..40 {
        game_logic.timing.frame = f;
        game_logic.tick_battle_bus_slow_deaths_with_effects(&mut Default::default())
            .expect("battle bus slow death tick");
    }
    let bus = game_logic.host_object(bus_id).unwrap();
    let body = bus.condition.damage.battle_bus_body.as_ref().unwrap();
    assert!(
        body.landed_hulk,
        "first death should land after ground check"
    );
    assert!(bus.is_held_disabled());
    assert_eq!(game_logic.get_player(1).unwrap().power_produced, 0, "landing holds the bus before the next resource tick");
    assert!(
        bus.model_condition_bits
            & (1u128 << crate::game_logic::host_battle_bus::BATTLE_BUS_MC_BIT_SECOND_LIFE)
            != 0
    );
}

#[test]
fn battle_bus_undead_damages_passengers_and_empty_hulk_destroys() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::new(10.0, 10.0, 0.0));
    let rider_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(10.0, 12.0, 0.0))
        .expect("rider");
    {
        let bus = game_logic.host_object_mut(bus_id).unwrap();
        bus.active_body_ledger.health.maximum = 400.0;
        bus.active_body_ledger.health.current = 40.0;
        bus.template_mut().body.armor = 0.0;
    }
    {
        let r = game_logic.host_object_mut(rider_id).unwrap();
        r.active_body_ledger.health.maximum = 100.0;
        r.active_body_ledger.health.current = 100.0;
    }
    // Force dock.
    if let Some(bus) = game_logic.host_object_mut(bus_id) {
        if !bus.transit.occupants.contains(&rider_id) {
            bus.transit.occupants.push(rider_id);
        }
    }
    if let Some(r) = game_logic.host_object_mut(rider_id) {
        r.transit.contained_by = Some(bus_id);
    }
    // BattleBusSlowDeathBehavior.cpp:119 arms the driving match frame + 10.
    let damage_type = crate::game_logic::combat::DamageType::Explosive;
    let _ = game_logic
        .apply_owned_damage(
            bus_id,
            999.0,
            None,
            damage_type,
            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(damage_type),
            None,
            &crate::game_logic::object::DamageHitContext::new(None, None, damage_type),
        )
        .expect("receiving BattleBus body")
        .expect("receiving BattleBus damage result")
        .destroyed();
    // First tick applies 50% passenger damage.
    game_logic.timing.frame = 1;
    game_logic.tick_battle_bus_slow_deaths_with_effects(&mut Default::default())
        .expect("battle bus slow death tick");
    let rider_hp = game_logic
        .host_object(rider_id)
        .map(|r| r.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (rider_hp - 50.0).abs() < 0.5,
        "PercentDamageToPassengers 50% residual, got {rider_hp}"
    );
    // Unload rider so empty hulk can fire.
    if let Some(bus) = game_logic.host_object_mut(bus_id) {
        bus.transit.occupants.clear();
    }
    if let Some((r, fixture_partition_r)) = game_logic.host_object_and_partition_mut(rider_id) {
        r.set_contained_by_with_partition_owner(None, true, fixture_partition_r);
    }
    // Advance past ground check + land + empty delay.
    for f in 2..90 {
        game_logic.timing.frame = f;
        game_logic.tick_battle_bus_slow_deaths_with_effects(&mut Default::default())
            .expect("battle bus slow death tick");
    }
    let bus = game_logic
        .host_object(bus_id)
        .expect("body death precedes physical removal");
    assert_eq!(bus.active_body_ledger.health.current, 0.0);
    assert!(
        bus.status.on_die_started,
        "empty-hulk penalty must enter onDie"
    );
    assert_eq!(
        bus.status.death_type.ordinal(),
        15,
        "CPP DEATH_EXTRA_4 selects the real death module"
    );
    assert!(bus.condition.damage.battle_bus_body.as_ref().unwrap().is_real_death);
}

#[test]
fn battle_bus_unresistable_bypasses_undead_body() {
    let mut game_logic = GameLogic::new();
    let bus_id = create_test_battle_bus(&mut game_logic, Vec3::ZERO);
    {
        let bus = game_logic.host_object_mut(bus_id).unwrap();
        bus.active_body_ledger.health.maximum = 400.0;
        bus.active_body_ledger.health.current = 50.0;
        bus.template_mut().body.armor = 0.0;
    }
    let killed = {
        let (bus, health_events) = game_logic
            .host_object_and_health_events_mut(bus_id)
            .unwrap();
        bus.take_damage_from_typed(
            500.0,
            None,
            crate::game_logic::combat::DamageType::Unresistable,
            0,
            health_events,
        )
    };
    assert!(killed, "UNRESISTABLE must bypass UndeadBody");
}
