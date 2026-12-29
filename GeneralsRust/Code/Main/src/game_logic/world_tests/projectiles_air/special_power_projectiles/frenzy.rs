use super::*;

#[test]
fn frenzy_buffs_allies_and_boosts_damage() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_frenzy::{HOST_FRENZY_RADIUS, HostFrenzyLevel};

    let mut game_logic = GameLogic::new();
    crate::fixture_content::admit_retail_weapon_bonuses(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_barracks_template(&mut game_logic);

    // Caster + ally on China (retail Frenzy faction residual).
    // C++ SpecialPower.cpp:308: the authored SuperweaponFrenzy
    // SpecialPowerModule is the cast authority.
    author_superweapon_special_power_module(
        &mut game_logic,
        "TestTank",
        SpecialPowerType::Frenzy,
        "SuperweaponFrenzy",
        450,
    );
    ensure_test_player_for_team(&mut game_logic, Team::China);
    if let Some(p) = game_logic.get_player_mut(1) {
        p.unlock_science("SCIENCE_Frenzy1");
    }
    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(500.0, 0.0, 500.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // Creation-armed per-module ReloadTime marked elapsed (setReadyFrame(0)).
        caster.set_special_power_ready_seconds(&SpecialPowerType::Frenzy, 0.0);
    }

    let ally_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .expect("ally");
    let far_ally_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(400.0, 0.0, 0.0))
        .expect("far ally");
    let enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(15.0, 0.0, 0.0))
        .expect("enemy");
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("barracks");

    // Bind residual weapons so combat damage is measurable.
    for id in [ally_id, far_ally_id, enemy_id] {
        let unit = game_logic.host_object_mut(id).expect("unit");
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 150.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    assert_eq!(game_logic.frenzies().activation_count(), 0);
    assert!(!game_logic.host_object(ally_id).unwrap().is_frenzy_buffed());

    let impact = Vec3::new(0.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Frenzy,
            target: PowerTarget::Location(impact),
        },
        // player_id residual unused for team filter when caster present.
        player_id: 1,
        command_id: 88,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic.frenzies().activation_count(),
        1,
        "Frenzy residual must record activation"
    );
    assert!(
        game_logic.frenzies().buff_count() > 0,
        "Frenzy residual must record buff grant"
    );
    assert!(
        (game_logic.frenzies().activations()[0].radius - HOST_FRENZY_RADIUS).abs() < 0.01,
        "retail residual radius 200"
    );
    assert_eq!(
        game_logic.frenzies().activations()[0].level,
        HostFrenzyLevel::One
    );

    // In-radius ally: FRENZY residual buff + 110% damage mult.
    let ally = game_logic.host_object(ally_id).expect("ally");
    assert!(
        ally.is_frenzy_buffed(),
        "in-radius ally must receive FRENZY residual buff"
    );
    assert_eq!(ally.armament.bonuses.frenzy_level, 1);
    assert!((ally.frenzy_damage_multiplier() - 1.10).abs() < 0.001);
    assert_eq!(
        ally.armament.bonuses.frenzy_until_frame,
        game_logic.timing.frame + HostFrenzyLevel::One.duration_frames()
    );

    // Out-of-radius ally: unaffected.
    let far = game_logic.host_object(far_ally_id).expect("far");
    assert!(
        !far.is_frenzy_buffed(),
        "out-of-radius ally must not receive Frenzy residual"
    );

    // Enemy residual: not buffed (same-team filter).
    let enemy = game_logic.host_object(enemy_id).expect("enemy");
    assert!(
        !enemy.is_frenzy_buffed(),
        "enemy must not receive Frenzy residual"
    );

    // Structure residual: ForbiddenAffectKindOf STRUCTURE.
    let barracks = game_logic.host_object(barracks_id).expect("barracks");
    assert!(
        !barracks.is_frenzy_buffed(),
        "structure must not receive Frenzy residual"
    );

    // Observable combat effect: frenzied ally deals 110% damage.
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
        // Place in range without path chase.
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
    }
    let _ = game_logic.update_combat(&[ally_id, enemy_id], 1.0 / 30.0);
    let enemy_hp_after = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .active_body_ledger.health
        .current;
    let dealt = enemy_hp_before - enemy_hp_after;
    assert!(
        (dealt - 22.0).abs() < 0.05,
        "Frenzy residual must deal 110% damage (20 * 1.1 = 22), got {dealt}"
    );

    // Expire residual timer → buff clears.
    let until = game_logic
        .host_object(ally_id)
        .expect("ally")
        .armament.bonuses.frenzy_until_frame;
    assert!(until > game_logic.timing.frame);
    game_logic.timing.frame = until;
    game_logic
        .update_ai(&[ally_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    let recovered = game_logic.host_object(ally_id).expect("ally");
    assert!(
        !recovered.is_frenzy_buffed(),
        "FRENZY residual must clear after BonusDuration"
    );
    assert!((recovered.frenzy_damage_multiplier() - 1.0).abs() < f32::EPSILON);
}

#[test]
fn frenzy_replacement_restarts_a_fired_weapon_in_each_receiving_world() {
    use crate::game_logic::host_frenzy::HostFrenzyLevel;
    use game_engine::common::ini::ini_game_data::WeaponBonusEntry;

    fn world(rate: f32) -> (GameLogic, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        ensure_test_tank_template(&mut logic);
        ensure_test_player_for_team(&mut logic, Team::China);
        ensure_test_player_for_team(&mut logic, Team::USA);
        logic.roster.players.get_mut(&1).unwrap().alliance_team = 1;
        logic.roster.players.get_mut(&0).unwrap().alliance_team = 0;
        let mut definitions = std::collections::HashMap::new();
        assert_eq!(
            crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
                &mut definitions,
                "Weapon FrenzyTestGun\n PrimaryDamage = 10\n DamageType = UNRESISTABLE\n DeathType = NORMAL\n AttackRange = 150\n DelayBetweenShots = 2000\n ClipSize = 0\n WeaponSpeed = 999999\n ProjectileObject = NONE\n FireFX = None\n FireSound = None\n AntiGround = Yes\nEnd\n",
                crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
            ),
            1,
        );
        logic.admit_weapon_content_snapshot(
            definitions.into_values().map(|rule| (rule.name.clone(), rule)).collect(),
            &[],
        ).unwrap();
        logic.definitions.templates.get_mut("TestTank").unwrap().set_primary_weapon_name("FrenzyTestGun");
        logic.admit_weapon_bonus_entries(&["FRENZY_ONE", "FRENZY_TWO"].map(|condition| {
            WeaponBonusEntry {
                condition: condition.into(),
                field: "RATE_OF_FIRE".into(),
                value: rate,
            }
        }));
        let shooter = logic.create_object_for_player("TestTank", 1, Vec3::ZERO).unwrap();
        let target = logic.create_object_for_player("TestTank", 0, Vec3::new(10.0, 0.0, 0.0)).unwrap();
        let unit = logic.host_object_mut(shooter).unwrap();
        unit.targeting.target = Some(target);
        unit.set_ai_state(
            AIState::Attacking,
            30,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_status_attacking(true);
        (logic, shooter, target)
    }

    let (mut first, first_shooter, first_target) = world(2.0);
    let (mut second, second_shooter, second_target) = world(3.0);
    for (logic, shooter, target, rate) in [
        (&mut first, first_shooter, first_target, 2.0),
        (&mut second, second_shooter, second_target, 3.0),
    ] {
        logic.timing.frame = 30;
        let actor = logic.host_object(shooter).unwrap();
        let victim = logic.host_object(target).unwrap();
        assert!(actor.weapon_ready_vs_target_with_owned_rof(0, logic.timing.frame, 1.0), "fixture weapon must be ready");
        assert_eq!(actor.select_combat_weapon_slot(victim, 1.0), Some(0), "fixture must select primary");
        let health = victim.active_body_ledger.health.current;
        logic.update_combat(&[shooter, target], 1.0 / 30.0).unwrap();
        let fired = logic.host_object(shooter).unwrap().armament.weapon.as_ref().unwrap();
        assert_eq!(fired.last_fire_frame, 30, "combat must discharge the fixture weapon");
        assert!(logic.host_object(target).unwrap().active_body_ledger.health.current < health, "discharge must damage target");

        logic.timing.frame = 36;
        assert!(logic.activate_frenzy(1, Vec3::ZERO, Some(shooter), HostFrenzyLevel::One));
        let weapon = logic.host_object(shooter).unwrap().armament.weapon.as_ref().unwrap();
        // C++ Weapon::onWeaponBonusChange restarts the reload clock and does
        // not change the actual shot time.
        assert_eq!(weapon.reload_started_frame, 36);
        assert_eq!(weapon.last_fire_frame, 30);
        assert!((weapon.last_bonus_rof - rate).abs() < 0.001);
        assert!(weapon.frame_clock_active);
        assert_eq!(weapon.next_fire_frame, 36 + (60.0 / rate) as u32);

        // Both tiers have the same final ROF. Only the synchronous clear of
        // tier one and then set of tier two can restart this wait at frame 39.
        logic.timing.frame = 39;
        assert!(logic.activate_frenzy(1, Vec3::ZERO, Some(shooter), HostFrenzyLevel::Two));
        let unit = logic.host_object(shooter).unwrap();
        let weapon = unit.armament.weapon.as_ref().unwrap();
        assert_eq!(unit.armament.bonuses.frenzy_level, 2);
        assert_eq!(weapon.reload_started_frame, 39);
        assert_eq!(weapon.last_fire_frame, 30);
        assert!((weapon.last_bonus_rof - rate).abs() < 0.001);
        assert_eq!(weapon.next_fire_frame, 39 + (60.0 / rate) as u32);

        let expiry = unit.armament.bonuses.frenzy_until_frame;
        logic.timing.frame = expiry - 3;
        let health = logic.host_object(target).unwrap().active_body_ledger.health.current;
        logic.update_combat(&[shooter, target], 1.0 / 30.0).unwrap();
        assert!(logic.host_object(target).unwrap().active_body_ledger.health.current < health);
        logic.timing.frame = expiry;
        logic.update_ai(&[shooter], 1.0 / 30.0).unwrap();
        let unit = logic.host_object(shooter).unwrap();
        assert!(!unit.armament.bonuses.frenzy);
        let weapon = unit.armament.weapon.as_ref().unwrap();
        assert_eq!(weapon.reload_started_frame, expiry);
        assert_eq!(weapon.last_fire_frame, expiry - 3);
        assert!((weapon.last_bonus_rof - 1.0).abs() < 0.001);
        // Expiry is itself a synchronous condition change, not merely a
        // dropped multiplier on the old shot's deadline.
        assert_eq!(weapon.next_fire_frame, expiry + 60);
        assert!(!unit.weapon_ready_vs_target_with_owned_rof(0, expiry + 59, 1.0));
        assert!(unit.weapon_ready_vs_target_with_owned_rof(0, expiry + 60, 1.0));
    }
}

#[test]
fn frenzy_buffs_allied_faction_units_not_just_same_team() {
    use crate::game_logic::host_frenzy::HostFrenzyLevel;
    use crate::game_logic::{Player, Weapon};

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut china = Player::new(1, Team::China, "China", true);
    let mut usa = Player::new(0, Team::USA, "USA", false);
    china.alliance_team = 7;
    usa.alliance_team = 7;
    china.is_alive = true;
    usa.is_alive = true;
    logic.add_player(china);
    logic.add_player(usa);

    let caster = logic
        .create_object_for_player("TestTank", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let ally = logic
        .create_object_for_player("TestTank", 0, Vec3::new(20.0, 0.0, 0.0))
        .expect("usa ally");
    {
        let unit = logic.host_object_mut(ally).expect("ally");
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 20.0,
                range: 150.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    assert!(logic.activate_frenzy(
        1,
        Vec3::new(10.0, 0.0, 0.0),
        Some(caster),
        HostFrenzyLevel::One,
    ));
    assert!(
        logic.host_object(ally).unwrap().is_frenzy_buffed(),
        "2v2 allied USA tank must receive China Frenzy"
    );
}

#[test]
fn frenzy_walks_garrison_occupants_of_in_range_structure() {
    use crate::game_logic::Weapon;
    use crate::game_logic::host_frenzy::HostFrenzyLevel;

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    ensure_test_garrison_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::China);

    let caster = logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let bunker = logic
        .create_object("TestBunker", Team::China, Vec3::new(15.0, 0.0, 0.0))
        .expect("bunker");
    let rider = logic
        .create_object("TestInfantry", Team::China, Vec3::new(800.0, 0.0, 0.0))
        .expect("rider");
    {
        let unit = logic.host_object_mut(rider).expect("rider");
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 80.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }
    {
        let bunker_obj = logic.host_object_mut(bunker).unwrap();
        if !bunker_obj.add_occupant(rider) {
            if let Some(bd) = bunker_obj.work.building_data.as_mut() {
                bd.max_garrison = bd.max_garrison.max(5);
                if !bd.garrisoned_units.contains(&rider) {
                    bd.garrisoned_units.push(rider);
                }
            } else if !bunker_obj.transit.occupants.contains(&rider) {
                bunker_obj.transit.occupants.push(rider);
            }
        }
    }

    assert!(logic.activate_frenzy(
        1,
        Vec3::new(10.0, 0.0, 0.0),
        Some(caster),
        HostFrenzyLevel::One,
    ));
    assert!(
        !logic.host_object(bunker).unwrap().is_frenzy_buffed(),
        "STRUCTURE container itself is ForbiddenAffectKindOf"
    );
    assert!(
        logic.host_object(rider).unwrap().is_frenzy_buffed(),
        "garrison occupant must receive Frenzy via contained walk"
    );
}

#[test]
fn frenzy_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // C++ SpecialPower.cpp:308 module authority + per-module recharge on
    // activation (startPowerRecharge clears the ready flag).
    author_superweapon_special_power_module(
        &mut game_logic,
        "TestTank",
        SpecialPowerType::Frenzy,
        "SuperweaponFrenzy",
        450,
    );
    ensure_test_player_for_team(&mut game_logic, Team::China);
    if let Some(p) = game_logic.get_player_mut(1) {
        p.unlock_science("SCIENCE_Frenzy1");
    }

    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // Creation-armed per-module ReloadTime marked elapsed (setReadyFrame(0)).
        caster.set_special_power_ready_seconds(&SpecialPowerType::Frenzy, 0.0);
        // Caster can self-buff (WeaponBonusUpdate iterates all allies
        // including source when legal CAN_ATTACK). Ensure weapon so can_attack.
        crate::fixture_content::arm_with_stats(
            caster,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        caster.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Frenzy,
            target: PowerTarget::Location(Vec3::new(0.0, 0.0, 0.0)),
        },
        player_id: 1,
        command_id: 9,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "Frenzy must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert!(
        game_logic.frenzies().activation_count() > 0,
        "Frenzy residual must record activation"
    );
    assert!(
        game_logic
            .host_object(caster_id)
            .unwrap()
            .is_frenzy_buffed(),
        "caster ally in radius must receive Frenzy residual"
    );
}
