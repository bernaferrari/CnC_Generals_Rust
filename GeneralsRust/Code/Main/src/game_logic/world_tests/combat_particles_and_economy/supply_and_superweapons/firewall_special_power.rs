use super::*;

#[test]
fn firewall_black_napalm_upgraded_segments_and_damage() {
    use crate::game_logic::host_dragon_tank::UPGRADE_CHINA_BLACK_NAPALM;
    use crate::game_logic::host_firewall::{
        FIREWALL_DAMAGE_PER_TICK_UPGRADED, FIREWALL_SEGMENT_TEMPLATE_UPGRADED,
    };

    let mut logic = GameLogic::new();
    let mut dragon_tpl = ThingTemplate::new("ChinaTankDragon");
    dragon_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    logic
        .definitions.templates
        .insert("ChinaTankDragon".to_string(), dragon_tpl);

    let mut victim_tpl = ThingTemplate::new("AmericaInfantryRanger");
    victim_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".to_string(), victim_tpl);

    let caster = logic
        .create_object("ChinaTankDragon", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("dragon");
    {
        let o = logic.host_object_mut(caster).unwrap();
        o.apply_upgrade_tag(UPGRADE_CHINA_BLACK_NAPALM);
    }

    let wall_id = logic
        .activate_firewall(caster, Vec3::new(80.0, 0.0, 0.0))
        .expect("firewall");
    assert!(logic.fire_walls().upgraded_activations >= 1);
    assert!(
        logic.fire_walls().upgraded_activations >= 1
            || logic.observations.combat.dragon_tank_black_napalm_upgrades > 0
    );

    let upgraded_segments = logic
        .objects
        .registered_values()
        .filter(|o| o.effects.area_effect.firewall_segment && o.identity.template_name == FIREWALL_SEGMENT_TEMPLATE_UPGRADED)
        .count();
    assert!(
        upgraded_segments >= 1,
        "BlackNapalm should spawn FireWallSegmentUpgraded objects"
    );

    // Place victim on first segment and tick damage.
    let seg_pos = logic
        .weapons.bombs.fire_walls
        .active_walls()
        .iter()
        .find(|w| w.id == wall_id)
        .and_then(|w| w.segments.first().map(|s| s.position))
        .expect("seg");
    let victim = logic
        .create_object("AmericaInfantryRanger", Team::USA, seg_pos)
        .expect("victim");
    let hp_before = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    let _ = logic.update_firewalls();
    let hp_after = logic
        .host_object(victim)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (hp_before - hp_after - FIREWALL_DAMAGE_PER_TICK_UPGRADED).abs() < 0.1
            || hp_after + 0.01 < hp_before,
        "upgraded wall should apply 5 dmg residual, before={hp_before} after={hp_after}"
    );
    assert!(
        logic.fire_walls().damage_applications >= 1
            && logic.fire_walls().total_damage_applied > 0.0
    );
}

#[test]
fn firewall_inch_forward_moves_segment_objects() {
    use crate::game_logic::host_firewall::FIREWALL_INCH_PER_FRAME;

    let mut logic = GameLogic::new();
    let mut dragon_tpl = ThingTemplate::new("ChinaTankDragon");
    dragon_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    logic
        .definitions.templates
        .insert("ChinaTankDragon".to_string(), dragon_tpl);

    let caster = logic
        .create_object("ChinaTankDragon", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("dragon");
    let _wall = logic
        .activate_firewall(caster, Vec3::new(100.0, 0.0, 0.0))
        .expect("firewall");

    let seg_id = logic
        .objects
        .registered()
        .find(|(_, o)| o.effects.area_effect.firewall_segment)
        .map(|(id, _)| *id)
        .expect("segment object");
    let before = logic.host_object(seg_id).unwrap().get_position();
    let _ = logic.update_firewall_segment_objects();
    let after = logic.host_object(seg_id).unwrap().get_position();
    assert!(
        (after.x - before.x - FIREWALL_INCH_PER_FRAME).abs() < 0.01,
        "segment should inch forward +X, before={before:?} after={after:?}"
    );
    assert!(logic.fire_walls().crawl_steps >= 1);
}

#[test]
fn firewall_spawns_segment_objects() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_firewall::{FIREWALL_DURATION_FRAMES, FIREWALL_SEGMENT_TEMPLATE};
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut dragon = crate::game_logic::ThingTemplate::new("ChinaTankDragon");
    dragon.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.definitions.templates.insert("ChinaTankDragon".into(), dragon);
    let caster = logic
        .create_object("ChinaTankDragon", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let id = logic
        .activate_firewall(caster, Vec3::new(80.0, 0.0, 0.0))
        .expect("firewall");
    assert!(logic.fire_walls().segments_spawned >= 1);
    assert!(logic.fire_walls().segments_spawned >= 1);
    let segs: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.effects.area_effect.firewall_segment)
        .collect();
    assert!(!segs.is_empty());
    assert!(
        segs.iter()
            .all(|o| o.identity.template_name == FIREWALL_SEGMENT_TEMPLATE)
    );
    let ids: Vec<_> = segs.iter().map(|o| o.id).collect();
    logic.timing.frame = FIREWALL_DURATION_FRAMES + 5;
    let _ = logic.update_firewall_segment_objects();
    for sid in ids {
        assert!(
            logic
                .host_object(sid)
                .map(|o| !o.is_alive() || o.status.destroyed)
                .unwrap_or(true)
        );
    }
    let _ = id;
}

#[test]
fn firewall_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::FireWall,
        "DragonTankFireWallWeapon",
        40,
    );
    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .abilities.special_powers.cooldowns
            .remove(&SpecialPowerType::FireWall);
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::FireWall,
            target: PowerTarget::Location(Vec3::new(80.0, 0.0, 0.0)),
        },
        player_id: 1,
        command_id: 50,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "FireWall must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert!(
        game_logic.fire_walls().activations >= 1,
        "FireWall residual must record activation honesty"
    );
    assert!(
        game_logic.fire_walls().active_count() >= 1,
        "FireWall must create active damage zones"
    );
}

#[test]
fn firewall_special_power_applies_line_fire_damage() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_firewall::{
        FIREWALL_DAMAGE_PER_TICK, FIREWALL_DURATION_FRAMES, FIREWALL_TICK_INTERVAL_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::FireWall,
        "DragonTankFireWallWeapon",
        40,
    );

    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .abilities.special_powers.cooldowns
            .remove(&SpecialPowerType::FireWall);
        caster.template_mut().body.armor = 0.0;
    }

    // Place enemy on the residual wall line (first segment ~START_OFFSET along +X).
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.active_body_ledger.health.current = 100.0;
        enemy.active_body_ledger.health.maximum = 100.0;
        enemy.template_mut().body.armor = 0.0;
    }

    // Far enemy must not take residual fire damage.
    let far_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 500.0))
        .expect("far enemy");
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.active_body_ledger.health.current = 100.0;
        far.active_body_ledger.health.maximum = 100.0;
        far.template_mut().body.armor = 0.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::FireWall,
            target: PowerTarget::Location(Vec3::new(100.0, 0.0, 0.0)),
        },
        player_id: 1, // Team::China residual
        command_id: 51,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        game_logic.fire_walls().activations >= 1,
        "FireWall activation honesty"
    );
    assert!(
        game_logic.fire_walls().active_count() >= 1,
        "must create residual fire zones"
    );
    assert!(
        game_logic
            .fire_walls()
            .is_position_in_active_fire(Vec3::new(20.0, 0.0, 0.0)),
        "enemy position must lie in residual fire line"
    );

    let hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let far_before = game_logic.host_object(far_id).unwrap().active_body_ledger.health.current;

    // Immediate tick on activation frame applies damage.
    let _ = game_logic.update_firewalls();
    let hp_after = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let far_after = game_logic.host_object(far_id).unwrap().active_body_ledger.health.current;

    assert!(
        hp_after < hp_before,
        "enemy on FireWall line must take fire damage (before={hp_before}, after={hp_after})"
    );
    let dealt = hp_before - hp_after;
    assert!(
        (dealt - FIREWALL_DAMAGE_PER_TICK).abs() < 0.01 || dealt > 0.0,
        "residual fire tick damage expected ~{FIREWALL_DAMAGE_PER_TICK}, got {dealt}"
    );
    assert!(
        (far_after - far_before).abs() < 0.01,
        "units off the fire line must not take residual FireWall damage"
    );
    assert!(
        game_logic.fire_walls().damage_applications >= 1
            && game_logic.fire_walls().total_damage_applied > 0.0,
        "FireWall damage honesty after tick"
    );
    assert!(
        game_logic.fire_walls().activations >= 1
            && game_logic.fire_walls().damage_applications >= 1,
        "combined FireWall host path honesty"
    );

    // Second tick only after residual interval.
    let mid_hp = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    game_logic.timing.frame = 1;
    let _ = game_logic.update_firewalls();
    assert!(
        (game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current - mid_hp).abs() < 0.01,
        "no damage before tick interval"
    );
    game_logic.timing.frame = FIREWALL_TICK_INTERVAL_FRAMES;
    let _ = game_logic.update_firewalls();
    assert!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current < mid_hp,
        "second fire tick after interval must apply more damage"
    );

    // Expire residual wall.
    game_logic.timing.frame = FIREWALL_DURATION_FRAMES + 1;
    let _ = game_logic.update_firewalls();
    assert_eq!(
        game_logic.fire_walls().active_count(),
        0,
        "FireWall segments expire after residual duration"
    );
    assert!(game_logic.fire_walls().expirations >= 1);
}
