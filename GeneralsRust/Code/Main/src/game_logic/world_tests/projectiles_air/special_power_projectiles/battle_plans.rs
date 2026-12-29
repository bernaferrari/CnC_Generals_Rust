use super::*;

#[test]
fn strategy_center_battle_plan_applies_unit_bonuses() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_strategy_center::{
        BOMBARDMENT_DAMAGE_MULT, HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR, HostBattlePlan,
        SEARCH_AND_DESTROY_RANGE_MULT, STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR,
        is_strategy_center_template,
    };

    let mut game_logic = GameLogic::new();
    // Retail GameData.ini WeaponBonus rows the battle plan conditions select
    // (Weapon.cpp computeBonus reads the session's WeaponBonusSet).
    game_logic
        .admit_combat_bonus_ini_sources([
            "GameData\n WeaponBonus = BATTLEPLAN_BOMBARDMENT DAMAGE 120%\n WeaponBonus = BATTLEPLAN_SEARCHANDDESTROY RANGE 120%\nEnd\n",
        ])
        .unwrap();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_barracks_template(&mut game_logic);
    ensure_test_aircraft_template(&mut game_logic);

    // Strategy Center residual template (structure + FS_STRATEGY_CENTER kind).
    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0)
        .set_cost(2500, 0);
    sc_template.vision.sight_range = 200.0;
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);
    // C++ SpecialPower.cpp:308: the authored SuperweaponBattlePlan*
    // SpecialPowerModule on the Strategy Center is the cast authority for the
    // DoSpecialPower bombardment activation below.
    author_superweapon_special_power_module(
        &mut game_logic,
        "AmericaStrategyCenter",
        SpecialPowerType::BattlePlanBombardment,
        "SuperweaponBattlePlanBombardment",
        450,
    );
    assert!(is_strategy_center_template("AmericaStrategyCenter"));

    ensure_test_player_for_team(&mut game_logic, Team::USA);

    let center_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    {
        let center = game_logic.host_object_mut(center_id).expect("center");
        // Creation-armed per-module ReloadTime marked elapsed (setReadyFrame(0)).
        center.set_special_power_ready_seconds(&SpecialPowerType::BattlePlanBombardment, 0.0);
        center.identity.object_type = ObjectType::Building;
        // A retail Strategy Center's turret rests at NaturalTurretAngle/Pitch
        // (-90/45); BattlePlanUpdate packs Bombardment only from that pose.
        center.turrets.turret_ai.turret_angle_deg =
            crate::game_logic::host_strategy_center::STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
        center.turrets.turret_ai.turret_pitch_deg =
            crate::game_logic::host_strategy_center::STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
    }

    let ally_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("ally");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("infantry");
    let enemy_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("barracks");
    let aircraft_id = game_logic
        .create_object("TestAircraft", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .expect("aircraft");

    for id in [ally_id, infantry_id, enemy_id] {
        let unit = game_logic.host_object_mut(id).expect("unit");
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 100.0,
                reload_time: 0.1,
                projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }
    {
        let air = game_logic.host_object_mut(aircraft_id).expect("air");
        crate::fixture_content::arm_with_stats(
            air,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.1,
                projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
                ..Default::default()
            },
        );
        air.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    assert_eq!(game_logic.battle_plans().selection_count(), 0);
    assert_eq!(game_logic.battle_plans().buff_count(), 0);

    // --- Bombardment residual via DoSpecialPower ---
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::BattlePlanBombardment,
            target: PowerTarget::None,
        },
        player_id: 0,
        command_id: 501,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![center_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic.battle_plans().selection_count(),
        1,
        "Battle plan residual must record selection"
    );
    // Delayed ACTIVE: buffs not applied until unpack completes.
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "army buffs must wait for unpack ACTIVE residual"
    );
    assert_eq!(
        game_logic.battle_plans().active_plan_for_player(0),
        None,
        "plan_affecting_army residual only after ACTIVE"
    );
    advance_battle_plan_door_to_active(&mut game_logic);
    assert!(
        game_logic.battle_plans().buff_count() > 0,
        "Battle plan residual must record army buff after ACTIVE"
    );
    assert_eq!(
        game_logic.battle_plans().delayed_active_apply_count(),
        1,
        "delayed setBattlePlan ACTIVE residual"
    );
    assert_eq!(game_logic.battle_plans().selection_count(), 1);
    assert_eq!(
        game_logic.battle_plans().active_plan_for_player(0),
        Some(HostBattlePlan::Bombardment)
    );

    let ally = game_logic.host_object(ally_id).expect("ally");
    assert!(
        ally.armament.bonuses.battle_plan_bombardment,
        "ally tank must receive Bombardment residual after ACTIVE"
    );
    assert!((ally.battle_plan_damage_multiplier() - BOMBARDMENT_DAMAGE_MULT).abs() < 0.001);
    let infantry = game_logic.host_object(infantry_id).expect("infantry");
    assert!(
        infantry.armament.bonuses.battle_plan_bombardment,
        "ally infantry must receive Bombardment residual"
    );
    // Enemy residual: not buffed (same-team filter).
    assert!(
        !game_logic
            .host_object(enemy_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "enemy must not receive battle plan residual"
    );
    // Structure residual: InvalidMember STRUCTURE.
    assert!(
        !game_logic
            .host_object(barracks_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "structure must not receive army battle plan residual"
    );
    // Aircraft residual: InvalidMember AIRCRAFT.
    assert!(
        !game_logic
            .host_object(aircraft_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "aircraft must not receive army battle plan residual"
    );

    // Observable combat effect: Bombardment ally deals 120% damage.
    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .active_body_ledger.health
        .current;
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (ally, fixture_partition_ally) = game_logic
            .host_object_and_partition_mut(ally_id)
            .expect("ally");
        ally.targeting.target = Some(enemy_id);
        ally.set_ai_state(
            AIState::Attacking,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        ally.set_status_attacking(true);
        ally.set_position_with_partition_owner(
            Vec3::new(10.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_ally,
        );
    }
    {
        let (enemy, fixture_partition_enemy) = game_logic
            .host_object_and_partition_mut(enemy_id)
            .expect("enemy");
        enemy.set_position_with_partition_owner(
            Vec3::new(15.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_enemy,
        );
        enemy.template_mut().body.armor = 0.0;
    }
    game_logic.feedback.health_events.clear_damage();
    let _ = game_logic.update_combat(&[ally_id, enemy_id], 1.0 / 30.0);
    let enemy_hp_after = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .active_body_ledger.health
        .current;
    let dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        enemy_hp_before,
        enemy_hp_after,
    );
    assert!(
        (dealt - 24.0).abs() < 0.05,
        "Bombardment residual must deal 120% damage (20 * 1.2 = 24), got {dealt}"
    );

    // --- HoldTheLine residual: armor damage scalar 0.9 + center max-health ×2 ---
    {
        let center = game_logic.host_object_mut(center_id).expect("center");
        center.set_special_power_ready(true);
        center.abilities.powers.special_power_cooldown_remaining = 0.0;
    }
    let center_max_before = game_logic.host_object(center_id).unwrap().active_body_ledger.max_health;
    assert!(
        game_logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(center_id)),
        "HoldTheLine residual must activate"
    );
    // Pack clears Bombardment immediately; new buffs after pack+unpack ACTIVE.
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .armament.bonuses.battle_plan_bombardment,
        "PACKING residual must clear prior army buffs"
    );
    assert!(game_logic.battle_plans().pack_clear_count() >= 1);
    advance_battle_plan_switch_to_active(&mut game_logic);
    let ally = game_logic.host_object(ally_id).expect("ally");
    assert!(ally.armament.bonuses.battle_plan_hold_the_line);
    assert!(!ally.armament.bonuses.battle_plan_bombardment);
    assert!(
        (ally.battle_plan_armor_damage_scalar() - HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR).abs() < 0.001
    );
    let center = game_logic.host_object(center_id).expect("center");
    assert!(
        (center.active_body_ledger.max_health - center_max_before * STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR)
            .abs()
            < 0.5,
        "HoldTheLine residual must double Strategy Center max health after ACTIVE"
    );

    // Observable armor effect: ally takes 90% damage under HoldTheLine.
    {
        let ally = game_logic.host_object_mut(ally_id).expect("ally");
        ally.template_mut().body.armor = 0.0;
        ally.active_body_ledger.health.current = 100.0;
        ally.active_body_ledger.max_health = 100.0;
        ally.active_body_ledger.health.maximum = 100.0;
    }
    let ally_hp_before = game_logic.host_object(ally_id).unwrap().active_body_ledger.health.current;
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (enemy, fixture_partition_enemy) = game_logic
            .host_object_and_partition_mut(enemy_id)
            .expect("enemy");
        crate::fixture_content::arm_with_stats(
            enemy,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 150.0,
                reload_time: 0.1,
                projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
                ..Default::default()
            },
        );
        enemy.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        enemy.targeting.target = Some(ally_id);
        enemy.set_ai_state(
            AIState::Attacking,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        enemy.set_status_attacking(true);
        enemy.set_position_with_partition_owner(
            Vec3::new(15.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_enemy,
        );
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let (ally, fixture_partition_ally) = game_logic
            .host_object_and_partition_mut(ally_id)
            .expect("ally");
        ally.set_position_with_partition_owner(
            Vec3::new(10.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_ally,
        );
        ally.targeting.target = None;
        ally.set_status_attacking(false);
    }
    game_logic.feedback.health_events.clear_damage();
    game_logic.feedback.health_events.clear_damage();
    // He first has to turn round.
    for _ in 0..30 {
        game_logic.timing.frame += 1;
        game_logic.update_combat(&[enemy_id, ally_id], 1.0 / 30.0).unwrap();
        if game_logic.host_object(ally_id).unwrap().active_body_ledger.health.current < ally_hp_before {
            break;
        }
    }
    let ally_hp_after = game_logic.host_object(ally_id).unwrap().active_body_ledger.health.current;
    let taken = test_observed_damage_to(
        &game_logic.feedback.health_events,
        ally_id,
        ally_hp_before,
        ally_hp_after,
    );
    assert!(
        (taken - 18.0).abs() < 0.05,
        "HoldTheLine residual must take 90% damage (20 * 0.9 = 18), got {taken}"
    );

    // --- SearchAndDestroy residual: RANGE 120% ---
    {
        let center = game_logic.host_object_mut(center_id).expect("center");
        center.set_special_power_ready(true);
        center.abilities.powers.special_power_cooldown_remaining = 0.0;
    }
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::SearchAndDestroy, Some(center_id)));
    advance_battle_plan_switch_to_active(&mut game_logic);
    let ally = game_logic.host_object(ally_id).expect("ally");
    assert!(ally.armament.bonuses.battle_plan_search_and_destroy);
    assert!(!ally.armament.bonuses.battle_plan_hold_the_line);
    let range_multiplier = game_logic.receiving_weapon_bonus_fields_for_slot(ally, 0).1;
    assert!((range_multiplier - SEARCH_AND_DESTROY_RANGE_MULT).abs() < 0.001);
    let center = game_logic.host_object(center_id).expect("center");
    assert!(
        center.sensors.detector.enabled,
        "SearchAndDestroy residual must enable Strategy Center stealth detect after ACTIVE"
    );
    // Range residual: ally can hit target beyond base 100 range up to 120.
    // Plan-switch BattlePlanChangeParalyze residual freezes troops for 150 frames;
    // clear for combat observation of RANGE residual (paralyze tested separately).
    // Flat synthetic LOS for range: clear coarse height samples and
    // structure static blocks so AttackNeedsLineOfSight fails-open without a map.
    if game_logic.battle.terrain.as_ref().is_some_and(|terrain| terrain.coarse_heights().is_some()) {
        game_logic.battle.terrain = None;
    }
    game_logic.pathfinding_system.clear_static_blocks();
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (ally, fixture_partition_ally) = game_logic
            .host_object_and_partition_mut(ally_id)
            .expect("ally");
        ally.set_status_disabled_paralyzed(false);
        ally.status.disabled_paralyzed_until_frame = 0;
        crate::fixture_content::arm_with_stats(
            ally,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 100.0,
                reload_time: 0.1,
                projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
                ..Default::default()
            },
        );
        ally.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        ally.set_position_with_partition_owner(
            Vec3::new(0.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_ally,
        );
        ally.targeting.target = Some(enemy_id);
        ally.set_ai_state(
            AIState::Attacking,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        ally.set_status_attacking(true);
        ally.set_attack_substate(crate::game_logic::AttackSubState::AimAtTarget);
        ally.status.is_aiming_weapon = false;
        ally.status.is_firing_weapon = false;
    }
    {
        let (enemy, fixture_partition_enemy) = game_logic
            .host_object_and_partition_mut(enemy_id)
            .expect("enemy");
        enemy.set_position_with_partition_owner(
            Vec3::new(110.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_enemy,
        ); // 110 > 100 base, < 120 residual
        enemy.template_mut().body.armor = 0.0;
        enemy.active_body_ledger.health.current = 100.0;
        enemy.targeting.target = None;
        enemy.set_status_attacking(false);
    }
    let enemy_hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    game_logic.feedback.health_events.clear_damage();
    let _ = game_logic.update_combat(&[ally_id, enemy_id], 1.0 / 30.0);
    let enemy_hp_after = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let sn_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        enemy_hp_before,
        enemy_hp_after,
    );
    assert!(
        sn_dealt > 0.5,
        "SearchAndDestroy residual RANGE 120% must allow fire at 110 (> base 100), dealt {sn_dealt}"
    );
}

#[test]
fn strategy_center_battle_plan_paralyze_on_plan_change() {
    use crate::game_logic::host_strategy_center::{BATTLE_PLAN_PARALYZE_FRAMES, HostBattlePlan};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_aircraft_template(&mut game_logic);

    let mut sc_template = ThingTemplate::new("AmericaStrategyCenter");
    sc_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    author_strategy_center_turret(&mut sc_template);
    game_logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), sc_template);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    let center_id = game_logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("strategy center");
    let ally_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("ally");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("infantry");
    let enemy_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");
    let aircraft_id = game_logic
        .create_object("TestAircraft", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("aircraft");
    for id in [ally_id, infantry_id, enemy_id, aircraft_id] {
        let u = game_logic.host_object_mut(id).expect("unit");
        crate::fixture_content::arm_with_stats(
            u,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 100.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        u.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    // First select: unpack → ACTIVE applies buffs; no BattlePlanChangeParalyze.
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(center_id)));
    advance_battle_plan_door_to_active(&mut game_logic);
    assert_eq!(game_logic.battle_plans().paralyze_count(), 0);
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .is_paralyzed_disabled(),
        "first select must not paralyze army"
    );

    // Plan switch: PACKING → setBattlePlan(NONE) paralyzes legal members.
    assert!(game_logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(center_id)));
    assert!(game_logic.battle_plans().paralyze_count() >= 2);
    {
        let ally = game_logic.host_object(ally_id).expect("ally");
        assert!(ally.is_paralyzed_disabled(), "ally tank must be paralyzed");
        assert!(ally.is_disabled());
        assert_eq!(
            ally.status.disabled_paralyzed_until_frame,
            game_logic.timing.frame + BATTLE_PLAN_PARALYZE_FRAMES
        );
    }
    assert!(
        game_logic
            .host_object(infantry_id)
            .unwrap()
            .is_paralyzed_disabled(),
        "ally infantry must be paralyzed"
    );
    assert!(
        !game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_paralyzed_disabled(),
        "enemy must not be paralyzed"
    );
    assert!(
        !game_logic
            .host_object(aircraft_id)
            .unwrap()
            .is_paralyzed_disabled(),
        "aircraft InvalidMember must not be paralyzed"
    );

    // Observable: paralyzed unit cannot fire residual.
    let enemy_hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (ally, fixture_partition_ally) = game_logic
            .host_object_and_partition_mut(ally_id)
            .expect("ally");
        ally.targeting.target = Some(enemy_id);
        ally.set_ai_state(
            AIState::Attacking,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        ally.set_status_attacking(true);
        ally.set_position_with_partition_owner(
            Vec3::new(10.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_ally,
        );
    }
    {
        let (enemy, fixture_partition_enemy) = game_logic
            .host_object_and_partition_mut(enemy_id)
            .expect("enemy");
        enemy.set_position_with_partition_owner(
            Vec3::new(15.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_enemy,
        );
        enemy.template_mut().body.armor = 0.0;
    }
    game_logic.feedback.health_events.clear_damage();
    let _ = game_logic.update_combat(&[ally_id, enemy_id], 1.0 / 30.0);
    let enemy_hp_mid = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let dealt_mid = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        enemy_hp_before,
        enemy_hp_mid,
    );
    assert!(
        dealt_mid.abs() < 0.05,
        "paralyzed residual must block ally fire, dealt {dealt_mid}"
    );

    // Expire DISABLED_PARALYZED residual after 150 frames.
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(BATTLE_PLAN_PARALYZE_FRAMES);
    let expire_frame = game_logic.timing.frame;
    if let Some(ally) = game_logic.host_object_mut(ally_id) {
        ally.tick_disabled_paralyzed(expire_frame);
    }
    assert!(
        !game_logic
            .host_object(ally_id)
            .unwrap()
            .is_paralyzed_disabled(),
        "paralyze must expire after BattlePlanChangeParalyzeTime"
    );

    // After expiry, fire residual works again (HoldTheLine has no damage mult).
    {
        let ai_entry_frame = game_logic.timing.frame;
        let ally = game_logic.host_object_mut(ally_id).expect("ally");
        ally.targeting.target = Some(enemy_id);
        ally.set_ai_state(
            AIState::Attacking,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        ally.set_status_attacking(true);
        crate::fixture_content::arm_with_stats(
            ally,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 100.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        ally.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }
    game_logic.feedback.health_events.clear_damage();
    let _ = game_logic.update_combat(&[ally_id, enemy_id], 1.0 / 30.0);
    let enemy_hp_after = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let dealt_after = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        enemy_hp_mid,
        enemy_hp_after,
    );
    assert!(
        dealt_after > 0.5,
        "after paralyze expiry ally must fire again (dealt={dealt_after})"
    );
}
