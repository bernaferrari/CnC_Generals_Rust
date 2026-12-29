//! Behavior suite extracted from `unit_residuals`.
use super::*;

/// C++ `UseRiderStealth` (StealthUpdate.cpp:531-556): the first contained
/// rider's StealthUpdate rules and CAN_STEALTH decide whether the bike cloaks.
#[test]
fn combat_cycle_use_rider_stealth_cloaks_from_rider() {
    use crate::game_logic::object::{StealthForbiddenConditions as C, StealthUpdateData};

    let mut game_logic = GameLogic::new();
    let mut bike_tpl = crate::game_logic::ThingTemplate::new("TestRiderBike");
    bike_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    bike_tpl.stealth.stealth_update = Some(StealthUpdateData {
        stealth_delay_frames: 0,
        use_rider_stealth: true,
        innate_stealth: false,
        ..Default::default()
    });
    game_logic
        .definitions.templates
        .insert("TestRiderBike".to_string(), bike_tpl);
    let mut sniper_tpl = crate::game_logic::ThingTemplate::new("TestStealthRider");
    sniper_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    sniper_tpl.stealth.stealth_update = Some(StealthUpdateData {
        stealth_delay_frames: 0,
        forbidden_conditions: C::FIRING_WEAPON,
        ..Default::default()
    });
    game_logic
        .definitions.templates
        .insert("TestStealthRider".to_string(), sniper_tpl);
    let mut plain_tpl = crate::game_logic::ThingTemplate::new("TestPlainRider");
    plain_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .definitions.templates
        .insert("TestPlainRider".to_string(), plain_tpl);

    let bike_id = game_logic
        .create_object("TestRiderBike", Team::GLA, Vec3::ZERO)
        .expect("bike");
    let stealth_rider = game_logic
        .create_object("TestStealthRider", Team::GLA, Vec3::ZERO)
        .expect("stealth rider");
    let plain_rider = game_logic
        .create_object("TestPlainRider", Team::GLA, Vec3::ZERO)
        .expect("plain rider");

    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic.host_object(bike_id).unwrap().status.stealthed,
        "riderless UseRiderStealth bike lacks CAN_STEALTH"
    );

    game_logic
        .host_object_mut(bike_id)
        .unwrap()
        .transit.occupants
        .push(stealth_rider);
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic.host_object(bike_id).unwrap().status.stealthed,
        "stealthy rider cloaks the bike"
    );

    game_logic
        .host_object_mut(bike_id)
        .unwrap()
        .set_status_firing_weapon(true);
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic.host_object(bike_id).unwrap().status.stealthed,
        "the rider's FIRING_WEAPON rule reveals the firing bike"
    );

    {
        let bike = game_logic.host_object_mut(bike_id).unwrap();
        bike.set_status_firing_weapon(false);
        bike.transit.occupants = vec![plain_rider];
    }
    game_logic.timing.frame += 1;
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic.host_object(bike_id).unwrap().status.stealthed,
        "a rider without CAN_STEALTH does not cloak the bike"
    );
}

#[test]
fn stealth_black_market_requires_live_owned_black_market_kind() {
    use crate::game_logic::object::{StealthForbiddenConditions as C, StealthUpdateData};
    let run = |fake: bool, sold: bool, construction: bool, dead: bool, market_kind: bool| {
        let mut logic = GameLogic::new();
        let mut unit = crate::game_logic::ThingTemplate::new("MarketStealthUnit");
        unit.add_kind_of(KindOf::Infantry).set_health(100.0);
        unit.stealth.stealth_update = Some(StealthUpdateData {
            stealth_delay_frames: 0,
            forbidden_conditions: C::NO_BLACK_MARKET,
            innate_stealth: true,
            ..Default::default()
        });
        logic.definitions.templates.insert("MarketStealthUnit".into(), unit);
        let mut market = crate::game_logic::ThingTemplate::new("Market");
        market.add_kind_of(KindOf::Structure).set_health(100.0);
        if market_kind {
            market.add_kind_of(KindOf::FSBlackMarket);
        }
        if fake {
            market.add_kind_of(KindOf::FSFake);
        }
        logic.definitions.templates.insert("Market".into(), market);
        let unit = logic.create_object("MarketStealthUnit", Team::GLA, Vec3::ZERO).unwrap();
        let market = logic.create_object("Market", Team::GLA, Vec3::ZERO).unwrap();
        let market = logic.host_object_mut(market).unwrap();
        market.status.sold = sold;
        market.status.under_construction = construction;
        if dead {
            market.status.destroyed = true;
        }
        logic.timing.frame = 1;
        logic.update_stealth_and_detection().unwrap();
        logic.host_object(unit).unwrap().status.stealthed
    };
    assert!(run(false, false, false, false, true));
    assert!(!run(true, false, false, false, false), "fake-only structure is not a black market");
    assert!(run(true, false, false, false, true), "FS_BLACK_MARKET qualifies even when also FS_FAKE");
    assert!(!run(false, true, false, false, true));
    assert!(!run(false, false, true, false, true));
    assert!(!run(false, false, false, true, true));
    assert!(!run(false, false, false, false, false));
}

#[test]
fn lazr_patriot_laser_dual_slot() {
    use crate::game_logic::host_base_defense::{
        LAZR_PATRIOT_AIR_DAMAGE, LAZR_PATRIOT_GROUND_DAMAGE, LAZR_PATRIOT_PRIMARY_WEAPON,
        LAZR_PATRIOT_SECONDARY_WEAPON,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();

    let mut pat_tpl = crate::game_logic::ThingTemplate::new("Lazr_AmericaPatriotBattery");
    pat_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::FSBaseDefense)
        .set_health(1000.0)
        .set_primary_weapon_name(LAZR_PATRIOT_PRIMARY_WEAPON)
        .set_secondary_weapon_name(crate::game_logic::host_base_defense::LAZR_PATRIOT_ASSIST_WEAPON)
        .set_tertiary_weapon_name(LAZR_PATRIOT_SECONDARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("Lazr_AmericaPatriotBattery".to_string(), pat_tpl);

    let mut enemy_tpl = crate::game_logic::ThingTemplate::new("TestTank");
    enemy_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(500.0);
    game_logic
        .definitions.templates
        .insert("TestTank".to_string(), enemy_tpl);

    let mut air_tpl = crate::game_logic::ThingTemplate::new("TestJet");
    air_tpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    game_logic.definitions.templates.insert("TestJet".to_string(), air_tpl);

    let pat_id = game_logic
        .create_object(
            "Lazr_AmericaPatriotBattery",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("lazr patriot");
    // Mark constructed (structures start under construction).
    if let Some(p) = game_logic.host_object_mut(pat_id) {
        p.set_status_under_construction(false);
        p.work.construction.percent = 100.0;
    }

    {
        let p = game_logic.host_object(pat_id).expect("patriot");
        assert_eq!(p.authored_weapon_name_for_slot(0), Some(LAZR_PATRIOT_PRIMARY_WEAPON));
        let g = p.armament.weapon.as_ref().expect("Lazr ground residual");
        assert!(
            (g.damage - LAZR_PATRIOT_GROUND_DAMAGE).abs() < 0.5,
            "Lazr Patriot ground 40, got {}",
            g.damage
        );
        // Retail AA lives in TERTIARY (SECONDARY = assist weapon).
        let a = p.armament.tertiary_weapon.as_deref().expect("Lazr AA residual");
        assert!(
            (a.damage - LAZR_PATRIOT_AIR_DAMAGE).abs() < 0.5,
            "Lazr Patriot AA 35, got {}",
            a.damage
        );
        assert!(a.can_target_air);
    }

    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(100.0, 0.0, 0.0))
        .expect("enemy");
    let air_id = game_logic
        .create_object("TestJet", Team::GLA, Vec3::new(0.0, 200.0, 0.0))
        .expect("air");
    if let Some(a) = game_logic.host_object_mut(air_id) {
        a.status.airborne_target = true;
    }

    // Ground residual auto-fire.
    let hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    {
        let p = game_logic.host_object_mut(pat_id).unwrap();
        if let Some(w) = p.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
        if let Some(w) = p.armament.secondary_weapon.as_deref_mut() {
            w.last_fire_time = -10.0;
        }
    }
    game_logic.feedback.health_events.clear_damage();
    game_logic.timing.frame = 30;
    for _ in 0..30 {
        game_logic.try_base_defense_fire(pat_id);
        game_logic.apply_owned_projectileless_delayed_damage().unwrap();
        let _ = game_logic
            .update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP)
            .unwrap();
        let hp_now = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
        if hp_now < hp_before || game_logic.base_defense_fires() > 0 {
            break;
        }
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    }

    let hp_after = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let dealt_g = test_observed_damage_to(&game_logic.feedback.health_events, enemy_id, hp_before, hp_after);
    assert!(
        dealt_g > 0.0 || hp_after < hp_before,
        "Lazr Patriot ground residual must damage (dealt={dealt_g}, before={hp_before}, after={hp_after})"
    );
    assert!(
        game_logic.observations.combat.patriot_ground_fires > 0
            || game_logic.base_defense_fires() > 0,
        "patriot residual fire honesty"
    );

    // AA residual: force secondary by placing only air target in range.
    let _ = game_logic; // keep air for dual-slot path on next shot
    let air_hp_before = game_logic.host_object(air_id).unwrap().active_body_ledger.health.current;
    // Move ground enemy out of range so dual-slot prefers AA.
    if let Some((e, fixture_partition_e)) = game_logic.host_object_and_partition_mut(enemy_id) {
        e.set_position_with_partition_owner(
            Vec3::new(5000.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_e,
        );
    }
    {
        let p = game_logic.host_object_mut(pat_id).unwrap();
        if let Some(w) = p.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
        if let Some(w) = p.armament.secondary_weapon.as_deref_mut() {
            w.last_fire_time = -10.0;
        }
    }
    game_logic.feedback.health_events.clear_damage();
    game_logic.timing.frame = 90;
    for _ in 0..30 {
        game_logic.try_base_defense_fire(pat_id);
        game_logic.apply_owned_projectileless_delayed_damage().unwrap();
        let _ = game_logic
            .update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP)
            .unwrap();
        let hp_now = game_logic.host_object(air_id).unwrap().active_body_ledger.health.current;
        if hp_now < air_hp_before {
            break;
        }
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    }

    let air_hp_after = game_logic.host_object(air_id).unwrap().active_body_ledger.health.current;
    let dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        air_id,
        air_hp_before,
        air_hp_after,
    );
    assert!(
        dealt > 0.0 || air_hp_after < air_hp_before,
        "Lazr Patriot AA residual must damage aircraft (dealt={dealt}, before={air_hp_before} after={air_hp_after})"
    );
}

/// Laser Patriot family keys on the authored Lazr WeaponSet, not
/// the `Lazr_` template name.
#[test]
fn laser_patriot_keys_on_authored_weapon_not_template_name() {
    use crate::game_logic::host_base_defense::{
        LAZR_PATRIOT_GROUND_DAMAGE, LAZR_PATRIOT_PRIMARY_WEAPON, LAZR_PATRIOT_SECONDARY_WEAPON,
        PATRIOT_GROUND_DAMAGE, PATRIOT_PRIMARY_WEAPON, PATRIOT_SECONDARY_WEAPON,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    for (name, primary, secondary) in [
        (
            "AmericaPatriotBattery",
            LAZR_PATRIOT_PRIMARY_WEAPON,
            LAZR_PATRIOT_SECONDARY_WEAPON,
        ),
        (
            "Lazr_AmericaPatriotBattery",
            PATRIOT_PRIMARY_WEAPON,
            PATRIOT_SECONDARY_WEAPON,
        ),
    ] {
        let mut tpl = crate::game_logic::ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .add_kind_of(KindOf::FSBaseDefense)
            .set_health(1000.0)
            .set_primary_weapon_name(primary)
            .set_secondary_weapon_name(secondary);
        game_logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let authored_lazr = game_logic
        .create_object("AmericaPatriotBattery", Team::USA, Vec3::ZERO)
        .expect("authored lazr");
    let named_lazr = game_logic
        .create_object(
            "Lazr_AmericaPatriotBattery",
            Team::USA,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("named lazr");
    let g = game_logic
        .host_object(authored_lazr)
        .and_then(|o| o.armament.weapon.clone())
        .expect("ground");
    assert!(
        (g.damage - LAZR_PATRIOT_GROUND_DAMAGE).abs() < 0.5,
        "authored Lazr weapon must select laser family, got {}",
        g.damage
    );
    let g = game_logic
        .host_object(named_lazr)
        .and_then(|o| o.armament.weapon.clone())
        .expect("ground");
    assert!(
        (g.damage - PATRIOT_GROUND_DAMAGE).abs() < 0.5,
        "Lazr_ name with stock weapon must stay stock, got {}",
        g.damage
    );
}

/// object_hit Avenger designator paint / air laser route on the
/// authored fired weapon (C++ Weapon::fireWeapon -> DamageInfo from the
/// WeaponTemplate), not on an `is_avenger_template` chassis-name gate.
#[test]
fn avenger_object_hit_routes_on_authored_weapon_not_chassis_name_hq_2qedt_161() {
    use crate::game_logic::host_avenger::{
        AVENGER_AIR_LASER, AVENGER_FAERIE_FIRE_DURATION_FRAMES, AVENGER_TARGET_DESIGNATOR,
        is_avenger_template,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    let mut carrier = crate::game_logic::ThingTemplate::new("AuthoredDesignatorCarrier");
    carrier
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0)
        .set_primary_weapon_name(AVENGER_TARGET_DESIGNATOR)
        .set_secondary_weapon_name(AVENGER_AIR_LASER);
    assert!(!is_avenger_template(&carrier.name));
    game_logic
        .definitions.templates
        .insert(carrier.name.clone(), carrier);
    let mut decoy = crate::game_logic::ThingTemplate::new("USA_Avenger");
    decoy.add_kind_of(KindOf::Vehicle).set_health(300.0);
    game_logic.definitions.templates.insert(decoy.name.clone(), decoy);
    let decoy_id = game_logic.create_object("USA_Avenger", Team::USA, Vec3::ZERO).unwrap();
    assert!(game_logic.host_object(decoy_id).unwrap().armament.weapon.is_none(),
        "an Avenger name alone must not create a designator");
    let mut tank = crate::game_logic::ThingTemplate::new("PaintVictimTank");
    tank.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    game_logic.definitions.templates.insert(tank.name.clone(), tank);
    let mut jet = crate::game_logic::ThingTemplate::new("AirLaserVictimJet");
    jet.add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    game_logic.definitions.templates.insert(jet.name.clone(), jet);

    // Primary designator vs ground: authored FAERIE_FIRE owns the paint.
    let shooter = game_logic
        .create_object("AuthoredDesignatorCarrier", Team::USA, Vec3::ZERO)
        .unwrap();
    let tank_id = game_logic
        .create_object("PaintVictimTank", Team::China, Vec3::new(60.0, 0.0, 0.0))
        .unwrap();
    game_logic.timing.frame = 100;
    {
        let frame = game_logic.timing.frame;
        let a = game_logic.host_object_mut(shooter).unwrap();
        a.targeting.target = Some(tank_id);
        a.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        a.armament.firing.active_weapon_slot = 0;
        if let Some(w) = a.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
            w.pre_attack_delay = 0.0;
        }
    }
    let mut painted_at = None;
    for _ in 0..4 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        step_authored_combat(&mut game_logic, &[shooter, tank_id]);
        if painted_at.is_none() && game_logic.host_object(tank_id).unwrap().is_faerie_fire() {
            painted_at = Some(game_logic.timing.frame);
        }
    }
    let painted_at = painted_at.expect("authored designator paints FAERIE_FIRE");
    assert_eq!(
        game_logic.host_object(tank_id).unwrap().condition.damage.faerie_fire_until_frame,
        painted_at + AVENGER_FAERIE_FIRE_DURATION_FRAMES
    );
    assert_eq!(game_logic.host_object(tank_id).unwrap().active_body_ledger.health.current, 100.0);

    // Secondary air laser vs aircraft: authored identity counts the shot and
    // deals authored damage through the generic hit path.
    let jet_id = game_logic
        .create_object("AirLaserVictimJet", Team::China, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    let hp_before = game_logic.host_object(jet_id).unwrap().active_body_ledger.health.current;
    {
        let a = game_logic.host_object_mut(shooter).unwrap();
        a.targeting.target = Some(jet_id);
        a.status.airborne_target = false;
        a.armament.firing.active_weapon_slot = 1;
        if let Some(w) = a.armament.secondary_weapon.as_deref_mut() {
            w.last_fire_time = -10.0;
            w.reload_time = 0.05;
            w.pre_attack_delay = 0.0;
        }
    }
    game_logic.host_object_mut(jet_id).unwrap().status.airborne_target = true;
    for _ in 0..4 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        step_authored_combat(&mut game_logic, &[shooter, jet_id]);
    }
    assert!(game_logic.host_object(jet_id).unwrap().active_body_ledger.health.current < hp_before);
}

#[test]
fn humvee_tow_object_hit_and_unit_map_key_on_authored_weapon_not_chassis_name_hq_2qedt_246() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    use crate::game_logic::host_humvee::{
        HUMVEE_GROUND_TOW_DAMAGE, HUMVEE_GUN_WEAPON, HUMVEE_MISSILE_WEAPON, is_humvee_template,
    };
    use crate::game_logic::weapon_bootstrap::{
        ensure_host_weapon_store, primary_weapon_name_for_unit, secondary_weapon_name_for_unit,
    };

    ensure_host_weapon_store();
    for name in [
        "USA_Humvee",
        "AmericaVehicleHumvee",
        "TestHumvee",
        "GoldenHumvee",
    ] {
        assert_eq!(primary_weapon_name_for_unit(name), None, "{name}");
        assert_eq!(secondary_weapon_name_for_unit(name), None, "{name}");
    }

    const CARRIER: &str = "AuthoredTowCarrier";
    assert!(!is_humvee_template(CARRIER));
    let mut game_logic = GameLogic::new();
    admit_fixture_content(
        &mut game_logic,
        &[
            FixtureObject::new(CARRIER)
                .kind_of("VEHICLE CAN_ATTACK")
                .health(400.0)
                .module("Behavior = AIUpdateInterface TowAI\nEnd")
                .weapon("PRIMARY", HUMVEE_GUN_WEAPON)
                .weapon("SECONDARY", HUMVEE_MISSILE_WEAPON),
            FixtureObject::new("TowVictimTank").kind_of("VEHICLE").health(800.0),
        ],
        &[
            FixtureWeapon::new(HUMVEE_GUN_WEAPON)
                .damage(10.0)
                .range(150.0)
                .damage_type("SMALL_ARMS"),
            FixtureWeapon::new(HUMVEE_MISSILE_WEAPON)
                .damage(HUMVEE_GROUND_TOW_DAMAGE)
                .radius(5.0)
                .range(150.0)
                .delay_ms(1000)
                .damage_type("EXPLOSION")
                .clip(1, 2000)
                .field("WeaponSpeed = 600"),
        ],
    );

    let shooter = game_logic
        .create_object(CARRIER, Team::USA, Vec3::ZERO)
        .unwrap();
    let victim_id = game_logic
        .create_object("TowVictimTank", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    game_logic.set_current_frame(100);
    let victim_pos = game_logic.host_object(victim_id).unwrap().get_position();
    {
        let carrier = game_logic.host_object_mut(shooter).unwrap();
        assert_eq!(carrier.authored_weapon_name_for_slot(1), Some(HUMVEE_MISSILE_WEAPON));
        assert!(carrier.set_weapon_lock(1, WeaponLockType::LockedPermanently));
        carrier.set_prev_victim_pos(Some(victim_pos));
    }
    let damage_type = crate::game_logic::combat::DamageType::Explosive;
    let victim = game_logic.host_object(victim_id).unwrap();
    let before = victim.active_body_ledger.health.current;
    let expected_damage = crate::game_logic::armor::adjust_damage(
        victim,
        damage_type,
        HUMVEE_GROUND_TOW_DAMAGE,
    );
    assert!(expected_damage > 0.0);
    assert_eq!(
        game_logic.attack_fire_weapon_update(shooter, victim_id, 100.0 / 30.0),
        crate::game_logic::AttackFireResult::Success
    );
    assert_eq!(game_logic.host_object(shooter).unwrap().armament.firing.last_fire_slot, 1);
    for frame in 101..=106 {
        game_logic.set_current_frame(frame);
        game_logic.apply_owned_projectileless_delayed_damage().unwrap();
    }
    let victim = game_logic.host_object(victim_id).unwrap();
    assert_eq!(victim.active_body_ledger.last_damage_info_type, Some(damage_type));
    assert_eq!(
        before - victim.active_body_ledger.health.current,
        expected_damage,
        "Weapon::fireWeapon applies the authored TOW damage to this renamed carrier's target"
    );
}

/// Combat Cycle rider switch / stealth / Kell transfer gates key
/// on the container state (installed transport or authored RiderChangeContain),
/// never on the template basename.  A "CombatBike"-named vehicle without that
/// state must not accept a rider weapon swap.
#[test]
fn combat_cycle_gates_key_on_container_not_template_name() {
    use crate::game_logic::host_combat_cycle::{CombatCycleRider, REBEL_BIKER_MG};
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut bike_tpl = crate::game_logic::ThingTemplate::new("GLAVehicleCombatBike");
    bike_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0)
        .set_primary_weapon_name(REBEL_BIKER_MG);
    game_logic
        .definitions.templates
        .insert("GLAVehicleCombatBike".to_string(), bike_tpl);
    let bike_id = game_logic
        .create_object("GLAVehicleCombatBike", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bike");
    game_logic
        .host_object_mut(bike_id)
        .expect("bike")
        .transit.passengers.is_combat_cycle_transport = false;
    assert!(
        !game_logic.apply_combat_cycle_rider(bike_id, CombatCycleRider::TunnelDefender),
        "name-only bike (no transport/RiderChangeContain) must not swap rider weapon"
    );
}

#[test]
fn dragon_black_napalm_keys_on_authored_flame_weapon_not_chassis_name() {
    use crate::game_logic::host_dragon_tank::DRAGON_TANK_FLAME_WEAPON;
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    // Dragon-named chassis without the authored flame; neutral name WITH it.
    for (name, primary) in [
        ("ChinaTankDragon", None),
        ("ModdedFlameVehicle", Some(DRAGON_TANK_FLAME_WEAPON)),
    ] {
        let mut tpl = crate::game_logic::ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(400.0);
        if let Some(p) = primary {
            tpl.set_primary_weapon_name(p);
        }
        game_logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let named = game_logic.create_object("ChinaTankDragon", Team::China, Vec3::ZERO).unwrap();
    let authored = game_logic.create_object("ModdedFlameVehicle", Team::China, Vec3::ZERO).unwrap();
    assert!(
        !game_logic.apply_dragon_black_napalm_upgrade(named),
        "Dragon chassis name without authored flame weapon must not take Black Napalm"
    );
    assert!(
        game_logic.apply_dragon_black_napalm_upgrade(authored),
        "authored DragonTankFlameWeapon primary must take Black Napalm"
    );
}

/// C++ PhysicsUpdate.cpp:149-151: `ShockMaxYaw/Pitch/Roll` parse as
/// positive-nonzero reals with ctor defaults 0.05/0.025/0.025
/// (PhysicsUpdate.cpp:27-29,93-95). Witness: authored values land on the
/// template; absent tokens keep the retail defaults.
#[test]
fn shock_max_rotation_scales_parse_from_physics_behavior_ini() {
    use std::sync::Arc;
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let source = r#"
Object ShockMaxProbe
  KindOf = VEHICLE SELECTABLE
  Body = ActiveBody BodyTag
  MaxHealth = 100
  InitialHealth = 100
  Behavior = PhysicsBehavior ModuleTag_Physics
    Mass = 5
    ShockMaxYaw = 0.4
    ShockMaxPitch = 0.2
    ShockMaxRoll = 0.1
  End
End
Object ShockMaxDefaultProbe
  KindOf = VEHICLE SELECTABLE
  Body = ActiveBody BodyTag
  MaxHealth = 100
  InitialHealth = 100
  Behavior = PhysicsBehavior ModuleTag_Physics
    Mass = 5
  End
End
"#;
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(source, "shock_max_probe.ini")
            .expect("parse probe");
        let authored = GameLogic::build_template_from_object_definition(
            "ShockMaxProbe",
            parser.get_definition("ShockMaxProbe").expect("authored"),
            None,
        );
        assert_eq!(authored.physics.shock_max_yaw, 0.4, "ShockMaxYaw must parse");
        assert_eq!(authored.physics.shock_max_pitch, 0.2, "ShockMaxPitch must parse");
        assert_eq!(authored.physics.shock_max_roll, 0.1, "ShockMaxRoll must parse");
        let defaults = GameLogic::build_template_from_object_definition(
            "ShockMaxDefaultProbe",
            parser.get_definition("ShockMaxDefaultProbe").expect("default"),
            None,
        );
        // C++ ctor defaults (PhysicsUpdate.cpp:93-95).
        assert_eq!(defaults.physics.shock_max_yaw, 0.05);
        assert_eq!(defaults.physics.shock_max_pitch, 0.025);
        assert_eq!(defaults.physics.shock_max_roll, 0.025);
    });
}

/// C++ PhysicsUpdate.cpp:366-372: `applyRandomRotation` scales each
/// `GameLogicRandomValue(-1,1)` draw by the authored module data
/// m_shockMaxYaw/Pitch/Roll. Witness: the exact rate increments equal
/// authored scale × the deterministic draw, and an authored override tumbles
/// proportionally harder than the retail default for the same draw sequence.
#[test]
fn shock_random_rotation_scales_by_authored_max_rates() {
    // C++ PhysicsUpdate.cpp:365-372: draws are the integer range -1..=1 from
    // the shared logic stream. Fix every draw to +1 on a scoped session
    // stream so the exact increments are the authored scales themselves.
    let stream = game_engine::common::random_value::SessionRandom::default();
    stream.fix_int(-1, 1, 1);
    game_engine::common::random_value::with_session_random(&stream, || {
        let yaw_draw = 1.0f32;
        let pitch_draw = 1.0f32;
        let roll_draw = 1.0f32;

        let mut stock_t = ThingTemplate::new("ShockStock");
        stock_t.add_kind_of(KindOf::Vehicle);
        let mut stock = Object::new(stock_t, ObjectId(9301), Team::USA);
        stock.motion.physics_motion.stick_to_ground = false;
        stock.motion.shock.yaw_rate = 0.0;
        stock.motion.shock.pitch_rate = 0.0;
        stock.motion.shock.roll_rate = 0.0;
        stock.apply_shock_random_rotation();
        assert!(
            (stock.motion.shock.yaw_rate - 0.05 * yaw_draw).abs() < 1e-6,
            "default yaw increment must equal 0.05 * draw; got {}",
            stock.motion.shock.yaw_rate
        );
        assert!(
            (stock.motion.shock.pitch_rate - 0.025 * pitch_draw).abs() < 1e-6,
            "default pitch increment must equal 0.025 * draw"
        );
        assert!(
            (stock.motion.shock.roll_rate - 0.025 * roll_draw).abs() < 1e-6,
            "default roll increment must equal 0.025 * draw"
        );

        let mut wide_t = ThingTemplate::new("ShockWide");
        wide_t.add_kind_of(KindOf::Vehicle);
        wide_t.physics.shock_max_yaw = 0.4;
        wide_t.physics.shock_max_pitch = 0.2;
        wide_t.physics.shock_max_roll = 0.1;
        let mut wide = Object::new(wide_t, ObjectId(9302), Team::USA);
        wide.motion.physics_motion.stick_to_ground = false;
        wide.motion.shock.yaw_rate = 0.0;
        wide.motion.shock.pitch_rate = 0.0;
        wide.motion.shock.roll_rate = 0.0;
        // Construct-time copy witness: template values land on the object.
        assert_eq!(wide.motion.shock.max_yaw, 0.4);
        assert_eq!(wide.motion.shock.max_pitch, 0.2);
        assert_eq!(wide.motion.shock.max_roll, 0.1);
        wide.apply_shock_random_rotation();
        assert!(
            (wide.motion.shock.yaw_rate - 0.4 * yaw_draw).abs() < 1e-6,
            "authored yaw increment must equal ShockMaxYaw * draw; got {}",
            wide.motion.shock.yaw_rate
        );
        assert!(
            (wide.motion.shock.pitch_rate - 0.2 * pitch_draw).abs() < 1e-6,
            "authored pitch increment must equal ShockMaxPitch * draw"
        );
        assert!(
            (wide.motion.shock.roll_rate - 0.1 * roll_draw).abs() < 1e-6,
            "authored roll increment must equal ShockMaxRoll * draw"
        );
        // Same draw sequence, authored override tumbles exactly 8x/8x/4x harder.
        assert!(
            (wide.motion.shock.yaw_rate - 8.0 * stock.motion.shock.yaw_rate).abs() < 1e-5,
            "0.4/0.05 = 8x yaw ratio for identical draws"
        );
    });
}
