use super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::{KindOf, Team, ThingTemplate};

fn vehicle(name: &str, id: u32, hp: f32) -> Object {
    let mut tmpl = ThingTemplate::new(name);
    tmpl.set_health(hp);
    tmpl.add_kind_of(KindOf::Vehicle);
    tmpl.add_kind_of(KindOf::Attackable);
    let mut o = Object::new(tmpl, ObjectId(id), Team::USA);
    o.active_body_ledger.health.current = hp;
    o.active_body_ledger.health.maximum = hp;
    o
}

#[test]
fn subdual_missile_is_not_hp_unresistable() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ IsSubdualDamage (Damage.h:95-107) + ActiveBody.cpp:471-488.
    // Pre-fix: map_store collapsed SUBDUAL_MISSILE → Unresistable HP.
    let mut tank = vehicle("SubdualTank", 11, 200.0);
    assert!(!tank.take_damage_from_typed(
        80.0,
        None,
        DamageType::SubdualMissile,
        0,
        &mut health_events
    ));
    assert!(
        (tank.active_body_ledger.health.current - 200.0).abs() < 1e-3,
        "SUBDUAL_MISSILE must not deal HP, got {}",
        tank.active_body_ledger.health.current
    );
    // TankArmor SUBDUAL_MISSILE residual is 0% — still not Unresistable HP.
    assert!((tank.active_body_ledger.subdual_damage).abs() < 1e-3);

    // CPP ActiveBody defaults SubdualDamageCap to zero and is immune.
    // Armor's coefficient alone cannot make an unauthored body subduable.
    let mut immune = Object::new(ThingTemplate::new("BareImmune"), ObjectId(13), Team::USA);
    assert_eq!(immune.active_body_ledger.subdual_damage_cap, 0.0);
    let before_hp = immune.active_body_ledger.health.current;
    assert!(!immune.take_damage_from_typed(
        40.0,
        None,
        DamageType::SubdualMissile,
        0,
        &mut health_events
    ));
    assert_eq!(immune.active_body_ledger.health.current, before_hp);
    assert_eq!(immune.active_body_ledger.subdual_damage, 0.0);

    let mut template = ThingTemplate::new("Bare");
    template.body.subdual_damage_cap = 100.0;
    let mut bare = Object::new(template, ObjectId(12), Team::USA);
    assert_eq!(bare.active_body_ledger.subdual_damage_cap, 100.0);
    bare.active_body_ledger.health.current = 100.0;
    bare.active_body_ledger.health.maximum = 100.0;
    assert!(!bare.take_damage_from_typed(
        40.0,
        None,
        DamageType::SubdualMissile,
        0,
        &mut health_events
    ));
    assert!((bare.active_body_ledger.health.current - 100.0).abs() < 1e-3);
    assert!(
        (bare.active_body_ledger.subdual_damage - 40.0).abs() < 1e-3,
        "default armor SUBDUAL_MISSILE should add subdual, got {}",
        bare.active_body_ledger.subdual_damage
    );
}

#[test]
fn subdual_vehicle_is_not_hp_unresistable() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ IsSubdualDamage (Damage.h:95-107) + ActiveBody.cpp:471-488.
    // ECMTankVehicleDisabler is SUBDUAL_VEHICLE — accumulate, never HP.
    let mut tank = vehicle("SubdualVehTank", 21, 400.0);
    tank.active_body_ledger.subdual_damage_cap = 600.0;
    assert!(!tank.take_damage_from_typed(
        24.0,
        None,
        DamageType::SubdualVehicle,
        0,
        &mut health_events
    ));
    assert!(
        (tank.active_body_ledger.health.current - 400.0).abs() < 1e-3,
        "SUBDUAL_VEHICLE must not deal HP, got {}",
        tank.active_body_ledger.health.current
    );
    assert!(
        (tank.active_body_ledger.subdual_damage - 24.0).abs() < 1e-3,
        "TankArmor SUBDUAL_VEHICLE 100% must accumulate, got {}",
        tank.active_body_ledger.subdual_damage
    );
    assert!(!tank.is_weapons_jammed());
}

#[test]
fn gattling_uses_tank_armor_ten_percent() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ Armor.ini TankArmor GATTLING 10% via ArmorTemplate::adjustDamage.
    // Pre-fix: Gattling collapsed to Bullet (25%) then armor/(armor+100).
    let mut tank = vehicle("GattlingTank", 13, 1000.0);
    tank.thing.template.body.armor = 100.0;
    let hp0 = tank.active_body_ledger.health.current;
    tank.take_damage_from_typed(100.0, None, DamageType::Gattling, 0, &mut health_events);
    let dealt = hp0 - tank.active_body_ledger.health.current;
    assert!(
        (dealt - 10.0).abs() < 0.05,
        "expected TankArmor GATTLING 10 (no armor/(armor+100)), got {dealt}"
    );
}

#[test]
fn take_damage_has_no_invented_scalar_armor_formula() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ActiveBody.cpp:351, 490-497: adjustDamage then m_damageScalar only.
    // A leftover scalar formula would halve this Explosion hit when armor=100.
    let mut tank = vehicle("ScalarArmorTank", 14, 1000.0);
    tank.thing.template.body.armor = 100.0;
    let hp0 = tank.active_body_ledger.health.current;
    tank.take_damage_from_typed(100.0, None, DamageType::Explosive, 0, &mut health_events);
    let dealt = hp0 - tank.active_body_ledger.health.current;
    assert!(
        (dealt - 100.0).abs() < 0.05,
        "TankArmor default Explosion is 100%; leftover scalar formula would deal 50, got {dealt}"
    );
}

#[test]
fn kill_pilot_splits_rider_change_bike() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ActiveBody.cpp:365-418 DAMAGE_KILLPILOT RiderChangeContain split.
    let mut moving = vehicle("CombatBike", 21, 150.0);
    moving.transit.passengers.is_combat_cycle_transport = true;
    moving.thing.template.transport.contain_module.kind =
        crate::game_logic::ContainModuleKind::RiderChange;
    moving.set_status_moving(true);
    moving.transit.occupants.push(ObjectId(99));
    assert!(moving.take_damage_from_typed(
        1.0,
        None,
        DamageType::KillPilot,
        0,
        &mut health_events
    ));
    assert!(moving.status.destroyed);
    assert!(moving.active_body_ledger.health.current <= 0.0);
    assert!(!moving.is_unmanned());

    let mut parked = vehicle("CombatBike", 22, 150.0);
    parked.transit.passengers.is_combat_cycle_transport = true;
    parked.thing.template.transport.contain_module.kind =
        crate::game_logic::ContainModuleKind::RiderChange;
    parked.set_status_moving(false);
    parked.transit.occupants.push(ObjectId(98));
    assert!(!parked.take_damage_from_typed(
        1.0,
        None,
        DamageType::KillPilot,
        0,
        &mut health_events
    ));
    assert!((parked.active_body_ledger.health.current - 150.0).abs() < 1e-3);
    assert!(!parked.is_unmanned());
    assert!(parked.transit.occupants.is_empty());
    assert!(parked.rider_change.scuttled_on_frame > 0);

    let mut tank = vehicle("Tank", 23, 200.0);
    assert!(!tank.take_damage_from_typed(
        1.0,
        None,
        DamageType::KillPilot,
        0,
        &mut health_events
    ));
    assert!((tank.active_body_ledger.health.current - 200.0).abs() < 1e-3);
    assert!(tank.is_unmanned());
    assert_eq!(tank.team, Team::Neutral);
}

#[test]
fn parked_rider_records_attack_then_armor_fx_then_snipe_without_hp_loss() {
    let mut bike = vehicle("CombatBike", 221, 150.0);
    bike.transit.passengers.is_combat_cycle_transport = true;
    bike.transit.occupants.push(ObjectId(98));
    let events = std::cell::RefCell::new(Vec::new());
    let result = bike.begin_detached_hit_with_fx(
        BodyHit::new(
            0.0,
            Some(ObjectId(42)),
            DamageType::KillPilot,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            Some(DamageType::Flame),
            17,
        ),
        &DamageHitContext::for_kill(),
        &mut Default::default(),
        None,
        |effect| {
            events.borrow_mut().push(match effect {
                BodyPlayerEffect::AttackedBy { .. } => "attacked",
                BodyPlayerEffect::NeutralVehicleSniped => "sniped",
            });
        },
        &mut |object, effect, _| {
            if let BodyStateFx::ArmorDamage {
                damage_type,
                actual_damage,
                frame,
            } = effect
            {
                assert!(object.transit.occupants.is_empty());
                assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(17));
                assert_eq!(
                    (damage_type, actual_damage, frame),
                    (DamageType::Flame, 150.0, 17)
                );
                events.borrow_mut().push("fx");
            }
        },
    );
    assert_eq!(result.actual_damage_dealt(), Some(150.0));
    assert!(!result.finish_standalone(&mut bike, None, &false));
    assert_eq!(bike.active_body_ledger.health.current, 150.0);
    assert_eq!(events.into_inner(), ["attacked", "fx", "sniped"]);
}

#[test]
fn take_damage_applies_host_hp_same_frame() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ActiveBody::internalChangeHealth (ActiveBody.cpp:1188+).
    let mut tank = vehicle("SameFrameHp", 24, 100.0);
    assert!(!tank.take_damage_from_typed(
        25.0,
        None,
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    assert!(
        (tank.active_body_ledger.health.current - 75.0).abs() < 1e-3,
        "the body must update its health in the same frame, got {}",
        tank.active_body_ledger.health.current
    );
    assert!(tank.take_damage_from_typed(
        80.0,
        None,
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    assert!(tank.active_body_ledger.health.current <= 0.0);
    assert!(tank.status.destroyed);
}

#[test]
fn supply_warehouse_and_firewall_use_immortal_body_floor() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ImmortalBody.cpp:31-37 + CivilianBuilding.ini SupplyWarehouse
    // / FireWallSegment ImmortalBody. Live host take_damage is attemptDamage.
    let mut warehouse = Object::new(
        ThingTemplate::new("SupplyWarehouse").with_body_kind(crate::game_logic::thing::BodyKind::Immortal),
        ObjectId(31),
        Team::Neutral,
    );
    warehouse.active_body_ledger.health.current = 1000.0;
    warehouse.active_body_ledger.health.maximum = 1000.0;
    assert!(warehouse.uses_immortal_body());
    assert!(!warehouse.take_damage_from_typed(
        50_000.0,
        None,
        DamageType::Explosive,
        0,
        &mut health_events
    ));
    assert!(
        (warehouse.active_body_ledger.health.current - 1.0).abs() < 1e-3,
        "SupplyWarehouse must stay at 1 HP, got {}",
        warehouse.active_body_ledger.health.current
    );
    assert!(!warehouse.status.destroyed);
    assert!(!warehouse.take_damage_from_typed(
        99.0,
        None,
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    assert!((warehouse.active_body_ledger.health.current - 1.0).abs() < 1e-3);
    assert!(!warehouse.status.destroyed);

    let mut segment = Object::new(
        ThingTemplate::new("FireWallSegment").with_body_kind(crate::game_logic::thing::BodyKind::Immortal),
        ObjectId(32),
        Team::China,
    );
    segment.active_body_ledger.health.current = 50.0;
    segment.active_body_ledger.health.maximum = 50.0;
    segment.effects.area_effect.firewall_segment = true;
    assert!(segment.uses_immortal_body());
    assert!(!segment.take_damage_from_typed(
        500.0,
        None,
        DamageType::Explosive,
        0,
        &mut health_events
    ));
    assert!((segment.active_body_ledger.health.current - 1.0).abs() < 1e-3);
    assert!(!segment.status.destroyed);

    let mut tank = vehicle("AmericaTankCrusader", 33, 400.0);
    assert!(!tank.uses_immortal_body());
    assert!(tank.take_damage_from_typed(
        400.0,
        None,
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    assert!(tank.status.destroyed);
}

fn coeff_armor(
    name: &str,
    dt: generals_sim::damage::DamageType,
    coeff: f32,
) -> std::sync::Arc<generals_sim::armor::ArmorDefinitions> {
    let mut row = generals_sim::armor::ArmorTemplate::new();
    row.set_default(1.0);
    row.set_coefficient(dt, coeff);
    let mut catalog = generals_sim::armor::ArmorDefinitions::new();
    catalog.register_template(name, row);
    let admitted = catalog.find_template(name).expect("fixture row admitted");
    assert_eq!(admitted.adjust_damage(dt, 1.0), coeff);
    std::sync::Arc::new(catalog)
}

#[test]
fn healing_applies_armor_coefficient() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ActiveBody::attemptHealing (ActiveBody.cpp:801) + Armor.cpp:43-55.
    let armor_definitions = coeff_armor(
        "HealHalfArmor",
        generals_sim::damage::DamageType::Healing,
        0.5,
    );
    let mut tmpl = ThingTemplate::new("HealHalf");
    tmpl.body.armor_definitions = Some(armor_definitions);
    tmpl.set_health(100.0);
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.body.armor_sets.push(crate::game_logic::HostArmorSet {
        conditions: 0,
        armor: Some("HealHalfArmor".into()),
        damage_fx: None,
    });
    let mut unit = Object::new(tmpl, ObjectId(41), Team::USA);
    unit.active_body_ledger.health.current = 40.0;
    unit.active_body_ledger.health.maximum = 100.0;
    assert!(!unit.take_damage_from_typed(
        20.0,
        None,
        DamageType::Healing,
        0,
        &mut health_events
    ));
    assert!(
        (unit.active_body_ledger.health.current - 50.0).abs() < 1e-3,
        "HEALING must use armor coeff 0.5 (heal 10), got {}",
        unit.active_body_ledger.health.current
    );
}

#[test]
fn microwave_is_hp_through_armor_not_subdual() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ Damage.h:63 DAMAGE_MICROWAVE; IsSubdualDamage false (Damage.h:95-107).
    // TankArmor MICROWAVE 0%; HumanArmor default 100%.
    let mut tank = vehicle("MicrowaveTank", 42, 100.0);
    assert!(!tank.take_damage_from_typed(
        40.0,
        None,
        DamageType::Microwave,
        0,
        &mut health_events
    ));
    assert!(
        (tank.active_body_ledger.health.current - 100.0).abs() < 1e-3,
        "TankArmor MICROWAVE 0% must deal 0 HP, got {}",
        tank.active_body_ledger.health.current
    );
    assert!(
        tank.active_body_ledger.subdual_damage.abs() < 1e-3,
        "MICROWAVE must not enter EMP subdual pool, got {}",
        tank.active_body_ledger.subdual_damage
    );

    let mut inf = ThingTemplate::new("Ranger");
    inf.set_health(100.0);
    inf.add_kind_of(KindOf::Infantry);
    let mut ranger = Object::new(inf, ObjectId(43), Team::USA);
    ranger.active_body_ledger.health.current = 100.0;
    ranger.active_body_ledger.health.maximum = 100.0;
    assert!(!ranger.take_damage_from_typed(
        40.0,
        None,
        DamageType::Microwave,
        0,
        &mut health_events
    ));
    assert!(
        (ranger.active_body_ledger.health.current - 60.0).abs() < 1e-3,
        "infantry MICROWAVE is armor-scaled HP, got {}",
        ranger.active_body_ledger.health.current
    );
    assert!(ranger.active_body_ledger.subdual_damage.abs() < 1e-3);

    // Leftover host EMP alias is the same store type (Microwave).
    let mut tank2 = vehicle("EmpAliasTank", 44, 100.0);
    assert!(!tank2.take_damage_from_typed(40.0, None, DamageType::EMP, 0, &mut health_events));
    assert!((tank2.active_body_ledger.health.current - 100.0).abs() < 1e-3);
    assert!(tank2.active_body_ledger.subdual_damage.abs() < 1e-3);
}

#[test]
fn status_duration_applies_armor_coefficient() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ActiveBody.cpp:351 adjustDamage; 460-464 ConvertDurationFromMsecsToFrames
    // on the armor-adjusted msec.
    let armor_definitions = coeff_armor(
        "StatusHalfArmor",
        generals_sim::damage::DamageType::Status,
        0.5,
    );
    let mut tmpl = ThingTemplate::new("StatusHalf");
    tmpl.body.armor_definitions = Some(armor_definitions);
    tmpl.set_health(100.0);
    tmpl.add_kind_of(KindOf::Vehicle);
    tmpl.body.armor_sets.push(crate::game_logic::HostArmorSet {
        conditions: 0,
        armor: Some("StatusHalfArmor".into()),
        damage_fx: None,
    });
    let mut o = Object::new(tmpl, ObjectId(45), Team::GLA);
    o.active_body_ledger.health.current = 100.0;
    o.active_body_ledger.health.maximum = 100.0;
    let frame = 37; // Explicit standalone STATUS impact frame.
                    // 2000 msec * 0.5 armor = 1000 msec → 30 frames @ 30 FPS.
                    // Avenger-shaped STATUS weapon authors FAERIE_FIRE.
    let context =
        DamageHitContext::with_status(generals_sim::object::ObjectStatusTypes::FaerieFire);
    assert!(!o.take_damage_with_context(
        2000.0,
        None,
        DamageType::Status,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        frame,
        &context,
        &mut health_events,
        None,
    ));
    assert!((o.active_body_ledger.health.current - 100.0).abs() < 1e-3);
    assert!(o.is_faerie_fire());
    assert_eq!(o.condition.damage.faerie_fire_until_frame, frame.saturating_add(30));
}

#[test]
fn faerie_fire_repaint_resets_deadline_even_when_shorter() {
    // C++ StatusDamageHelper.cpp:60-68: re-getting the same status resets
    // m_frameToHeal unconditionally; multiple painters do not stack or
    // preserve the longer deadline.
    let mut o = vehicle("FaerieRepaint", 47, 100.0);
    o.do_status_damage("FAERIE_FIRE", 100, 10);
    assert_eq!(o.condition.damage.faerie_fire_until_frame, 110);
    o.do_status_damage("FAERIE_FIRE", 5, 20);
    assert_eq!(o.condition.damage.faerie_fire_until_frame, 25);
    assert!(o.is_faerie_fire());
}

#[test]
fn non_faerie_status_applies_bit_and_expires_on_timer() {
    // C++ StatusDamageHelper.cpp:56-68: ANY authored ObjectStatusTypes bit
    // is set for the duration and cleared when the timer expires.
    let mut o = vehicle("StatusImmobile", 48, 100.0);
    o.do_status_damage("IMMOBILE", 30, 10);
    assert!(o.has_object_status_bit("IMMOBILE"));
    assert_eq!(o.condition.damage.status_damage_heal_frame, 40);
    o.tick_status_damage(39);
    assert!(o.has_object_status_bit("IMMOBILE"));
    o.tick_status_damage(40);
    assert!(!o.has_object_status_bit("IMMOBILE"));
    assert!(o.condition.damage.status_damage_tracked.is_empty());
}

#[test]
fn different_status_clears_previous_tracked_bit() {
    // C++ StatusDamageHelper.cpp:60-63: a different incoming status clears
    // the previously tracked one instead of stacking bits.
    let mut o = vehicle("StatusSwap", 49, 100.0);
    o.do_status_damage("IMMOBILE", 100, 0);
    assert!(o.has_object_status_bit("IMMOBILE"));
    o.do_status_damage("REPULSOR", 60, 10);
    assert!(!o.has_object_status_bit("IMMOBILE"));
    assert!(o.status.repulsor);
    assert_eq!(o.condition.damage.status_damage_tracked, "REPULSOR");
    o.tick_status_damage(70);
    assert!(!o.status.repulsor);
}

#[test]
fn status_none_does_not_hardcode_faerie_fire() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut o = vehicle("StatusNone", 46, 100.0);
    assert!(!o.take_damage_from_typed(2000.0, None, DamageType::Status, 0, &mut health_events));
    assert!(!o.is_faerie_fire());
    assert!((o.active_body_ledger.health.current - 100.0).abs() < 1e-3);
}

#[test]
fn radiation_field_tick_uses_armor_and_skips_airborne() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ NukeRadiationFieldWeapon DamageType RADIATION + NOT_AIRBORNE.
    let armor_definitions = coeff_armor(
        "RadTankArmor",
        generals_sim::damage::DamageType::Radiation,
        0.5,
    );
    let mut tank = vehicle("RadTank", 47, 100.0);
    tank.thing.template.body.armor_definitions = Some(armor_definitions);
    tank.thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("RadTankArmor".into()),
            damage_fx: None,
        });
    assert!(!tank.take_radiation_field_tick(20.0, None, 0, &mut health_events));
    assert!(
        (tank.active_body_ledger.health.current - 90.0).abs() < 1e-3,
        "Radiation must apply armor (50% of 20), got {}",
        tank.active_body_ledger.health.current
    );

    let mut jet = vehicle("RadJet", 48, 100.0);
    jet.thing.template.body.armor_definitions = Some(coeff_armor(
        "GroundedAircraftRadiationArmor",
        generals_sim::damage::DamageType::Radiation,
        1.0,
    ));
    jet.thing.template.body.armor_sets = vec![crate::game_logic::HostArmorSet {
        conditions: 0,
        armor: Some("GroundedAircraftRadiationArmor".into()),
        damage_fx: None,
    }];
    jet.status.airborne_target = true;
    // Weapon.cpp:1351 tests real height, not aircraft/target classification.
    assert!(!jet.take_radiation_field_tick(25.0, None, 0, &mut health_events));
    assert_eq!(
        jet.active_body_ledger.health.current, 75.0,
        "grounded aircraft flags do not prevent radiation"
    );
    jet.active_body_ledger.health.current = 100.0;
    jet.set_position(glam::Vec3::new(0.0, 100.0, 0.0));
    assert!(!jet.take_radiation_field_tick(25.0, None, 0, &mut health_events));
    assert!(
        (jet.active_body_ledger.health.current - 100.0).abs() < 1e-3,
        "NOT_AIRBORNE must skip flying victims, got {}",
        jet.active_body_ledger.health.current
    );
}

#[test]
fn damage_fx_uses_attacker_veterancy_not_victim() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_transition_damage_fx::take_dispatched_armor_damage_fx;
    game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store();
    let mut dfx = game_engine::common::ini::ini_damage_fx::DamageFX::new();
    dfx.set_major_minor_fx_at_level(
        game_engine::common::ini::ini_damage_fx::DamageType::Unresistable,
        0,
        Some("FX_RegularHit".into()),
        None,
        0.0,
    );
    dfx.set_major_minor_fx_at_level(
        game_engine::common::ini::ini_damage_fx::DamageType::Unresistable,
        3,
        Some("FX_HeroHit".into()),
        None,
        0.0,
    );
    if let Some(mut store) = game_engine::common::ini::ini_damage_fx::get_damage_fx_store_mut()
    {
        store.add_damage_fx("VetDamageFX".into(), dfx);
    }
    let _ = take_dispatched_armor_damage_fx();
    let mut attacker = vehicle("HeroGun", 82, 100.0);
    attacker.veterancy.experience.level = crate::game_logic::VeterancyLevel::Heroic;
    let context = DamageHitContext::new(Some(&attacker), None, DamageType::Unresistable);
    let mut victim = vehicle("RookieTank", 83, 200.0);
    victim.veterancy.experience.level = crate::game_logic::VeterancyLevel::Rookie;
    victim
        .thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("TankArmor".into()),
            damage_fx: Some("VetDamageFX".into()),
        });
    assert!(!victim.take_damage_with_context(
        20.0,
        Some(ObjectId(82)),
        DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        0,
        &context,
        &mut health_events,
        None,
    ));
    let dispatched = take_dispatched_armor_damage_fx();
    assert!(
        dispatched.iter().any(|n| n == "FX_HeroHit"),
        "DamageFX must use attacker (hero) list, got {dispatched:?}"
    );
    assert!(
        !dispatched.iter().any(|n| n == "FX_RegularHit"),
        "must not pick victim Regular list, got {dispatched:?}"
    );
}

#[test]
fn take_damage_dispatches_armor_damage_fx() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ActiveBody.cpp:653 doDamageFX after attemptDamage.
    use crate::game_logic::host_transition_damage_fx::take_dispatched_armor_damage_fx;
    game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store();
    let mut dfx = game_engine::common::ini::ini_damage_fx::DamageFX::new();
    dfx.set_major_minor_fx(
        game_engine::common::ini::ini_damage_fx::DamageType::Unresistable,
        Some("FX_TestHitSpark".into()),
        None,
        0.0,
    );
    if let Some(mut store) = game_engine::common::ini::ini_damage_fx::get_damage_fx_store_mut()
    {
        store.add_damage_fx("TankDamageFX".into(), dfx);
    }
    let _ = take_dispatched_armor_damage_fx();
    let mut tank = vehicle("FxTank", 61, 200.0);
    tank.thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("TankArmor".into()),
            damage_fx: Some("TankDamageFX".into()),
        });
    assert!(!tank.take_damage_from_typed(
        20.0,
        None,
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    let dispatched = take_dispatched_armor_damage_fx();
    assert!(
        dispatched
            .iter()
            .any(|n| n == "TankDamageFX" || n == "FX_TestHitSpark"),
        "armor DamageFX must dispatch, got {dispatched:?}"
    );
}

#[test]
fn take_damage_emits_template_voice_fear_to_supplied_receiver() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut template = ThingTemplate::new("FearRanger");
    template.set_health(100.0).add_kind_of(KindOf::Infantry);
    template.audio.voice_fear = Some("RangerVoiceFear".into());
    let mut ranger = Object::new(template, ObjectId(62), Team::USA);
    ranger.active_body_ledger.health.current = 40.0;
    ranger.owner_player_id = Some(1);
    ranger.set_position(glam::Vec3::new(120.0, 4.0, 80.0));
    let mut audio = Vec::new();
    // The detached Object draws its fear chance from the scoped logic stream.
    let stream = game_engine::common::random_value::SessionRandom::default();
    stream.fix_int(0, 99, 0);
    game_engine::common::random_value::with_session_random(&stream, || {
        let mut receiver = |object: &mut Object,
                            effect,
                            source: Option<
            &crate::game_logic::host_transition_damage_fx::HostDamageFxVictim,
        >| {
            match effect {
                BodyStateFx::VoiceFear(request) => audio.push(request),
                effect => Object::standalone_body_fx(object, effect, source),
            }
        };
        let application = ranger.begin_detached_hit_with_fx(
            BodyHit::new(
                20.0,
                Some(ObjectId(77)),
                DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                0,
            ),
            &DamageHitContext::default(),
            &mut health_events,
            None,
            |_| {},
            &mut receiver,
        );
        assert!(!application.finish_standalone_with_body_fx(
            &mut ranger,
            None,
            &false,
            &mut receiver
        ));
    });
    assert_eq!(ranger.active_body_ledger.health.current, 20.0);
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].event_type, "RangerVoiceFear");
    assert_eq!(audio[0].object_id, None);
    assert_eq!(audio[0].position, Some(glam::Vec3::new(120.0, 4.0, 80.0)));
    assert_eq!(audio[0].player_index, Some(1));
    assert!(ranger
        .take_pending_transition_damage_fx()
        .iter()
        .all(|event| event.audio_name.as_deref() != Some("RangerVoiceFear")));
}

#[test]
fn receiving_damage_marks_player_before_world_callbacks_without_peer_writes() {
    use crate::game_logic::{GameLogic, Player};
    fn world() -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "Victim", true));
        world.add_player(Player::new(2, Team::GLA, "Attacker", false));
        let mut template = ThingTemplate::new("AttackedByInfantry");
        template.set_health(100.0).add_kind_of(KindOf::Infantry);
        world.definitions.templates.insert(template.name.clone(), template);
        let victim = world
            .create_object_for_player("AttackedByInfantry", 1, glam::Vec3::ZERO)
            .unwrap();
        let attacker = world
            .create_object_for_player("AttackedByInfantry", 2, glam::Vec3::ZERO)
            .unwrap();
        (world, victim, attacker)
    }
    let (mut a, victim, attacker) = world();
    let (mut b, peer_victim, peer_attacker) = world();
    assert_eq!((victim, attacker), (peer_victim, peer_attacker));
    a.timing.frame = 91;
    let context =
        DamageHitContext::new(a.objects.get(&attacker), None, DamageType::Unresistable);
    let mut observed = false;
    let _ = a.apply_owned_damage_with_killer_team_and_after_fx(
        victim,
        10.0,
        Some(attacker),
        DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        &context,
        None,
        |owner, _| {
            assert!(owner.get_player(1).unwrap().get_attacked_by(2));
            assert_eq!(owner.get_player(1).unwrap().get_attacked_frame(), 91);
            observed = true;
        },
    );
    assert!(observed);
    assert!(!b.get_player(1).unwrap().get_attacked_by(2));
    // Last-damage selection retains the previous valid source when this
    // same-frame hit supplies none. The marker uses that selected source.
    a.get_player_mut(1).unwrap().attacked_by[2] = false;
    let _ = a.apply_owned_damage(
        victim,
        1.0,
        None,
        DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        &context,
    );
    assert!(a.get_player(1).unwrap().get_attacked_by(2));
    // A vanished retained source cannot mark a Player via cached metadata.
    a.get_player_mut(1).unwrap().attacked_by[2] = false;
    a.objects.remove(&attacker);
    let _ = a.apply_owned_damage(
        victim,
        1.0,
        None,
        DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        &context,
    );
    assert!(!a.get_player(1).unwrap().get_attacked_by(2));
    b.timing.frame = 7;
    let context = DamageHitContext::new(
        b.objects.get(&peer_attacker),
        None,
        DamageType::Unresistable,
    );
    let _ = b.apply_owned_damage(
        peer_victim,
        1.0,
        Some(peer_attacker),
        DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        &context,
    );
    assert_eq!(b.get_player(1).unwrap().get_attacked_frame(), 7);
    // The real hit-only production ingress must use the same receiving
    // completion, never CombatSystem's detached-map fixture executor.
    b.get_player_mut(1).unwrap().attacked_by[2] = false;
    b.timing.frame = 8;
    let weapon = crate::game_logic::Weapon {
        damage: 3.0,
        ..Default::default()
    };
    let projectile = b.weapons.combat_system.fire_projectile(
        glam::Vec3::ZERO,
        glam::Vec3::ZERO,
        &weapon,
        peer_attacker,
        Some(peer_victim),
        0.0,
    );
    let before = b.objects[&peer_victim].active_body_ledger.health.current;
    let retired = b.resolve_projectiles_hits_only();
    assert!(retired.contains(&projectile));
    assert!(b.objects[&peer_victim].active_body_ledger.health.current < before);
    assert!(b.get_player(1).unwrap().get_attacked_by(2));
    assert_eq!(b.get_player(1).unwrap().get_attacked_frame(), 8);
    assert!(b.resolve_projectiles_hits_only().is_empty());
    assert_eq!(a.get_player(1).unwrap().get_attacked_frame(), 91);
}

#[test]
fn poison_field_tick_infects_and_unresistable_does_not() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ FireWeaponUpdate DAMAGE_POISON → armor + PoisonedBehavior::onDamage.
    let mut unit = Object::new(
        ThingTemplate::new("PoisonInfantry"),
        ObjectId(31),
        Team::USA,
    );
    unit.active_body_ledger.health.current = 100.0;
    unit.active_body_ledger.health.maximum = 100.0;
    unit.condition.damage.poisoned_behavior = Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());
    assert!(!unit.take_damage_from_immediate_typed_death(
        10.0,
        None,
        DamageType::Toxin,
        crate::game_logic::host_usa_pilot::HostDeathType::PoisonedBeta,
        0,
        &mut health_events
    ));
    let p = unit
        .condition.damage.poisoned_behavior
        .as_ref()
        .expect("field tick must infect");
    assert!(p.is_active());
    assert_eq!(
        p.death_type,
        crate::game_logic::host_usa_pilot::HostDeathType::PoisonedBeta
    );
    assert!((p.poison_damage_amount - 10.0).abs() < 0.01);

    let mut bare = Object::new(ThingTemplate::new("NoPoison"), ObjectId(32), Team::USA);
    bare.active_body_ledger.health.current = 100.0;
    bare.active_body_ledger.health.maximum = 100.0;
    bare.take_damage_from_immediate(10.0, None, 0, &mut health_events);
    assert!(bare.condition.damage.poisoned_behavior.is_none());
}

#[test]
fn poison_dot_unresistable_does_not_reinfect() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ PoisonedBehavior::update retakes UNRESISTABLE with POISON FX override.
    let mut unit = Object::new(ThingTemplate::new("DotInfantry"), ObjectId(33), Team::USA);
    unit.active_body_ledger.health.current = 100.0;
    unit.active_body_ledger.health.maximum = 100.0;
    unit.condition.damage.poisoned_behavior = Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());
    unit.take_damage_from_immediate_typed_death(
        8.0,
        None,
        DamageType::Toxin,
        crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
        0,
        &mut health_events,
    );
    let amount = unit
        .condition.damage.poisoned_behavior
        .as_ref()
        .unwrap()
        .poison_damage_amount;
    unit.take_detached_hit(
        super::BodyHit::new(
            8.0,
            None,
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
            Some(DamageType::Toxin),
            0,
        ),
        &mut health_events,
    );
    let p = unit.condition.damage.poisoned_behavior.as_ref().unwrap();
    assert!(p.is_active());
    assert!(
        (p.poison_damage_amount - amount).abs() < 0.01,
        "Unresistable DoT must not refresh poison amount"
    );
}

#[test]
fn dead_keeps_poison_tint_after_duration_elapses() {
    // C++ PoisonedBehavior.cpp:110-117 — stopPoisonedEffects only when
    // duration elapsed AND !isEffectivelyDead(); corpses keep the tint.
    let mut unit = Object::new(ThingTemplate::new("DeadTint"), ObjectId(34), Team::USA);
    unit.condition.damage.poisoned_behavior =
        Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());
    unit.condition.damage.poisoned_behavior
        .as_mut()
        .unwrap()
        .start_poisoned_effects(
            10,
            5.0,
            crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
        );
    let stop = unit
        .condition.damage.poisoned_behavior
        .as_ref()
        .unwrap()
        .poison_overall_stop_frame;
    assert!(stop > 10);
    unit.status.effectively_dead = true;
    unit.active_body_ledger.health.current = 0.0;
    let _ = unit.tick_poisoned_behavior(stop);
    assert!(
        unit.is_poison_tinted(),
        "effectively-dead must keep poison tint after duration"
    );
}

#[test]
fn last_damage_skips_zero_and_retains_preferred_source_over_projectile() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut unit = vehicle("StampTank", 71, 200.0);
    let first = vehicle("PreferredAttacker", 1, 100.0);
    let mut projectile_template = ThingTemplate::new("HistoryProjectile");
    projectile_template.add_kind_of(KindOf::Projectile);
    let projectile = Object::new(projectile_template, ObjectId(2), Team::USA);
    let first_context = DamageHitContext::new(Some(&first), None, DamageType::Unresistable);
    for amount in [0.0, 10.0] {
        assert!(!unit.take_damage_with_context(
            amount,
            Some(first.id),
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            123,
            &first_context,
            &mut health_events,
            None,
        ));
        if amount == 0.0 {
            assert!(unit.condition.damage.last_damage_source.is_none());
            assert!(unit.active_body_ledger.last_damage_timestamp.is_none());
        }
    }
    assert_eq!(unit.condition.damage.last_damage_source, Some(first.id));
    assert_eq!(unit.active_body_ledger.last_damage_timestamp, Some(123));
    let projectile_context =
        DamageHitContext::new(Some(&projectile), None, DamageType::Unresistable)
            .with_last_damage_sources(Some(&projectile), Some(&first));
    assert!(!unit.take_damage_with_context(
        10.0,
        Some(projectile.id),
        DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        123,
        &projectile_context,
        &mut health_events,
        None,
    ));
    assert_eq!(
        unit.condition.damage.last_damage_source,
        Some(first.id),
        "CPP retains the preferred attacker over this same-frame projectile"
    );
    assert_eq!(unit.active_body_ledger.last_damage_timestamp, Some(123));
    assert_eq!(
        unit.active_body_ledger.health.current, 180.0,
        "history selection never drops damage"
    );
}

#[test]
fn healing_copies_last_damage_info_including_source() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut unit = vehicle("HealTank", 72, 200.0);
    unit.active_body_ledger.health.current = 50.0;
    assert!(!unit.take_damage_from_typed(
        20.0,
        Some(ObjectId(9)),
        DamageType::Healing,
        0,
        &mut health_events
    ));
    assert_eq!(unit.condition.damage.last_damage_source, Some(ObjectId(9)));
    assert!(unit.active_body_ledger.last_damage_timestamp.is_some());
    assert!(unit.active_body_ledger.last_healing_timestamp.is_some());
}

#[test]
fn inactive_body_fire_field_ignores_hp_unresistable_dies_once() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut field = Object::new(
        ThingTemplate::new("FireFieldSmall").with_body_kind(crate::game_logic::thing::BodyKind::Inactive),
        ObjectId(73),
        Team::China,
    );
    field.active_body_ledger.health.current = 50.0;
    field.active_body_ledger.health.maximum = 50.0;
    field.condition.damage.uses_inactive_body = true;
    field.status.effectively_dead = true;
    assert!(!field.take_damage_from_typed(
        20.0,
        Some(ObjectId(1)),
        DamageType::Bullet,
        0,
        &mut health_events
    ));
    assert!((field.active_body_ledger.health.current - 50.0).abs() < 1e-3);
    assert!(!field.status.destroyed);
    assert!(field.take_damage_from_typed(
        1.0,
        Some(ObjectId(1)),
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    assert!(field.status.destroyed);
    assert!(!field.take_damage_from_typed(
        1.0,
        Some(ObjectId(1)),
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
}

#[test]
fn standalone_stinger_uses_its_own_body() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_base_defense::{
        HostHiveDamageClass, hive_damage_class_for_type,
    };
    assert_eq!(
        hive_damage_class_for_type(DamageType::Bullet),
        HostHiveDamageClass::PropagateToSlaves
    );
    assert_eq!(
        hive_damage_class_for_type(DamageType::Sniper),
        HostHiveDamageClass::SwallowIfNoSlaves
    );
    let mut tmpl = ThingTemplate::new("GLAStingerSite");
    tmpl.set_health(1000.0);
    tmpl.add_kind_of(KindOf::Structure);
    let mut site = Object::new(tmpl, ObjectId(74), Team::GLA);
    site.active_body_ledger.health.current = 1000.0;
    site.active_body_ledger.health.maximum = 1000.0;
    assert!(!site.take_damage_from_typed(
        40.0,
        Some(ObjectId(5)),
        DamageType::Bullet,
        0,
        &mut health_events
    ));
    assert!(site.active_body_ledger.health.current < 1000.0, "hull takes the hit");

    // Swallow-with-no-slaves is world-owned too: see
    // hive_damage_masks_follow_receiving_body_and_source.
}

#[test]
fn health_box_uses_geometry_not_fixed_twenty() {
    let mut tmpl = ThingTemplate::new("BoxTank");
    tmpl.set_health(400.0);
    tmpl.add_kind_of(KindOf::Vehicle);
    tmpl.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        is_small: true,
        height: 10.0,
        major_radius: 13.0,
        minor_radius: 9.0,
        authored: true,
    };
    let tank = Object::new(tmpl, ObjectId(75), Team::USA);
    let (h, w) = tank.get_health_box_dimensions();
    assert!((h - 3.0).abs() < 1e-3);
    assert!(
        (w - 44.0).abs() < 1e-3,
        "width = clamp(13+9,20,150)*2 = 44, got {w}"
    );
    let pos = tank.get_health_box_position();
    assert!(
        (pos.y - 20.0).abs() < 1e-3,
        "y = 0 + height 10 + 10, got {}",
        pos.y
    );
}

#[test]
fn undead_second_life_restores_final_pristine_body_and_model_state() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_battle_bus::BATTLE_BUS_SECOND_LIFE_MAX_HEALTH;
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_DAMAGED, MC_BIT_REALLYDAMAGED, MC_BIT_RUBBLE,
    };
    use generals_sim::object::BodyDamageType;
    // C++ UndeadBody:68–85 returns from ActiveBody then fully heals the
    // second life. ActiveBody:1206–1220 recalculates body/model immediately.
    // Use full armor coefficient so first-life HP becomes 1, exercising
    // the damaged→healthy recomputation rather than an already-healthy bus.
    let armor_definitions = coeff_armor(
        "BusSecondLifeStateArmor",
        generals_sim::damage::DamageType::Explosion,
        1.0,
    );
    let mut bus = vehicle("GLAVehicleBattleBus", 96, 50.0);
    bus.thing.template.body.armor_definitions = Some(armor_definitions);
    bus.install_battle_bus_transport();
    bus.active_body_ledger.health.maximum = 50.0;
    bus.active_body_ledger.health.current = 50.0;
    bus.thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("BusSecondLifeStateArmor".into()),
            damage_fx: None,
        });
    assert_eq!(bus.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
    assert!(!bus.take_damage_from_typed(
        200.0,
        None,
        DamageType::Explosive,
        0,
        &mut health_events
    ));
    assert!(bus.armament.upgrades.armor_set_second_life);
    assert_eq!(bus.active_body_ledger.health.maximum, BATTLE_BUS_SECOND_LIFE_MAX_HEALTH);
    assert_eq!(bus.active_body_ledger.health.current, BATTLE_BUS_SECOND_LIFE_MAX_HEALTH);
    assert_eq!(bus.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
    let body_bits =
        (1u128 << MC_BIT_DAMAGED) | (1u128 << MC_BIT_REALLYDAMAGED) | (1u128 << MC_BIT_RUBBLE);
    assert_eq!(bus.model_condition_bits & body_bits, 0);
    assert!(!bus.status.destroyed);
    assert!(!bus.status.effectively_dead);
    assert!(!bus.status.death.started);
}

#[test]
fn battle_bus_start_undeath_fx_precedes_ai_idle_and_throw() {
    // C++ BattleBusSlowDeathBehavior.cpp:128-150: doFXObj(m_fxStartUndeath)
    // runs before aiIdle and before scrubVelocity2D/applyShock.
    let mut bus = vehicle("GLAVehicleBattleBus", 97, 50.0);
    bus.install_battle_bus_transport();
    bus.targeting.target = Some(ObjectId(4242));
    bus.status.attacking = true;
    bus.movement.velocity = glam::Vec3::new(3.0, 0.0, 4.0);
    let mut seen: Vec<(bool, Option<ObjectId>, bool, glam::Vec3)> = Vec::new();
    bus.start_battle_bus_second_life_with_body_fx(
        10,
        None,
        &mut |object: &mut Object, fx: BodyStateFx, _| {
            if matches!(fx, BodyStateFx::ObjectPhase { .. }) {
                seen.push((
                    true,
                    object.targeting.target,
                    object.status.attacking,
                    object.movement.velocity,
                ));
            }
        },
    );
    assert_eq!(seen.len(), 1, "StartUndeath FX fires exactly once");
    let (_, target, attacking, velocity) = seen[0];
    assert_eq!(target, Some(ObjectId(4242)), "FX must run before aiIdle");
    assert!(attacking, "FX must run before aiIdle");
    assert_eq!(
        velocity,
        glam::Vec3::new(3.0, 0.0, 4.0),
        "FX must run before physics scrub/throw"
    );
    assert!(bus.targeting.target.is_none());
    assert!(bus.armament.upgrades.armor_set_second_life);
}

#[test]
fn undead_body_intercepts_on_raw_amount_not_post_armor() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ UndeadBody.cpp:58-64 compares damageInfo->in.m_amount PRE-armor.
    // Flame 0.1 vs 50 HP: raw 200 intercepts even though 20 post-armor would not kill.
    let armor_definitions = coeff_armor(
        "BusFlameArmor",
        generals_sim::damage::DamageType::Flame,
        0.1,
    );
    let mut bus = vehicle("GLAVehicleBattleBus", 91, 50.0);
    bus.thing.template.body.armor_definitions = Some(armor_definitions);
    bus.install_battle_bus_transport();
    bus.active_body_ledger.health.maximum = 50.0;
    bus.active_body_ledger.health.current = 50.0;
    bus.thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("BusFlameArmor".into()),
            damage_fx: None,
        });
    assert!(!bus.take_damage_from_typed(200.0, None, DamageType::Flame, 0, &mut health_events));
    assert!(
        bus.armament.upgrades.armor_set_second_life,
        "raw 200 >= 50 must start second life despite 0.1 flame armor"
    );
    assert!(bus.is_alive());
}

#[test]
fn undead_body_does_not_intercept_when_raw_below_health() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // >100% coefficient: raw 40 < 50, post-armor 80 would kill — C++ does not intercept.
    let armor_definitions = coeff_armor(
        "BusVulnArmor",
        generals_sim::damage::DamageType::Explosion,
        2.0,
    );
    let mut bus = vehicle("GLAVehicleBattleBus", 92, 50.0);
    bus.thing.template.body.armor_definitions = Some(armor_definitions);
    bus.install_battle_bus_transport();
    bus.active_body_ledger.health.maximum = 50.0;
    bus.active_body_ledger.health.current = 50.0;
    bus.thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("BusVulnArmor".into()),
            damage_fx: None,
        });
    let killed =
        bus.take_damage_from_typed(40.0, None, DamageType::Explosive, 0, &mut health_events);
    assert!(
        killed,
        "raw 40 < health must not intercept; 2.0 armor should kill"
    );
    assert!(!bus.armament.upgrades.armor_set_second_life);
}

#[test]
fn highlander_clamps_raw_then_applies_armor() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ HighlanderBody.cpp:33-36: min(raw, health-1) then ActiveBody armor.
    // 999 raw → 49, * 0.25 flame = 12.25, HP 37.75. Post-armor clamp would leave 1.
    let armor_definitions = coeff_armor(
        "TreeFlameArmor",
        generals_sim::damage::DamageType::Flame,
        0.25,
    );
    let mut tree = vehicle("Tree01", 93, 50.0);
    tree.thing.template.body.armor_definitions = Some(armor_definitions);
    tree.install_highlander_body();
    tree.thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("TreeFlameArmor".into()),
            damage_fx: None,
        });
    assert!(!tree.take_damage_from_typed(
        999.0,
        None,
        DamageType::Flame,
        0,
        &mut health_events
    ));
    assert!(
        (tree.active_body_ledger.health.current - 37.75).abs() < 0.05,
        "raw clamp then 0.25 armor must leave 37.75, got {}",
        tree.active_body_ledger.health.current
    );
    assert!(!tree.status.destroyed);
}

#[test]
fn highlander_over100_coeff_can_die_from_non_unresistable() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ clamps raw only: 40 < 49 so no clamp, *2.0 = 80 kills.
    let armor_definitions = coeff_armor(
        "TreeVulnArmor",
        generals_sim::damage::DamageType::Explosion,
        2.0,
    );
    let mut tree = vehicle("Tree01", 94, 50.0);
    tree.thing.template.body.armor_definitions = Some(armor_definitions);
    tree.install_highlander_body();
    tree.thing
        .template
        .body.armor_sets
        .push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("TreeVulnArmor".into()),
            damage_fx: None,
        });
    assert!(tree.take_damage_from_typed(
        40.0,
        None,
        DamageType::Explosive,
        0,
        &mut health_events
    ));
    assert!(tree.status.destroyed);
}

#[test]
fn indestructible_bails_before_hp() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ ActiveBody.cpp:329-330: m_indestructible returns before armor/HP.
    let mut o = vehicle("ScriptProp", 95, 100.0);
    o.set_indestructible(true);
    assert!(!o.take_damage_from_typed(
        50.0,
        None,
        DamageType::Explosive,
        0,
        &mut health_events
    ));
    assert!((o.active_body_ledger.health.current - 100.0).abs() < 1e-3);
    assert!(!o.take_damage_from_typed(
        999.0,
        None,
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    assert!((o.active_body_ledger.health.current - 100.0).abs() < 1e-3);
    assert!(!o.status.destroyed);
    o.set_indestructible(false);
    assert!(!o.take_damage_from_typed(
        10.0,
        None,
        DamageType::Unresistable,
        0,
        &mut health_events
    ));
    assert!((o.active_body_ledger.health.current - 90.0).abs() < 1e-3);
}

#[test]
fn admitted_ini_body_kind_overrides_template_name() {
    use crate::game_logic::GameLogic;
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "custom-body.ini".into(),
            "Object CustomSupplyPile\n  KindOf = STRUCTURE SELECTABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\nEnd\n\
             Object SupplyWarehouse\n  KindOf = STRUCTURE SELECTABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\nEnd\n\
             Object NoBodySupplyPile\n  KindOf = STRUCTURE SELECTABLE\nEnd\n\
             Object FireFieldCustom\n  KindOf = IMMOBILE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\nEnd\n\
             Object ModCommandCenter\n  KindOf = STRUCTURE SELECTABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\nEnd\n\
             Object ModSupplyCenter\n  KindOf = STRUCTURE SELECTABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\nEnd\n".into(),
        )])
        .unwrap();

    for name in ["CustomSupplyPile", "SupplyWarehouse", "NoBodySupplyPile"] {
        let id = logic.create_object(name, Team::Neutral, glam::Vec3::ZERO).unwrap();
        let obj = logic.host_object(id).unwrap();
        assert!(!obj.uses_immortal_body(), "{name} must follow authored INI body, not name");
    }

    let id = logic.create_object("CustomSupplyPile", Team::Neutral, glam::Vec3::ZERO).unwrap();
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let died = logic
        .host_object_mut(id)
        .unwrap()
        .take_damage_from_typed(500.0, None, DamageType::Unresistable, 0, &mut health_events);
    assert!(died, "CustomSupplyPile with ActiveBody must die to lethal damage");

    let ff = logic.create_object("FireFieldCustom", Team::Neutral, glam::Vec3::ZERO).unwrap();
    assert!(!logic.host_object(ff).unwrap().is_inactive_body());

    let cc = logic.create_object("ModCommandCenter", Team::USA, glam::Vec3::ZERO).unwrap();
    assert!(!logic.host_object(cc).unwrap().is_kind_of(KindOf::CommandCenter));

    let sc = logic.create_object("ModSupplyCenter", Team::USA, glam::Vec3::ZERO).unwrap();
    assert!(!logic.host_object(sc).unwrap().is_kind_of(KindOf::SupplyCenter));
}

#[test]
fn admitted_ini_transport_exit_fields_follow_authored_data() {
    use crate::game_logic::GameLogic;
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "custom-transport.ini".into(),
            "Object CustomChinook\n  KindOf = VEHICLE SELECTABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 300\n    InitialHealth = 300\n  End\n  Behavior = TransportContain ContainTag\n    Slots = 6\n    ExitDelay = 500\n    DelayExitInAir = Yes\n    GoAggressiveOnExit = No\n    ArmedRidersUpgradeMyWeaponSet = Yes\n    PassengersAllowedToFire = Yes\n  End\nEnd\n\
             Object AmericaVehicleChinook\n  KindOf = VEHICLE SELECTABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 300\n    InitialHealth = 300\n  End\n  Behavior = TransportContain ContainTag\n    Slots = 8\n    ExitDelay = 0\n    GoAggressiveOnExit = No\n  End\nEnd\n\
             Object AmericaVehicleChinookNoContain\n  KindOf = VEHICLE SELECTABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 300\n    InitialHealth = 300\n  End\nEnd\n".into(),
        )])
        .unwrap();

    let custom = logic.create_object("CustomChinook", Team::USA, glam::Vec3::ZERO).unwrap();
    let custom_obj = logic.host_object(custom).unwrap();
    assert_eq!(custom_obj.transport_exit_delay_frames(), 15);
    assert!(custom_obj.transport_delay_exit_in_air());
    assert!(!custom_obj.transport_go_aggressive_on_exit());
    assert!(custom_obj.transit.passengers.armed_riders_upgrade_weapon_set);
    assert!(custom_obj.transit.passengers.passengers_allowed_to_fire);

    let chinook = logic.create_object("AmericaVehicleChinook", Team::USA, glam::Vec3::ZERO).unwrap();
    let chinook_obj = logic.host_object(chinook).unwrap();
    assert_eq!(chinook_obj.transport_exit_delay_frames(), 0);
    assert!(!chinook_obj.transport_delay_exit_in_air());
    assert!(!chinook_obj.transport_go_aggressive_on_exit());

    let no_contain = logic.create_object("AmericaVehicleChinookNoContain", Team::USA, glam::Vec3::ZERO).unwrap();
    let no_contain_obj = logic.host_object(no_contain).unwrap();
    assert_eq!(no_contain_obj.transport_exit_delay_frames(), 0);
    assert!(!no_contain_obj.transport_go_aggressive_on_exit());
}

#[test]
fn admitted_ini_lifetime_never_falls_back_to_template_name() {
    use crate::game_logic::GameLogic;
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "custom-lifetime.ini".into(),
            "Object CustomFirestorm\n  KindOf = IMMOBILE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\n  Behavior = LifetimeUpdate LifeTag\n    MinLifetime = 1000\n    MaxLifetime = 1000\n  End\nEnd\n\
             Object FirestormNoLifetime\n  KindOf = IMMOBILE\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\nEnd\n".into(),
        )])
        .unwrap();

    let custom = logic.create_object("CustomFirestorm", Team::Neutral, glam::Vec3::ZERO).unwrap();
    let custom_obj = logic.host_object_mut(custom).unwrap();
    assert!(custom_obj.life.native_lifecycle.is_some());
    assert!(custom_obj.life.demise.lifetime_update.is_none());

    let no_life = logic.create_object("FirestormNoLifetime", Team::Neutral, glam::Vec3::ZERO).unwrap();
    let no_life_obj = logic.host_object_mut(no_life).unwrap();
    no_life_obj.ensure_lifetime_update_with_hulk_override(0, -1);
    assert!(
        no_life_obj.life.demise.lifetime_update.is_none(),
        "admitted INI without LifetimeUpdate must not fall back to lifetime_msec_range_for_template"
    );
}
