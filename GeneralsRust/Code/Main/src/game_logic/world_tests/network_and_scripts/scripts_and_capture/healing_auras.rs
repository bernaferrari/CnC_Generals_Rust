use super::*;

#[test]
fn ambulance_auto_heal_recovers_infantry_hp() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut ambulance_tpl = crate::game_logic::ThingTemplate::new("AmericaVehicleMedic");
    ambulance_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0)
        .set_cost(600, 0);
    game_logic
        .definitions.templates
        .insert("AmericaVehicleMedic".to_string(), ambulance_tpl);

    let ambulance_id = game_logic
        .create_object("AmericaVehicleMedic", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("infantry");

    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry");
        let _ = infantry.take_damage(40.0, 0, health_events);
        assert!(
            infantry.active_body_ledger.health.current + 0.01 < infantry.active_body_ledger.health.maximum,
            "infantry must be damaged before ambulance heal"
        );
    }
    let before = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .active_body_ledger.health
        .current;

    assert_eq!(game_logic.heal_ambulance_heals(), 0);
    assert!(game_logic.heal_ambulance_heals() == 0);
    assert!(game_logic.heal_ambulance_heals() == 0
        && game_logic.heal_heal_pad_heals() == 0);

    // Live-clock stamp: the C++-faithful sole-benefactor gate
    // (Object.cpp:1905 `now > m_soleHealingBenefactorExpirationFrame`)
    // refuses frame-0 healers, so the fixture clock must sit past frame 0.
    game_logic.timing.frame = 1;
    // Several logic frames of residual AutoHeal (no command required — StartsActive).
    for _ in 0..30 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }

    let after = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .active_body_ledger.health
        .current;
    assert!(
        after > before,
        "ambulance AutoHeal residual must restore infantry HP (before={before}, after={after})"
    );
    assert!(
        game_logic.heal_ambulance_heals() > 0,
        "must record ambulance heal honesty ticks"
    );
    assert!(
        game_logic.heal_ambulance_heals() > 0,
        "ambulance heal residual honesty path"
    );
    assert!(game_logic.heal_ambulance_heals() > 0
        || game_logic.heal_heal_pad_heals() > 0, "combined heal honesty");

    // Ambulance itself still present (not self-healed as infantry residual).
    assert!(
        game_logic
            .host_object(ambulance_id)
            .map(|a| a.is_alive())
            .unwrap_or(false),
        "ambulance must remain alive"
    );
}

#[test]
fn ambulance_auto_heal_out_of_range_then_in_range() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut ambulance_tpl = crate::game_logic::ThingTemplate::new("USA_Ambulance");
    ambulance_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0)
        .set_cost(600, 0);
    game_logic
        .definitions.templates
        .insert("USA_Ambulance".to_string(), ambulance_tpl);

    let _ambulance_id = game_logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(200.0, 0.0, 0.0))
        .expect("infantry");
    {
        let (infantry, health_events) = game_logic
            .host_object_and_health_events_mut(infantry_id)
            .expect("infantry");
        let _ = infantry.take_damage(30.0, 0, health_events);
    }
    let before = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .active_body_ledger.health
        .current;

    // Out of residual radius (100): no heal.
    for _ in 0..15 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }
    let mid = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .active_body_ledger.health
        .current;
    assert!(
        (mid - before).abs() < 0.01,
        "out-of-range infantry must not receive ambulance heal"
    );
    assert!(game_logic.heal_ambulance_heals() == 0);

    // Move into radius.
    {
        let (infantry, fixture_partition_infantry) = game_logic
            .host_object_and_partition_mut(infantry_id)
            .expect("infantry");
        infantry.set_position_with_partition_owner(
            Vec3::new(30.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_infantry,
        );
    }
    // Live-clock stamp past frame 0 (C++ sole-benefactor expiration gate).
    game_logic.timing.frame = 1;
    for _ in 0..30 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }
    let after = game_logic
        .host_object(infantry_id)
        .expect("infantry")
        .active_body_ledger.health
        .current;
    assert!(
        after > before,
        "in-range infantry must recover HP from ambulance residual"
    );
    assert!(game_logic.heal_ambulance_heals() > 0);
}

#[test]
fn ambulance_auto_heal_skips_enemy_infantry() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut ambulance_tpl = crate::game_logic::ThingTemplate::new("AmericaVehicleMedic");
    ambulance_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0)
        .set_cost(600, 0);
    game_logic
        .definitions.templates
        .insert("AmericaVehicleMedic".to_string(), ambulance_tpl);

    let _ambulance_id = game_logic
        .create_object("AmericaVehicleMedic", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy infantry");
    {
        let (enemy, health_events) = game_logic
            .host_object_and_health_events_mut(enemy_id)
            .expect("enemy");
        let _ = enemy.take_damage(40.0, 0, health_events);
    }
    let before = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .active_body_ledger.health
        .current;

    for _ in 0..30 {
        game_logic.update_ambulance_auto_heal(1.0 / 30.0).unwrap();
    }
    let after = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .active_body_ledger.health
        .current;
    assert!(
        (after - before).abs() < 0.01,
        "enemy infantry must not be healed by USA ambulance residual"
    );
    assert!(game_logic.heal_ambulance_heals() == 0);
}

#[test]
fn propaganda_tower_recovers_hp_and_sets_enthusiastic() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .definitions.templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    let tower_id = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(30.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );

    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(40.0, 0, health_events);
        assert!(
            unit.active_body_ledger.health.current + 0.01 < unit.active_body_ledger.health.maximum,
            "unit must be damaged before propaganda heal"
        );
        assert!(!unit.armament.bonuses.enthusiastic);
        assert!(!unit.armament.bonuses.subliminal);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .active_body_ledger.health
        .current;

    assert_eq!(game_logic.propaganda_heals(), 0);
    assert_eq!(game_logic.propaganda_buffs(), 0);
    assert!(game_logic.propaganda_heals() == 0
        && game_logic.propaganda_buffs() == 0);

    // Several logic frames of residual pulse (no command — continuous AoE).
    // C++ attemptHealingFromSoleBenefactor needs now > expiration (0) to claim;
    // frame 60 is also the first scan for a tower present since frame zero.
    game_logic.timing.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }

    let unit = game_logic.host_object(unit_id).expect("unit");
    assert!(
        unit.active_body_ledger.health.current > before,
        "propaganda residual must restore HP (before={before}, after={})",
        unit.active_body_ledger.health.current
    );
    assert!(
        unit.armament.bonuses.enthusiastic,
        "in-range unit must receive ENTHUSIASTIC residual buff"
    );
    assert!(
        !unit.armament.bonuses.subliminal,
        "base tower without upgrade must not grant SUBLIMINAL"
    );
    assert!(
        game_logic.propaganda_heals() > 0,
        "must record propaganda heal honesty ticks"
    );
    assert!(
        game_logic.propaganda_buffs() > 0,
        "must record propaganda buff honesty ticks"
    );
    assert!(game_logic.propaganda_heals() > 0);
    assert!(game_logic.propaganda_buffs() > 0);
    assert!(game_logic.propaganda_heals() > 0
        || game_logic.propaganda_buffs() > 0);

    assert!(
        game_logic
            .host_object(tower_id)
            .map(|t| t.is_alive())
            .unwrap_or(false),
        "tower must remain alive"
    );
}

#[test]
fn propaganda_two_towers_heal_through_sole_benefactor_claim() {
    // C++ PropagandaTowerBehavior.cpp:313 attemptHealingFromSoleBenefactor
    // (amount, tower, scanDelay) + Object.cpp:1883-1910: the first tower to
    // reach the unit claims it; the second cannot heal until the claim expires.
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .definitions.templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);
    let a = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower a");
    let b = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(60.0, 0.0, 0.0))
        .expect("tower b");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(30.0, 0.0, 0.0))
        .expect("unit");
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(60.0, 0, health_events);
    }
    let before = game_logic.host_object(unit_id).unwrap().active_body_ledger.health.current;
    // C++ attemptHealingFromSoleBenefactor needs now > expiration (0) to claim;
    // frame 60 is also the first scan for a tower present since frame zero.
    game_logic.timing.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    let unit = game_logic.host_object(unit_id).unwrap();
    let claimant = unit.condition.healing.sole_healing_benefactor;
    assert!(
        claimant == Some(a) || claimant == Some(b),
        "propaganda heal must claim a tower as sole benefactor, got {claimant:?}"
    );
    assert!(unit.condition.healing.sole_healing_benefactor_expiration_frame > 0);
    let one_frame = unit.active_body_ledger.health.current - before;
    let max_hp = unit.active_body_ledger.health.maximum.max(unit.active_body_ledger.max_health);
    let single = crate::game_logic::host_propaganda::propaganda_heal_amount(
        max_hp,
        false,
        1.0 / 30.0,
    );
    assert!(one_frame > 0.0);
    assert!(
        (one_frame - single).abs() < 1e-3,
        "two towers must not stack: healed {one_frame}, single-tower {single}"
    );
}

#[test]
fn propaganda_tower_out_of_range_then_in_range() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .definitions.templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    let _tower_id = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(250.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(30.0, 0, health_events);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .active_body_ledger.health
        .current;

    // Out of residual radius (150): no heal / no buff.
    game_logic.timing.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..15 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            (unit.active_body_ledger.health.current - before).abs() < 0.01,
            "out-of-range unit must not receive propaganda heal"
        );
        assert!(!unit.armament.bonuses.enthusiastic);
    }
    assert!(game_logic.propaganda_heals() == 0
        && game_logic.propaganda_buffs() == 0);

    // Move into radius — membership waits for the next 2s scan.
    {
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(unit_id)
            .expect("unit");
        unit.set_position_with_partition_owner(
            Vec3::new(40.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
    }
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            !unit.armament.bonuses.enthusiastic,
            "enter waits for next scan (C++ m_scanDelayInFrames)"
        );
    }
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES,
    );
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            unit.active_body_ledger.health.current > before,
            "in-range unit must recover HP from propaganda residual"
        );
        assert!(unit.armament.bonuses.enthusiastic);
    }
    assert!(game_logic.propaganda_heals() > 0
        || game_logic.propaganda_buffs() > 0);

    // Leave radius: buff sticks until the next scan.
    {
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(unit_id)
            .expect("unit");
        unit.set_position_with_partition_owner(
            Vec3::new(300.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
    }
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            unit.armament.bonuses.enthusiastic,
            "leave keeps ENTHUSIASTIC until next scan"
        );
    }
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES,
    );
    game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = game_logic.host_object(unit_id).expect("unit");
        assert!(
            !unit.armament.bonuses.enthusiastic,
            "next scan after leave must clear ENTHUSIASTIC"
        );
        assert!(!unit.armament.bonuses.subliminal);
    }
}

#[test]
fn propaganda_tower_skips_enemy_units() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .definitions.templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    let _tower_id = game_logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy");
    {
        let (enemy, health_events) = game_logic
            .host_object_and_health_events_mut(enemy_id)
            .expect("enemy");
        let _ = enemy.take_damage(40.0, 0, health_events);
    }
    let before = game_logic
        .host_object(enemy_id)
        .expect("enemy")
        .active_body_ledger.health
        .current;

    game_logic.timing.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    let enemy = game_logic.host_object(enemy_id).expect("enemy");
    assert!(
        (enemy.active_body_ledger.health.current - before).abs() < 0.01,
        "enemy unit must not be healed by China speaker tower residual"
    );
    assert!(!enemy.armament.bonuses.enthusiastic);
    assert!(game_logic.propaganda_heals() == 0
        && game_logic.propaganda_buffs() == 0);
}

#[test]
fn propaganda_tower_subliminal_upgrade_buff_and_faster_heal() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    game_logic
        .definitions.templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    // C++ PropagandaTowerBehavior::effectLogic:275 reads
    // getControllingPlayer()->hasUpgradeComplete(m_upgradeRequired): the
    // subliminal upgrade lives on the tower's controlling PLAYER (owner + team
    // provenance), never on the tower object, so the fixture registers the
    // China player, completes the upgrade there, and owner-stamps the tower.
    ensure_test_player_for_team(&mut game_logic, Team::China);
    {
        let player = game_logic.get_player_mut(1).expect("china player");
        player.completed_upgrades.insert(
            crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING.to_string(),
        );
    }
    let tower_id = game_logic
        .create_object_for_player("ChinaSpeakerTower", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("speaker tower");

    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(40.0, 0, health_events);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .active_body_ledger.health
        .current;

    // A scan grants the buff immediately; advance past frame zero so the
    // sole healing benefactor can claim the recipient as well.
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES,
    );
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }

    let unit = game_logic.host_object(unit_id).expect("unit");
    assert!(unit.armament.bonuses.enthusiastic);
    assert!(
        unit.armament.bonuses.subliminal,
        "upgraded tower must grant SUBLIMINAL residual buff"
    );
    // 4% of max (80) per second * 1s = ~3.2 HP; base would be ~1.6.
    assert!(
        unit.active_body_ledger.health.current > before + 2.5,
        "upgraded heal rate residual should exceed base (before={before}, after={})",
        unit.active_body_ledger.health.current
    );
    assert!(game_logic.propaganda_heals() > 0
        || game_logic.propaganda_buffs() > 0);
}

#[test]
fn propaganda_tower_name_helix_propaganda_heals() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut tower_tpl = crate::game_logic::ThingTemplate::new("ChinaHelixPropagandaTower");
    tower_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0)
        .set_cost(0, 0);
    game_logic
        .definitions.templates
        .insert("ChinaHelixPropagandaTower".to_string(), tower_tpl);

    let _tower_id = game_logic
        .create_object(
            "ChinaHelixPropagandaTower",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("helix prop tower");
    let unit_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(25.0, 0.0, 0.0))
        .expect("unit");
    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when the
    // Object's WeaponSet has a damage weapon (hasAnyDamageWeapon); the
    // TestInfantry template authors none, so the fixture arms it.
    crate::fixture_content::arm_with_stats(
        game_logic.host_object_mut(unit_id).expect("unit"),
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        },
    );
    {
        let (unit, health_events) = game_logic
            .host_object_and_health_events_mut(unit_id)
            .expect("unit");
        let _ = unit.take_damage(30.0, 0, health_events);
    }
    let before = game_logic
        .host_object(unit_id)
        .expect("unit")
        .active_body_ledger.health
        .current;

    // C++ attemptHealingFromSoleBenefactor needs now > expiration (0) to claim;
    // frame 60 is also the first scan for a tower present since frame zero.
    game_logic.timing.frame = 60;
    game_logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    for _ in 0..30 {
        game_logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    }
    let unit = game_logic.host_object(unit_id).expect("unit");
    assert!(unit.active_body_ledger.health.current > before);
    assert!(unit.armament.bonuses.enthusiastic);
    assert!(game_logic.propaganda_heals() > 0
        || game_logic.propaganda_buffs() > 0);
}
