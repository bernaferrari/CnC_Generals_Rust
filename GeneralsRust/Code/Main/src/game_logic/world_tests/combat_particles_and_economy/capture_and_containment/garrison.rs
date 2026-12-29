use super::*;

#[test]
fn garrison_enter_sets_garrisoned_state_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    let bunker = game_logic.host_object(bunker_id).expect("bunker");
    assert!(
        bunker.can_contain() && bunker.garrison_capacity() > 0,
        "TestBunker must be residual-garrisonable"
    );
    assert_eq!(bunker.garrison_count(), 0);
    let capacity = bunker.garrison_capacity();

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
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
        "Enter command must start residual enter"
    );
    assert_eq!(infantry.targeting.target, Some(bunker_id));

    // Walk-into-range residual: close enough that Entering completes this frame.
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let bunker = game_logic.host_object(bunker_id).expect("bunker after");
    assert!(
        bunker.contained_units().contains(&infantry_id),
        "bunker must list garrisoned infantry"
    );
    assert_eq!(bunker.garrison_count(), 1);
    assert!(
        bunker.garrison_count() <= capacity,
        "must respect residual capacity"
    );

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(
        infantry.ai_state(),
        AIState::Garrisoned,
        "infantry must be Garrisoned after enter residual"
    );
    assert_eq!(infantry.transit.contained_by, Some(bunker_id));
    assert!(!infantry.can_move(), "garrisoned units cannot move freely");
    assert_eq!(game_logic.garrison_enters(), 1);
}

#[test]
fn garrison_exit_frees_unit_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    // Force enter residual via Entering support-state.
    {
        let unit = game_logic
            .host_object_mut(infantry_id)
            .expect("infantry mut");
        unit.targeting.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned
    );
    assert_eq!(game_logic.garrison_enters(), 1);

    // Evacuate from selected bunker (structure inventory residual).
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bunker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // Evacuate enters AI_EXIT; capacity is released by the following update.
    assert_eq!(game_logic.host_object(infantry_id).unwrap().ai_state(), AIState::Exiting);
    game_logic.update_ai(&[infantry_id], 1.0 / 30.0).unwrap();

    let bunker = game_logic
        .host_object(bunker_id)
        .expect("bunker after exit");
    assert!(
        !bunker.contained_units().contains(&infantry_id),
        "evacuate must free garrison capacity"
    );
    assert_eq!(bunker.garrison_count(), 0);

    let infantry = game_logic.host_object(infantry_id).expect("infantry free");
    // C++ GarrisonContain::exitObjectViaDoor walks the occupant out
    // (burst/left/right); the unit is free but still completing its walk.
    assert_eq!(infantry.ai_state(), AIState::Moving);
    assert!(infantry.transit.contained_by.is_none());
    assert!(infantry.targeting.target.is_none());
    assert!(infantry.can_move(), "exited unit must be free to move");
    assert_eq!(game_logic.garrison_exits(), 1);
}

#[test]
fn garrison_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    // Shrink residual capacity to 1 for a fast full test.
    {
        let bunker = game_logic.host_object_mut(bunker_id).expect("bunker mut");
        if let Some(data) = bunker.work.building_data.as_mut() {
            data.max_garrison = 1;
        }
    }

    let first_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("first");
    {
        let unit = game_logic.host_object_mut(first_id).unwrap();
        unit.targeting.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[first_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&first_id)
    );

    let second_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("second");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
        },
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![second_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let second = game_logic.host_object(second_id).expect("second after");
    assert_ne!(
        second.ai_state(),
        AIState::Entering,
        "full garrison must reject Enter"
    );
    assert_ne!(second.targeting.target, Some(bunker_id));
    assert_eq!(
        game_logic.host_object(bunker_id).unwrap().garrison_count(),
        1,
        "capacity stays full at residual max"
    );
}

#[test]
fn garrison_rejects_vehicle_enter_structure() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("tank");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let tank = game_logic.host_object(tank_id).expect("tank");
    assert_ne!(tank.ai_state(), AIState::Entering);
    assert_ne!(tank.targeting.target, Some(bunker_id));
}

#[test]
fn garrison_really_damaged_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};
    use generals_sim::object::BodyDamageType;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    {
        let bunker = game_logic.host_object_mut(bunker_id).expect("bunker mut");
        bunker.internal_change_health(200.0 - bunker.active_body_ledger.health.current);
        assert_eq!(bunker.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
    }

    assert!(
        !game_logic.can_unit_enter_normal_target(infantry_id, bunker_id),
        "ReallyDamaged garrison must reject new occupants"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
        },
        player_id: 0,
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
        "Enter command must not start against a ReallyDamaged wreck"
    );
    assert_ne!(infantry.targeting.target, Some(bunker_id));
}

#[test]
fn garrison_really_damaged_edge_ejects_occupants() {
    use generals_sim::object::BodyDamageType;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    {
        let unit = game_logic
            .host_object_mut(infantry_id)
            .expect("infantry mut");
        unit.targeting.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned
    );
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id)
    );

    let (destroyed, _) = game_logic.apply_host_damage(bunker_id, 800.0).unwrap();
    assert!(!destroyed, "bunker must survive as a ReallyDamaged wreck");
    assert_eq!(
        game_logic.host_object(bunker_id).unwrap().active_body_ledger.body_damage_state,
        BodyDamageType::ReallyDamaged
    );
    // GarrisonContain.cpp:1724-1732 orders every passenger out on the edge
    // (orderAllPassengersToExit(CMD_FROM_AI, FALSE)). That command enters
    // AI_EXIT; it does not unlink the occupant inside the damage callback.
    let _ = game_logic.flush_pending_garrison_really_damaged_ejects();

    let infantry = game_logic.host_object(infantry_id).expect("infantry ordered");
    assert_eq!(infantry.transit.contained_by, Some(bunker_id));
    assert_eq!(infantry.ai_state(), AIState::Exiting);
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id)
    );

    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let bunker = game_logic.host_object(bunker_id).expect("bunker after");
    assert!(
        !bunker.contained_units().contains(&infantry_id),
        "the AI_EXIT update must eject once garrison door checks pass"
    );
    assert_eq!(bunker.garrison_count(), 0);

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert!(
        infantry.transit.contained_by.is_none(),
        "ejected occupant must leave the container"
    );
    assert_ne!(
        infantry.ai_state(),
        AIState::Garrisoned,
        "ejected occupant must not stay Garrisoned"
    );
}

#[test]
fn garrison_side_evacuation_consumes_the_driving_world_random_stream() {
    use game_engine::common::random_value::with_session_random;

    fn world(disposition: u8, seed: u32) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        ensure_test_infantry_template(&mut world);
        ensure_test_garrison_template(&mut world);
        let unit = world
            .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
            .unwrap();
        let bunker = world.create_object("TestBunker", Team::USA, Vec3::ZERO).unwrap();
        let infantry = world.host_object_mut(unit).unwrap();
        infantry.targeting.target = Some(bunker);
        infantry.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        world.update_ai(&[unit, bunker], 1.0 / 30.0).unwrap();
        assert_eq!(world.host_object(unit).unwrap().transit.contained_by, Some(bunker));
        world.host_object_mut(bunker).unwrap().set_garrison_evac_disposition(disposition);
        world.set_logic_random_seed(seed);
        (world, unit, bunker)
    }

    fn check_exit(
        world: &mut GameLogic,
        unit: ObjectId,
        bunker: ObjectId,
        ambient: &GameLogic,
        side: Option<f32>,
    ) {
        let mut rng = world.timing.logic_random.snapshot();
        let ambient_seed = ambient.timing.logic_random.seed_words();
        let expected = side.map(|sign| {
            let geometry = world.host_object(bunker).unwrap().geometry_info();
            let length = if geometry.authored { geometry.major_radius } else { 20.0 };
            let width = if geometry.authored { geometry.minor_radius } else { 10.0 };
            // GarrisonContain.cpp:1521-1527 draws door X/Y before walk X.
            let door = Vec3::new(
                rng.next_real(-length / 4.0, length / 4.0),
                0.0,
                rng.next_real(width / 2.0, 2.0 * width) * sign,
            );
            let walk = Vec3::new(rng.next_real(-length, length), 0.0, width * 10.0 * sign);
            (door, walk)
        });
        with_session_random(&ambient.timing.logic_random, || {
            world.walk_unit_via_open_contain_exit(unit, bunker);
        });
        assert_eq!(world.timing.logic_random.seed_words(), rng.seed_words(), "driving RNG");
        assert_eq!(ambient.timing.logic_random.seed_words(), ambient_seed, "enclosing RNG");
        let occupant = world.host_object(unit).unwrap();
        assert_eq!(occupant.transit.contained_by, None);
        if let Some((door, walk)) = expected {
            assert_eq!(occupant.get_position(), door);
            assert_eq!(occupant.movement.target_position, Some(walk));
        }
    }

    let (mut left, unit, bunker) = world(1, 17);
    let (mut right, right_unit, right_bunker) = world(2, 93);
    assert_eq!((unit, bunker), (right_unit, right_bunker));
    check_exit(&mut left, unit, bunker, &right, Some(1.0));
    check_exit(&mut right, unit, bunker, &left, Some(-1.0));

    let (mut center, unit, bunker) = world(3, 41);
    check_exit(&mut center, unit, bunker, &left, None);
}

#[test]
fn garrisonable_until_destroyed_still_allows_occupy_when_really_damaged() {
    use generals_sim::object::BodyDamageType;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    {
        let bunker = game_logic.host_object_mut(bunker_id).expect("bunker mut");
        bunker
            .template_mut()
            .add_kind_of(KindOf::GarrisonableUntilDestroyed);
        bunker.internal_change_health(200.0 - bunker.active_body_ledger.health.current);
        assert_eq!(bunker.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
    }

    assert!(
        game_logic.can_unit_enter_normal_target(infantry_id, bunker_id),
        "GARRISONABLE_UNTIL_DESTROYED must still accept occupants when ReallyDamaged"
    );

    {
        let unit = game_logic
            .host_object_mut(infantry_id)
            .expect("infantry mut");
        unit.targeting.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned,
        "Firebase-style bunker must still complete occupy"
    );
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id)
    );

    let (destroyed, _) = game_logic.apply_host_damage(bunker_id, 50.0).unwrap();
    assert!(!destroyed);
    assert_eq!(
        game_logic.host_object(bunker_id).unwrap().active_body_ledger.body_damage_state,
        BodyDamageType::ReallyDamaged
    );
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id),
        "GARRISONABLE_UNTIL_DESTROYED must not eject on ReallyDamaged"
    );
}

#[test]
fn garrison_fire_from_garrison_damages_nearby_enemy() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");

    // Equip residual weapon + force garrisoned state.
    {
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(infantry_id)
            .unwrap();
        crate::fixture_content::arm_with_stats(
            unit,
            // Instant-hit (WeaponSpeed 999999): a finite WeaponSpeed is C++
            // Weapon::fireWeaponTemplate delayed damage (distance / speed
            // frames), which one update_combat would not deliver.  A fresh
            // authored weapon is READY_TO_FIRE on the frame clock
            // (next_fire_frame 0), so no float last-fire leftover is needed.
            crate::game_logic::Weapon {
                damage: 40.0,
                range: 100.0,
                reload_time: 0.1,
                projectile_speed: 0.0,
                ..Default::default()
            },
        );
        unit.targeting.target = Some(bunker_id);
        unit.set_contained_by_with_partition_owner(Some(bunker_id), true, fixture_partition_unit);
        unit.set_ai_state(
            AIState::Garrisoned,
            0,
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
        let bunker = game_logic.host_object_mut(bunker_id).unwrap();
        assert!(bunker.add_occupant(infantry_id));
    }

    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);

    let _ = game_logic.update_combat(&[infantry_id, bunker_id, enemy_id], 1.0 / 30.0);

    let enemy_hp_after = game_logic
        .host_object(enemy_id)
        .map(|e| e.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        enemy_hp_after < enemy_hp_before,
        "garrison residual fire must damage nearby enemy (before={enemy_hp_before}, after={enemy_hp_after})"
    );
    assert!(
        game_logic.garrison_fires() > 0,
        "fire-from-garrison residual counter must advance"
    );
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned,
        "firing must not eject garrisoned unit"
    );
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().transit.contained_by,
        Some(bunker_id)
    );
}

#[test]
fn garrison_barracks_not_garrisonable() {
    let mut game_logic = GameLogic::new();
    ensure_test_barracks_template(&mut game_logic);
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("barracks");
    let barracks = game_logic.host_object(barracks_id).unwrap();
    assert!(
        !barracks.can_contain(),
        "faction barracks must not accept residual garrison"
    );
    assert_eq!(barracks.garrison_capacity(), 0);
}
