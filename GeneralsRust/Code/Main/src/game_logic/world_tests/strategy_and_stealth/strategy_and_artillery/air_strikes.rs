use super::*;

#[test]
fn daisy_cutter_host_path_queues_and_completes_area_damage() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{HostStrikePhase, HostSuperweaponKind};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    // C++ SpecialPower.cpp:299-308 canUseSpecialPower requires an authored
    // SpecialPowerModule on the caster — scalar ready-flags alone are not
    // module evidence.
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::DaisyCutter,
            "SuperweaponDaisyCutter",
            SpecialPowerModuleKind::OclSpecialPower,
            30,
        );
    }
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_DaisyCutter");
    }

    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    let far_enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(500.0, 0.0, 0.0))
        .expect("far enemy");
    let friend_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("friend");

    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.active_body_ledger.health.current = 500.0;
        enemy.active_body_ledger.health.maximum = 500.0;
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let friend = game_logic.host_object_mut(friend_id).expect("friend");
        friend.active_body_ledger.health.current = 500.0;
        friend.active_body_ledger.health.maximum = 500.0;
        friend.template_mut().body.armor = 0.0;
    }
    {
        let far = game_logic.host_object_mut(far_enemy_id).expect("far");
        far.active_body_ledger.health.current = 500.0;
        far.active_body_ledger.health.maximum = 500.0;
        far.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(50.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::DaisyCutter,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // Queue honesty: strike pending, caster on cooldown + SpecialAbility.
    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty(),
        "DaisyCutter must queue a pending host strike"
    );
    let caster = game_logic.host_object(caster_id).expect("caster after cmd");
    assert!(!caster.abilities.powers.special_power_ready);
    assert!(caster.abilities.powers.special_power_cooldown_remaining > 0.0);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponDaisyCutter"),
        "activation must queue SuperweaponDaisyCutter audio"
    );

    // Before impact delay: no damage.
    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    game_logic.timing.frame = 89;
    let _ = game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current,
        health_before,
        "no damage before impact frame"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty()
    );

    // At impact: area damage + complete honesty.
    game_logic.timing.frame = 90;
    let _ = game_logic.update_special_power_strikes();

    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty(),
        "DaisyCutter must complete on impact frame"
    );

    let enemy_after = game_logic.host_object(enemy_id).map(|o| o.active_body_ledger.health.current);
    // Epicenter damage is large enough to kill residual test tank or leave 0.
    let enemy_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        500.0,
        enemy_after.unwrap_or(0.0),
    );
    assert!(
        enemy_dealt + 0.1 >= 500.0
            || enemy_after.is_none()
            || enemy_after == Some(0.0)
            || game_logic
                .host_object(enemy_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true),
        "enemy at epicenter must take lethal DaisyCutter residual damage (dealt={enemy_dealt})"
    );
    let friend_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        friend_id,
        500.0,
        game_logic
            .host_object(friend_id)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0),
    );
    assert!(
        friend_dealt > 0.0
            || game_logic
                .host_object(friend_id)
                .map(|o| o.active_body_ledger.health.current < 500.0 || o.status.destroyed)
                .unwrap_or(true),
        "friendly units take DaisyCutter residual damage (RadiusDamageAffects ALLIES) dealt={friend_dealt}"
    );
    assert!(
        game_logic
            .host_object(far_enemy_id)
            .map(|o| (o.active_body_ledger.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside radius must be untouched"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "DaisyCutterExplosion"),
        "impact must queue DaisyCutterExplosion audio"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "impact must register DeathExplosion particle residual"
    );

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::DaisyCutter);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostStrikePhase::Completed);
    assert!(completed[0].result.objects_hit >= 1);
    assert!(completed[0].result.total_damage_applied > 0.0);

    game_logic.process_destroy_list();
}

#[test]
fn a10_strike_host_path_queues_and_completes() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    // C++ SpecialPower.cpp:299-308: authored module evidence required.
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::Airstrike,
            "SuperweaponA10ThunderboltMissileStrike",
            SpecialPowerModuleKind::OclSpecialPower,
            30,
        );
    }
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_A10ThunderboltMissileStrike1");
    }

    // C++ DeliveryDistance 450: the strike target must sit far enough from
    // the map edge that the jet completes its whole bomb run in range.
    game_logic.override_world_size(4000.0, 4000.0);
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(1200.0, 0.0, 0.0))
        .expect("enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.active_body_ledger.health.current = 200.0;
        enemy.active_body_ledger.health.maximum = 200.0;
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::Airstrike,
            target: PowerTarget::Location(Vec3::new(1200.0, 0.0, 0.0)),
        },
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::A10Strike)
            .is_empty()
    );

    // C++ DeliverPayload: jets fly in from the map edge, drop missiles, and
    // each missile detonates on its own HeightDie. Drive the live flight tick
    // chain (same order as world_tick/step.rs) until the strike completes.
    for f in 1..=900u32 {
        game_logic.timing.frame = f;
        let _ = game_logic.update_a10_strike_flights();
        let _ = game_logic.update_special_power_strikes();
        if !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::A10Strike)
            .is_empty()
        {
            break;
        }
    }
    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::A10Strike);
    assert_eq!(completed.len(), 1);
    assert!(completed[0].result.total_damage_applied > 0.0);
    assert!(completed[0].result.objects_hit >= 1);
}

#[test]
fn carpet_bomb_host_path_queues_and_applies_delayed_line_damage() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_carpet_bomb_flight::CARPET_BOMB_DOOR_DELAY_FRAMES;
    use crate::game_logic::special_power_strikes::{
        CARPET_BOMB_COUNT, CARPET_BOMB_DAMAGE, CARPET_BOMB_DROP_DELAY_FRAMES,
        CARPET_BOMB_DROP_VARIANCE_X, CARPET_BOMB_DROP_VARIANCE_Y, HostStrikePhase,
        HostSuperweaponKind,
    };

    const CARPET_WEAPON_INI: &str = "\
Weapon CarpetBombWeapon
  PrimaryDamage = 300.0
  PrimaryDamageRadius = 50.0
  DamageType = EXPLOSION
  DeathType = EXPLODED
  DamageDealtAtSelfPosition = Yes
  RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
  ProjectileObject = NONE
  WeaponSpeed = 999999
End
";
    fn drive_carpet_frame(world: &mut GameLogic, frame: u32) {
        world.timing.frame = frame;
        world.update_carpet_bomb_flights().unwrap();
        let payloads: Vec<_> = world
            .host_objects()
            .registered_values()
            .filter(|object| object.effects.payload.carpet_bomb_payload && object.is_alive())
            .map(|object| object.id)
            .collect();
        for id in payloads {
            world.tick_native_lifecycle(id).unwrap();
        }
        world.fire_temporary_weapons_for_pending_deaths().unwrap();
        world.process_destroy_list();
        world.update_special_power_strikes().unwrap();
    }

    let mut game_logic = GameLogic::new();
    let catalog = generals_sim::weapon::WeaponCatalog::from_ini_sources([(
        CARPET_WEAPON_INI,
        generals_sim::weapon::WeaponDefinitionLoadType::Normal,
    )])
    .expect("CarpetBombWeapon catalog");
    game_logic.rules.combat_rules.weapon_definition_base = Some(catalog.clone());
    game_logic.rules.combat_rules.weapon_definitions = Some(catalog);
    ensure_test_tank_template(&mut game_logic);
    // C++ SpecialPower.cpp:299-308: authored module evidence required.
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::CarpetBomb,
            "SuperweaponCarpetBomb",
            SpecialPowerModuleKind::OclSpecialPower,
            30,
        );
    }
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    let target = Vec3::new(100.0, 0.0, 0.0);
    let center = target;
    // Secondary target within CarpetBombWeapon radius (50) of the drop band.
    let near_line = Vec3::new(115.0, 0.0, 0.0);

    // player_id 0 maps to Team::USA for ownership validation residual.
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_center_id = game_logic
        .create_object("TestTank", Team::GLA, center)
        .expect("enemy center");
    let enemy_outer_id = game_logic
        .create_object("TestTank", Team::GLA, near_line)
        .expect("enemy near bomb line");
    let far_enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(100.0, 0.0, 500.0))
        .expect("far enemy");
    let friend_id = game_logic
        .create_object("TestTank", Team::USA, center)
        .expect("friend");

    for id in [enemy_center_id, enemy_outer_id, far_enemy_id, friend_id] {
        let obj = game_logic.host_object_mut(id).expect("obj");
        obj.active_body_ledger.health.current = 500.0;
        obj.active_body_ledger.health.maximum = 500.0;
        obj.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CarpetBomb,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::CarpetBomb)
            .is_empty(),
        "CarpetBomb must queue a pending host strike"
    );
    let caster = game_logic.host_object(caster_id).expect("caster after cmd");
    assert!(!caster.abilities.powers.special_power_ready);
    assert_eq!(caster.ai_state(), AIState::SpecialAbility);
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponCarpetBomb"),
        "activation must queue SuperweaponCarpetBomb audio"
    );

    let expected_rng = game_engine::common::random_value::SessionRandom::from_state(
        game_logic.timing.logic_random.snapshot(),
    );
    for _ in 0..CARPET_BOMB_COUNT {
        let _ = expected_rng.next_real(-CARPET_BOMB_DROP_VARIANCE_X, CARPET_BOMB_DROP_VARIANCE_X);
        let _ = expected_rng.next_real(-CARPET_BOMB_DROP_VARIANCE_Y, CARPET_BOMB_DROP_VARIANCE_Y);
    }

    // Before DoorDelay completes: no bomb has dropped or damaged anything.
    let health_before_center = game_logic
        .host_object(enemy_center_id)
        .unwrap()
        .active_body_ledger.health
        .current;
    let health_before_outer = game_logic
        .host_object(enemy_outer_id)
        .unwrap()
        .active_body_ledger.health
        .current;
    for f in 1..=CARPET_BOMB_DOOR_DELAY_FRAMES {
        drive_carpet_frame(&mut game_logic, f);
    }
    assert_eq!(
        game_logic.special_ops.deliveries.carpet_bomb.bombs_dropped, 0,
        "no bomb drops before DoorDelay expires"
    );
    assert_eq!(
        game_logic
            .host_object(enemy_center_id)
            .unwrap()
            .active_body_ledger.health
            .current,
        health_before_center,
        "no damage before first carpet bomb drops"
    );
    assert_eq!(
        game_logic
            .host_object(enemy_outer_id)
            .unwrap()
            .active_body_ledger.health
            .current,
        health_before_outer,
        "no near-line damage before first carpet bomb drops"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::CarpetBomb)
            .is_empty()
    );
    assert!(
        CARPET_BOMB_DROP_DELAY_FRAMES > 0,
        "retail DropDelay residual must be non-zero"
    );

    // Drive the live DeliverPayload + HeightDie + FireWeaponWhenDead lifecycle
    // until every contained payload has dropped and detonated.
    for f in (CARPET_BOMB_DOOR_DELAY_FRAMES + 1)..=300 {
        drive_carpet_frame(&mut game_logic, f);
        if !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::CarpetBomb)
            .is_empty()
        {
            break;
        }
    }
    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::CarpetBomb)
            .is_empty(),
        "CarpetBomb must complete once all 15 payloads detonate via HeightDie"
    );

    let center_hp = game_logic
        .host_object(enemy_center_id)
        .map(|o| o.active_body_ledger.health.current);
    let outer_hp = game_logic
        .host_object(enemy_outer_id)
        .map(|o| o.active_body_ledger.health.current);
    let center_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_center_id,
        health_before_center,
        center_hp.unwrap_or(0.0),
    );
    let outer_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_outer_id,
        health_before_outer,
        outer_hp.unwrap_or(0.0),
    );
    assert!(
        center_dealt + 0.1 >= CARPET_BOMB_DAMAGE
            || center_hp.is_none()
            || center_hp.map(|h| h < health_before_center - CARPET_BOMB_DAMAGE + 1.0) == Some(true)
            || center_hp == Some(0.0)
            || game_logic
                .host_object(enemy_center_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true),
        "enemy at center bomb line must take CarpetBombWeapon damage, got {center_hp:?} dealt={center_dealt}"
    );
    assert!(
        outer_dealt + 0.1 >= CARPET_BOMB_DAMAGE
            || outer_hp.is_none()
            || outer_hp.map(|h| h < health_before_outer - CARPET_BOMB_DAMAGE + 1.0) == Some(true)
            || outer_hp == Some(0.0)
            || game_logic
                .host_object(enemy_outer_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true),
        "enemy near bomb line must take CarpetBombWeapon damage, got {outer_hp:?} dealt={outer_dealt}"
    );
    let friend_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        friend_id,
        500.0,
        game_logic
            .host_object(friend_id)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0),
    );
    assert!(
        friend_dealt > 0.0
            || game_logic
                .host_object(friend_id)
                .map(|o| o.active_body_ledger.health.current < 500.0 || o.status.destroyed)
                .unwrap_or(true),
        "friendly units take CarpetBombWeapon damage (RadiusDamageAffects ALLIES) dealt={friend_dealt}"
    );
    assert!(
        game_logic
            .host_object(far_enemy_id)
            .map(|o| (o.active_body_ledger.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies off the bomb line must be untouched"
    );
    assert_eq!(
        game_logic.timing.logic_random.seed_words(),
        expected_rng.seed_words(),
        "releasing all 15 bombs must consume 2 logic-RNG draws per bomb (X and Y DropVariance)"
    );

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::CarpetBomb);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostStrikePhase::Completed);
    assert_eq!(completed[0].result.multi_strike_applied, CARPET_BOMB_COUNT);

    game_logic.process_destroy_list();
}
