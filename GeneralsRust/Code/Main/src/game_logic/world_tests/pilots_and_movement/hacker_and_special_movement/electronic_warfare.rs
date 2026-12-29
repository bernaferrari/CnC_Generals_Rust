use super::*;

#[test]
fn laser_abort_resets_primary_weapon_lock() {
    use crate::game_logic::WeaponLockType;
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut md = ThingTemplate::new("AmericaInfantryMissileDefender");
    md.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .definitions.templates
        .insert("AmericaInfantryMissileDefender".into(), md);
    let md_id = game_logic
        .create_object(
            "AmericaInfantryMissileDefender",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("md");
    let tgt_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("tgt");
    {
        let md = game_logic.host_object_mut(md_id).expect("md");
        md.armament.weapon = Some(crate::game_logic::Weapon {
            damage: 10.0,
            range: 200.0,
            ..crate::game_logic::Weapon::default()
        });
        md.armament.secondary_weapon = md.armament.weapon.clone().map(Box::new);
        let _ = md.set_weapon_lock(1, WeaponLockType::LockedTemporarily);
    }
    assert!(game_logic.activate_missile_defender_laser_guided(md_id, tgt_id));
    if let Some(tgt) = game_logic.host_object_mut(tgt_id) {
        tgt.set_status_stealthed(true);
        tgt.set_status_detected(false);
    }
    game_logic
        .update_ai(&[md_id, tgt_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let md = game_logic.host_object(md_id).expect("md");
    assert_eq!(md.armament.firing.weapon_lock_slot, 0, "laser abort must lock PRIMARY");
    assert_eq!(md.armament.firing.weapon_lock_type, WeaponLockType::LockedTemporarily);
}

#[test]
fn disable_vehicle_hack_command_disables_after_reach() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_black_lotus_template(&mut game_logic);

    // China Lotus vs GLA vehicle.
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(190.0, 0.0, 0.0),
        )
        .expect("lotus should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    let initial_health = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .active_body_ledger.health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DisableVehicleHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // Confirm command was accepted (pending special ability + SpecialAbility state).
    {
        let lotus = game_logic
            .host_object(lotus_id)
            .expect("lotus should exist");
        assert_eq!(
            lotus.ai_state(),
            AIState::SpecialAbility,
            "disable hack must enter SpecialAbility on issue"
        );
        assert_eq!(lotus.targeting.target, Some(target_id));
    }
    assert!(
        !game_logic
            .host_object(target_id)
            .expect("target")
            .is_hacked_disabled(),
        "disable hack must not apply immediately on command issue"
    );
    assert_eq!(game_logic.hero_abilities().vehicle_disables, 0);

    // Beyond StartAbilityRange 150 — stays pending.
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert!(
        !game_logic
            .host_object(target_id)
            .expect("target")
            .is_hacked_disabled(),
        "disable hack stays pending out of range"
    );

    // Within StartAbilityRange 150 (not melee pad).
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus should exist");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.targeting.target = Some(target_id);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ NeedToFace then Unpack 2000ms + Prep 2000ms. Facing consumes a
    // variable number of ticks at the unit's turn rate — drive the channel
    // to its trigger with bounded per-frame ticks.
    for _ in 0..1200 {
        if game_logic
            .host_object(target_id)
            .is_some_and(|t| t.is_hacked_disabled())
        {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }

    let target_after = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after.active_body_ledger.health.current, initial_health,
        "disable hack residual must not damage HP"
    );
    assert_eq!(
        target_after.team,
        Team::GLA,
        "disable hack must not change ownership"
    );
    assert!(
        target_after.is_hacked_disabled(),
        "vehicle must be DISABLED_HACKED"
    );
    assert!(!target_after.can_move(), "hacked vehicle cannot move");
    assert_eq!(game_logic.hero_abilities().vehicle_disables, 1);

    // GameLogic.cpp:3783-3792 checks disabled status at end of frame;
    // Object.cpp:2317-2328 clears it at the deadline, after the AI phase.
    let until = target_after.status.disabled_hacked_until_frame;
    assert!(until > game_logic.timing.frame);
    game_logic.timing.frame = until - 1;
    game_logic.expire_owned_disabled_statuses();
    assert!(
        game_logic
            .host_object(target_id)
            .unwrap()
            .is_hacked_disabled()
    );
    game_logic.timing.frame = until;
    game_logic
        .update_ai(&[target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(target_id)
            .unwrap()
            .is_hacked_disabled(),
        "AI observes the disable until the original end-of-frame expiry phase"
    );
    game_logic.expire_owned_disabled_statuses();
    let recovered = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert!(
        !recovered.is_hacked_disabled(),
        "DISABLED_HACKED must clear after EffectDuration"
    );
    assert!(recovered.can_move(), "recovered vehicle can move again");
}

#[test]
fn black_lotus_capture_building_without_upgrade() {
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    // Retail BlackLotus authors the CaptureBuilding SpecialPower module on
    // the template; the shared bare fixture omits it and the capture command
    // fails closed without it (no any-unit fallback, SpecialPower.cpp:308).
    if let Some(template) = game_logic.definitions.templates.get_mut("ChinaInfantryBlackLotus") {
        template.capture.power = crate::game_logic::CapturePowerKind::BlackLotus;
        // Retail SpecialAbilityUpdate ModuleTag_09
        // (ChinaInfantry.ini:164817-164829): StartAbilityRange 150, UnpackTime
        // 6730, PreparationTime 6000, PackTime 2800. The capture machine
        // refuses to invent a zero-duration ability from a partial parse —
        // without these the Capturing state aborts on the first in-range tick.
        template.capture.start_ability_range = Some(150.0);
        template.capture.unpack_time_ms = Some(6_730);
        template.capture.preparation_time_ms = Some(6_000);
        template.capture.pack_time_ms = Some(2_800);
    }
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    // No Capture upgrade on China team — Lotus still captures via hero residual.
    assert!(!game_logic.team_has_completed_capture_upgrade(Team::China));

    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("lotus");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building");

    // The capture gate shroud-checks the LOCAL player's visibility of the
    // target; this fixture has no map FOW, so drop the local flag. The
    // tested contract is the upgrade-less capture command flow.
    assert!(game_logic.select_local_player(None));
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let lotus = game_logic.host_object(lotus_id).expect("lotus");
        assert_eq!(
            lotus.ai_state(),
            AIState::Capturing,
            "Black Lotus CaptureBuilding must enter Capturing without upgrade"
        );
        assert_eq!(lotus.targeting.target, Some(building_id));
    }
    assert_eq!(game_logic.hero_abilities().building_captures, 0);

    // Beyond StartAbilityRange 150 — still walking.
    game_logic
        .update_ai(&[lotus_id, building_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(building_id).expect("building").team,
        Team::GLA,
        "capture must not complete out of StartAbilityRange"
    );

    // Within residual range 150.
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        // The out-of-range tick above installed an approach leg; the fixture
        // teleport must settle it (C++ SpecialAbilityUpdate.cpp:209-220
        // aborts unpack/prep while the capturer is still moving).
        lotus.stop_moving(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        lotus.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.targeting.target = Some(building_id);
    }
    // Retail ModuleTag_09 runs unpack 6730ms → preparation 6000ms → trigger →
    // pack 2800ms as one channel; drive to completion with bounded per-frame
    // ticks until the ownership transfer honesty lands AND the capturer has
    // left the Capturing state (startPacking keeps AIState::Capturing through
    // the pack timer, update.rs SpecialAbilityUpdate.cpp:1812-1836 parity).
    for _ in 0..2400 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        game_logic
            .update_ai(&[lotus_id, building_id], LOGIC_FRAME_TIMESTEP)
            .expect("receiving AI operation succeeds");
        let captor_done = game_logic
            .host_object(lotus_id)
            .map(|lotus| lotus.ai_state() != AIState::Capturing)
            .unwrap_or(true);
        if game_logic.hero_abilities().building_captures > 0 && captor_done {
            break;
        }
    }

    assert_eq!(
        game_logic.host_object(building_id).expect("building").team,
        Team::China,
        "Black Lotus residual capture must transfer ownership"
    );
    assert_eq!(game_logic.hero_abilities().building_captures, 1);
    {
        let lotus = game_logic.host_object(lotus_id).expect("lotus");
        assert_ne!(
            lotus.ai_state(),
            AIState::Capturing,
            "captor leaves Capturing after complete"
        );
    }
}

#[test]
fn disable_vehicle_hack_rejects_non_lotus() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let actor_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .expect("actor");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DisableVehicleHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![actor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let actor = game_logic.host_object(actor_id).expect("actor");
    assert_ne!(
        actor.ai_state(),
        AIState::SpecialAbility,
        "non-lotus must not DisableVehicleHack"
    );
    assert_eq!(game_logic.hero_abilities().vehicle_disables, 0);
}

#[test]
fn ecm_missile_jam_scatters_in_flight_projectile() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;
    use crate::game_logic::host_ecm_jam::{ECM_MISSILE_JAMMER_DELAY_FRAMES, HOST_ECM_JAM_RADIUS};

    // Weapon.cpp:1077-1127 constructs the retail Tomahawk projectile;
    // ActiveBody.cpp:471-487 and 1280-1286 route SUBDUAL_MISSILE accumulation to
    // ProjectileUpdateInterface::projectileNowJammed. MissileAIUpdate.cpp:777-809
    // then scatters the machine goal and clears the object lock. There is no
    // Tomahawk-named ECM spawn or aim array in the C++ oracle.
    let (mut logic, source, target) = world_for_with(
        "TomahawkMissileWeapon",
        "TomahawkMissile",
        "TomahawkMissileLocomotor",
        |weapon_ini, _, objects_ini| {
            weapon_ini.push_str(
                "\nWeapon ECMTankMissileJammer\n  PrimaryDamage = 100\n  PrimaryDamageRadius = 150\n  AttackRange = 15\n  MinimumAttackRange = 10\n  DamageType = SUBDUAL_MISSILE\n  DeathType = NORMAL\n  WeaponSpeed = 600\n  DelayBetweenShots = 650\n  RadiusDamageAffects = ENEMIES NEUTRALS\n  FireFX = FX_ECMTankMissileJammerPulse\nEnd\n",
            );
            objects_ini.push_str(
                "Object ChinaTankECM\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 300\nInitialHealth = 300\nEnd\nBehavior = AIUpdateInterface AI\nEnd\nBehavior = FireWeaponUpdate Jammer\n Weapon = ECMTankMissileJammer\n ExclusiveWeaponDelay = 1000\nEnd\nEnd\n",
            );
        },
    );
    logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.0),
        crate::game_logic::AttackFireResult::Continue,
        "retail PreAttackDelay = 250ms"
    );
    logic.timing.frame += 8;
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.3),
        crate::game_logic::AttackFireResult::Success
    );
    logic.drain_pending_projectiles_into_combat();
    let (missile, target_before, victim_before, launch_pos) = {
        let shot = logic
            .weapons.combat_system
            .projectiles_snapshot()
            .into_iter()
            .find(|shot| shot.projectile_object_name == "TomahawkMissile")
            .expect("authored tomahawk projectile");
        (shot.id, shot.target_position, shot.target_id, shot.position)
    };
    assert_eq!(victim_before, Some(target));

    let ecm = logic
        .create_object(
            "ChinaTankECM",
            Team::China,
            Vec3::new(launch_pos.x, 0.0, launch_pos.z),
        )
        .expect("ecm");
    assert!(
        glam::Vec2::new(launch_pos.x, launch_pos.z).length() <= HOST_ECM_JAM_RADIUS + 0.01,
        "fixture places the jammer on the missile"
    );
    let hp_before = logic.objects[&missile].active_body_ledger.health.current;
    logic.timing.logic_random.script_raw([0x8000_0000; 8]);

    // Retail TomahawkMissile: MaxHealth 200, SubdualDamageCap 400. One 100-
    // point pulse is only accumulation; the second 650ms pulse crosses the
    // ActiveBody isSubdued threshold and owns the scatter edge.
    let rng_before = logic.timing.logic_random.seed_words();
    logic.tick_native_lifecycle(ecm).unwrap();
    logic.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(logic.objects[&missile].active_body_ledger.subdual_damage, 100.0);
    assert_eq!(logic.observations.combat.ecm_missiles_jammed, 0);
    assert_eq!(logic.timing.logic_random.seed_words(), rng_before);
    assert_eq!(
        logic.weapons.combat_system.projectiles_snapshot().iter().find(|shot| shot.id == missile).unwrap().target_id,
        Some(target),
        "sub-threshold accumulation must not clear the object lock"
    );

    logic.timing.frame += ECM_MISSILE_JAMMER_DELAY_FRAMES - 1;
    logic.tick_native_lifecycle(ecm).unwrap();
    logic.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(logic.objects[&missile].active_body_ledger.subdual_damage, 100.0);
    logic.timing.frame += 1;
    let mut expected_random = logic.timing.logic_random.clone();
    let _ = expected_random.next_int(-75, 75);
    let _ = expected_random.next_int(-75, 75);
    logic.tick_native_lifecycle(ecm).unwrap();
    logic.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(
        logic.timing.logic_random.seed_words(),
        expected_random.seed_words(),
        "the subdued edge consumes exactly the two retail scatter draws"
    );

    assert_eq!(logic.objects[&missile].active_body_ledger.subdual_damage, 200.0);
    assert!(logic.observations.combat.ecm_missiles_jammed > 0);
    let object = logic.objects.get(&missile).expect("missile still exists");
    assert!(object.is_alive(), "jam must not explode the missile");
    assert_ne!(
        object.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::jammed_model_bit()),
        0,
        "MissileAIUpdate.cpp:784 sets MODELCONDITION_JAMMED"
    );
    assert!(
        (object.active_body_ledger.health.current - hp_before).abs() < 1e-3,
        "SUBDUAL_MISSILE must not deal HP, before={hp_before} after={}",
        object.active_body_ledger.health.current
    );
    let shot = logic
        .weapons.combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.id == missile)
        .expect("jammed missile remains in combat flight");
    assert_eq!(shot.target_id, None, "jam clears the object lock");
    let offset = shot.target_position - target_before;
    assert!(
        glam::Vec2::new(offset.x, offset.z).length() > 0.1,
        "jam scatters the missile machine goal"
    );

    // MissileAIUpdate.cpp:777-780 is a permanent m_isJammed latch. A second
    // subdued edge must leave the already scattered machine goal untouched
    // rather than consuming two more draws and teleporting the missile again.
    let first_scattered_goal = shot.target_position;
    logic.jam_combat_projectile_after_subdual_edge(missile);
    let after_second_edge = logic
        .weapons.combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.id == missile)
        .expect("latched jam must not remove the missile");
    assert_eq!(after_second_edge.target_position, first_scattered_goal);
    let _ = ecm;
}

#[test]
fn authored_jam_scatter_radius_changes_observable_machine_goal() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for_with;

    // Same accepted Tomahawk flight as the retail jam witness, with the one
    // authored MissileAIUpdate field under test overridden to the retail
    // RocketBuggyMissile value (WeaponObjects.ini: DistanceScatterWhenJammed
    // = 100). Comparing the scattered machine goal against two independent
    // [-100,100] draws proves the flight profile, not the default 75, drives
    // the observable impact goal.
    let (mut logic, source, target) = world_for_with(
        "TomahawkMissileWeapon",
        "TomahawkMissile",
        "TomahawkMissileLocomotor",
        |_, projectile_ini, _| {
            *projectile_ini = projectile_ini
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("DistanceToTargetForLock") {
                        format!("{line}\n    DistanceScatterWhenJammed = 100")
                    } else {
                        line.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
        },
    );
    assert_eq!(
        logic
            .rules.combat_rules.projectile_definitions
            .missile_distance_scatter_when_jammed("TomahawkMissile"),
        100.0
    );
    logic.objects.get_mut(&source).unwrap().set_max_shots_to_fire(1);
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.0),
        crate::game_logic::AttackFireResult::Continue
    );
    logic.timing.frame += 8;
    assert_eq!(
        logic.attack_fire_weapon_update(source, target, 10.3),
        crate::game_logic::AttackFireResult::Success
    );
    logic.drain_pending_projectiles_into_combat();
    let missile = logic
        .weapons.combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.projectile_object_name == "TomahawkMissile")
        .expect("authored tomahawk projectile")
        .id;
    let victim_pos = logic.objects[&target].get_position();
    logic.timing.logic_random.script_raw([0x8000_0000; 8]);
    let mut expected_random = logic.timing.logic_random.clone();
    let expected_x = expected_random.next_int(-100, 100) as f32;
    let expected_z = expected_random.next_int(-100, 100) as f32;

    logic.jam_combat_projectile_after_subdual_edge(missile);

    let shot = logic
        .weapons.combat_system
        .projectiles_snapshot()
        .into_iter()
        .find(|shot| shot.id == missile)
        .expect("jammed missile remains in flight");
    assert_eq!(shot.target_id, None);
    assert_eq!(shot.target_position.x - victim_pos.x, expected_x);
    assert_eq!(shot.target_position.z - victim_pos.z, expected_z);
}
