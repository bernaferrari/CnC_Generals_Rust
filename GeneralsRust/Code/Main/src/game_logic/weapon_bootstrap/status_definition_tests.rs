//! Real parsed catalog rules, not name-seeded status inference.
//! CPP Weapon.cpp161,303,1259,1383: default NONE remains NONE in DamageInfo.
use super::*;
use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};

fn parsed_rule(name: &str, status: &str, expected: generals_sim::object::ObjectStatusTypes) {
    let ini = format!(
        "Weapon {name}\n  PrimaryDamage = 200\n  PrimaryDamageRadius = 0\n  AttackRange = 200\n  DamageType = STATUS\n{status}  WeaponSpeed = 999999\n  DelayBetweenShots = 200\n  ClipSize = 0\n  PreAttackDelay = 0\n  AntiGround = Yes\n  ProjectileObject = NONE\n  FireSound = AvengerPaintWeaponLoop\n  FireSoundLoopTime = 200\nEnd\n"
    );
    assert_eq!(
        crate::assets::ini_template_loader::register_weapons_from_ini_text(&ini),
        1
    );
    gamelogic::weapon::with_weapon_store(|store| {
        let rule = store.find_weapon_template(name).expect("real parsed rule");
        let actual: generals_sim::object::ObjectStatusTypes = rule.damage_status_type.into();
        assert_eq!(
            actual, expected,
            "verify author admission before regression assertion"
        );
        assert_eq!(rule.damage_type, generals_sim::damage::DamageType::Status);
    })
    .unwrap();
    // This small actual catalog is intentionally complete. No disk loading or
    // golden seed can replace these admitted unique-name definitions.
    gamelogic::weapon::with_weapon_store_mut(|store| store.mark_host_bootstrap_complete()).unwrap();
}
#[test]
fn authored_damage_types_drive_estimate_and_attack_voice_not_weapon_names() {
    isolated(
        "status_definition_tests::authored_damage_types_drive_estimate_and_attack_voice_not_weapon_names",
        || {
            let _restore = RestoreStore::install();
            let ini = "\
Weapon SilentMarksman
  PrimaryDamage = 10
  DamageType = SNIPER
End
Weapon SniperNamedPilot
  PrimaryDamage = 10
  DamageType = KILL_PILOT
End
Weapon UnrelatedName
  PrimaryDamage = 10
  DamageType = KILL_PILOT
End
Weapon KillPilotNamedRifle
  PrimaryDamage = 10
  DamageType = SNIPER
End
";
            assert_eq!(crate::assets::ini_template_loader::register_weapons_from_ini_text(ini), 4);
            gamelogic::weapon::with_weapon_store_mut(|store| store.mark_host_bootstrap_complete()).unwrap();
            let voice = |name: &str| {
                use crate::game_logic::audio_dispatch_impl::{AttackVoiceWeapon, specialty_attack_voice_upgrade};
                crate::game_logic::armor::host_damage_type_for_weapon_name(name).and_then(|damage| {
                    specialty_attack_voice_upgrade(
                        &AttackVoiceWeapon {
                            name: name.to_owned(),
                            damage,
                            slot: generals_sim::weapon::WeaponSlotType::Primary,
                        },
                        false,
                        true,
                        false,
                    )
                })
            };
            let victim = HostEstimateVictim {
                kind_structure: true, kind_shrubbery: false, kind_mine: false,
                kind_booby_trap: false, kind_demo_trap: false, under_construction: false,
                contain_count: Some(0), garrisonable: true, immune_to_clear_building: false,
                airborne_target: false, armor_coeff: 1.0,
            };
            for name in ["SilentMarksman", "KillPilotNamedRifle"] {
                let weapon = host_estimate_weapon_from_name(name);
                assert_eq!(estimate_weapon_template_damage(&weapon, Some(&victim)), 0.0);
                assert_eq!(voice(name), None);
            }
            for name in ["SniperNamedPilot", "UnrelatedName"] {
                let weapon = host_estimate_weapon_from_name(name);
                assert_eq!(estimate_weapon_template_damage(&weapon, Some(&victim)), 10.0);
                assert_eq!(
                    voice(name),
                    Some((crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::SnipePilot, true))
                );
            }
            assert_eq!(crate::game_logic::armor::host_damage_type_for_weapon_name("MissingSniperPilot"), None);
            assert_eq!(estimate_weapon_template_damage(&host_estimate_weapon_from_name("MissingSniperPilot"), Some(&victim)), 0.0);
            assert_eq!(voice("MissingSniperPilot"), None);
        },
    );
}

#[test]
fn authored_status_default_none_overrides_avenger_name_fallback() {
    isolated(
        "status_definition_tests::authored_status_default_none_overrides_avenger_name_fallback",
        || {
            let _restore = RestoreStore::install();
            const NAME: &str = "AuthoredAvengerTargetDefaultNone";
            parsed_rule(NAME, "", generals_sim::object::ObjectStatusTypes::None);
            assert!(
                host_weapon_is_status_damage(NAME),
                "witness actually exercises legacy name fallback"
            );
            assert_eq!(
                host_damage_status_type_for_weapon_name(NAME),
                None,
                "CPP default NONE is authored information, not a missing definition"
            );
        },
    );
}

#[test]
fn authored_status_explicit_none_overrides_designator_name_fallback() {
    isolated(
        "status_definition_tests::authored_status_explicit_none_overrides_designator_name_fallback",
        || {
            let _restore = RestoreStore::install();
            const NAME: &str = "AuthoredTargetDesignatorExplicitNone";
            parsed_rule(
                NAME,
                "  DamageStatusType = NONE\n",
                generals_sim::object::ObjectStatusTypes::None,
            );
            assert!(host_weapon_is_status_damage(NAME));
            assert_eq!(
                host_damage_status_type_for_weapon_name(NAME),
                None,
                "explicit NONE must not manufacture FAERIE_FIRE"
            );
        },
    );
}

#[test]
fn authored_faerie_fire_without_seed_name_is_retained() {
    isolated(
        "status_definition_tests::authored_faerie_fire_without_seed_name_is_retained",
        || {
            let _restore = RestoreStore::install();
            const NAME: &str = "AuthoredPaintRule";
            parsed_rule(
                NAME,
                "  DamageStatusType = FAERIE_FIRE\n",
                generals_sim::object::ObjectStatusTypes::FaerieFire,
            );
            assert!(
                !host_weapon_is_status_damage(NAME),
                "authored rule cannot rely on seed recognition"
            );
            assert_eq!(
                host_damage_status_type_for_weapon_name(NAME),
                Some("FAERIE_FIRE")
            );
        },
    );
}

#[test]
fn avenger_fallback_seed_contains_retail_faerie_fire_metadata() {
    isolated(
        "status_definition_tests::avenger_fallback_seed_contains_retail_faerie_fire_metadata",
        || {
            let _restore = RestoreStore::install();
            assert!(crate::game_logic::weapon_bootstrap::store::seed_known_host_weapons() > 0);
            gamelogic::weapon::with_weapon_store(|store| {
            let rule = store.find_weapon_template(AVENGER_TARGET_DESIGNATOR).expect("actual seed rule");
            let status: generals_sim::object::ObjectStatusTypes = rule.damage_status_type.into();
            assert_eq!(rule.damage_type, generals_sim::damage::DamageType::Status);
            assert_eq!(rule.primary_damage, 200.0,
                "ActiveBody DAMAGE_STATUS scalar is authored duration milliseconds, not zero HP damage");
            assert_eq!(status, generals_sim::object::ObjectStatusTypes::FaerieFire,
                "retail Avenger seed must encode its known status instead of relying on helper inference");
        }).unwrap();
        },
    );
}

fn accepted_status_hit(name: &str, status: &str, expected: bool) {
    let _restore = RestoreStore::install();
    parsed_rule(
        name,
        status,
        if expected {
            generals_sim::object::ObjectStatusTypes::FaerieFire
        } else {
            generals_sim::object::ObjectStatusTypes::None
        },
    );
    let rule = gamelogic::weapon::with_weapon_store(|store| {
        store.find_weapon_template(name).cloned().expect("parsed weapon")
    }).unwrap();
    let mut world = GameLogic::new();
    world.admit_receiving_weapon_snapshot(vec![(name.to_owned(), rule.shared_definition().as_ref().clone())]).unwrap();
    let mut shooter = ThingTemplate::new("AuthoredStatusShooter");
    shooter
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0)
        .set_primary_weapon_name(name);
    let mut victim = ThingTemplate::new("AuthoredStatusVictim");
    victim
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    world.definitions.templates.insert(shooter.name.clone(), shooter);
    world.definitions.templates.insert(victim.name.clone(), victim);
    let source = world
        .create_object("AuthoredStatusShooter", Team::USA, Vec3::ZERO)
        .unwrap();
    let target = world
        .create_object("AuthoredStatusVictim", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    world.set_current_frame(100);
    let source_obj = world.objects.get_mut(&source).unwrap();
    assert_eq!(source_obj.weapon_name_for_slot(0), Some(name));
    assert_eq!(source_obj.armament.weapon.as_ref().unwrap().damage, 200.0);
    let before_fire = source_obj.armament.weapon.as_ref().unwrap().last_fire_time;
    source_obj.attack_target(
        target,
        world.timing.frame,
        &mut world.events.attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert_eq!(
        source_obj.targeting.target,
        Some(target),
        "public attack order accepted"
    );
    let _ = world.update_combat(&[source], 1.0 / 30.0);
    assert!(
        world.objects[&source]
            .armament.weapon
            .as_ref()
            .unwrap()
            .last_fire_time
            > before_fire,
        "real combat pass must commit a shot before checking status"
    );
    assert_eq!(
        world.objects[&target].active_body_ledger.health.current, 100.0,
        "STATUS changes no HP"
    );
    assert_eq!(
        world.objects[&target].is_faerie_fire(),
        expected,
        "live accepted hit must use the parsed definition's exact status"
    );
}

#[test]
fn live_authored_default_none_does_not_paint_from_weapon_name() {
    isolated(
        "status_definition_tests::live_authored_default_none_does_not_paint_from_weapon_name",
        || {
            accepted_status_hit("LiveAuthoredAvengerTargetNone", "", false);
        },
    );
}

#[test]
fn live_authored_faerie_fire_control_paints_without_seed_name() {
    isolated(
        "status_definition_tests::live_authored_faerie_fire_control_paints_without_seed_name",
        || {
            accepted_status_hit(
                "LiveAuthoredPaintRule",
                "  DamageStatusType = FAERIE_FIRE\n",
                true,
            );
        },
    );
}
// Every witness creates an Avenger-named shooter from the receiving world's
// authored weapon and commits a real shot, without a chassis-name override.
fn accepted_actual_avenger_status_hit(name: &str, expected_paint: bool) {
    use crate::game_logic::host_avenger::{AVENGER_FAERIE_FIRE_DURATION_FRAMES, AVENGER_PAINT_AUDIO};
    let rule = gamelogic::weapon::with_weapon_store(|store| {
        store.find_weapon_template(name).cloned().expect("parsed weapon")
    }).unwrap();
    let mut world = GameLogic::new();
    world.admit_receiving_weapon_snapshot(vec![(name.to_owned(), rule.shared_definition().as_ref().clone())]).unwrap();
    let mut shooter = ThingTemplate::new("AmericaTankAvenger");
    shooter
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0)
        .set_primary_weapon_name(name);
    let mut victim = ThingTemplate::new("AvengerAuthoredStatusVictim");
    victim
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    world.definitions.templates.insert(shooter.name.clone(), shooter);
    world.definitions.templates.insert(victim.name.clone(), victim);
    let source = world
        .create_object("AmericaTankAvenger", Team::USA, Vec3::ZERO)
        .expect("normal factory admits actual Avenger source name");
    let target = world
        .create_object(
            "AvengerAuthoredStatusVictim",
            Team::GLA,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .unwrap();
    world.set_current_frame(100);
    let source_obj = world.objects.get_mut(&source).unwrap();
    assert_eq!(source_obj.weapon_name_for_slot(0), Some(name));
    assert_eq!(source_obj.armament.weapon.as_ref().unwrap().damage, 200.0);
    let before_fire = source_obj.armament.weapon.as_ref().unwrap().last_fire_time;
    source_obj.attack_target(
        target,
        world.timing.frame,
        &mut world.events.attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert_eq!(source_obj.targeting.target, Some(target));
    let _ = world.update_combat(&[source], 1.0 / 30.0);
    assert!(
        world.objects[&source]
            .armament.weapon
            .as_ref()
            .unwrap()
            .last_fire_time
            > before_fire,
        "actual default combat must commit the primary shot before assertions"
    );
    assert_eq!(
        world.objects[&target].active_body_ledger.health.current, 100.0,
        "STATUS changes no HP"
    );
    assert_eq!(
        world.objects[&target].is_faerie_fire(),
        expected_paint,
        "Avenger class cannot override the authored DamageStatusType"
    );
    let sounds = &world.weapons.combat_system.fire_sound_loop_events;
    assert!(sounds.pending().iter().chain(sounds.completed().iter())
        .any(|event| event.unit == source && event.start && event.sound == AVENGER_PAINT_AUDIO),
        "the authored FireSound must start on the committed shot regardless of hit status");
    assert_eq!(
        world.objects[&target].condition.damage.faerie_fire_until_frame,
        if expected_paint {
            100 + AVENGER_FAERIE_FIRE_DURATION_FRAMES
        } else {
            0
        },
        "retain existing special FAERIE_FIRE timing without claiming generic duration parity"
    );
}

#[test]
fn actual_avenger_primary_authored_default_none_does_not_paint() {
    isolated(
        "status_definition_tests::actual_avenger_primary_authored_default_none_does_not_paint",
        || {
            let _restore = RestoreStore::install();
            const NAME: &str = "ActualAvengerPrimaryAuthoredNone";
            parsed_rule(NAME, "", generals_sim::object::ObjectStatusTypes::None);
            accepted_actual_avenger_status_hit(NAME, false);
        },
    );
}

#[test]
fn actual_avenger_primary_authored_other_status_does_not_manufacture_paint() {
    isolated(
        "status_definition_tests::actual_avenger_primary_authored_other_status_does_not_manufacture_paint",
        || {
            let _restore = RestoreStore::install();
            const NAME: &str = "ActualAvengerPrimaryAuthoredOtherStatus";
            parsed_rule(
                NAME,
                "  DamageStatusType = NO_ATTACK\n",
                generals_sim::object::ObjectStatusTypes::NoAttack,
            );
            // Full NO_ATTACK timer support is independent; this rejects false FAERIE_FIRE.
            accepted_actual_avenger_status_hit(NAME, false);
        },
    );
}

#[test]
fn actual_avenger_primary_authored_faerie_retains_paint_audio_and_timing() {
    isolated(
        "status_definition_tests::actual_avenger_primary_authored_faerie_retains_paint_audio_and_timing",
        || {
            let _restore = RestoreStore::install();
            const NAME: &str = "ActualAvengerPrimaryAuthoredFaerie";
            parsed_rule(
                NAME,
                "  DamageStatusType = FAERIE_FIRE\n",
                generals_sim::object::ObjectStatusTypes::FaerieFire,
            );
            accepted_actual_avenger_status_hit(NAME, true);
        },
    );
}

#[test]
fn actual_avenger_primary_retail_name_faerie_retains_paint_audio_and_timing() {
    isolated(
        "status_definition_tests::actual_avenger_primary_retail_name_faerie_retains_paint_audio_and_timing",
        || {
            let _restore = RestoreStore::install();
            // Actual retail name and duration metadata. Raw fallback seed enum
            // metadata and its positive duration estimate are verified above;
            // this parsed-definition path must retain the same status semantics.
            parsed_rule(
                AVENGER_TARGET_DESIGNATOR,
                "  DamageStatusType = FAERIE_FIRE\n",
                generals_sim::object::ObjectStatusTypes::FaerieFire,
            );
            accepted_actual_avenger_status_hit(AVENGER_TARGET_DESIGNATOR, true);
        },
    );
}

#[test]
fn avenger_air_laser_fallback_metadata_admits_aircraft_not_infantry() {
    isolated(
        "status_definition_tests::avenger_air_laser_fallback_metadata_admits_aircraft_not_infantry",
        || {
            use crate::game_logic::{Object, ObjectId};
            let _restore = RestoreStore::install();
            assert!(crate::game_logic::weapon_bootstrap::store::seed_known_host_weapons() > 0);
            gamelogic::weapon::with_weapon_store_mut(|store| store.mark_host_bootstrap_complete())
                .unwrap();
            for name in [
                AVENGER_AIR_LASER,
                crate::game_logic::host_avenger::AVENGER_AIR_LASER_TWO,
            ] {
                gamelogic::weapon::with_weapon_store(|store| {
                    let rule = store
                        .find_weapon_template(name)
                        .expect("actual Avenger fallback rule");
                    // Weapon.ini exact One/Two rules; the laser name is visual,
                    // not permission to use LASER damage or LASERED death.
                    assert_eq!(rule.primary_damage, 10.0);
                    assert_eq!(rule.damage_type, generals_sim::damage::DamageType::SmallArms);
                    assert_eq!(rule.death_type, generals_sim::damage::DeathType::Normal);
                    assert_eq!(rule.get_anti_mask(), WeaponAntiMask::AIRBORNE_VEHICLE);
                })
                .unwrap();
                let mut shooter_template = ThingTemplate::new("FallbackAirLaserShooter");
                shooter_template
                    .add_kind_of(KindOf::Vehicle)
                    .set_primary_weapon_name(name);
                // Object::new owns runtime state; the factory separately binds
                // the actual definition-selected weapon onto that state.
                let weapon = shooter_template
                    .resolve_primary_weapon(0)
                    .expect("actual seeded weapon binding");
                let mut shooter = Object::new(shooter_template, ObjectId(801), Team::USA);
                shooter.armament.weapon = Some(weapon);
                let mut aircraft_template = ThingTemplate::new("FallbackAirLaserAircraft");
                aircraft_template
                    .add_kind_of(KindOf::Aircraft)
                    .add_kind_of(KindOf::Vehicle);
                let mut aircraft = Object::new(aircraft_template, ObjectId(802), Team::China);
                aircraft.status.airborne_target = true;
                aircraft.set_position(Vec3::new(80.0, 0.0, 0.0));
                assert_eq!(
                    shooter.select_combat_weapon_slot(&aircraft, 10.0),
                    Some(0),
                    "WeaponSet chooses positive SMALL_ARMS damage after AirplaneArmor, unlike immune LASER"
                );
                let mut infantry_template = ThingTemplate::new("FallbackAirLaserInfantry");
                infantry_template.add_kind_of(KindOf::Infantry);
                let mut infantry = Object::new(infantry_template, ObjectId(803), Team::China);
                infantry.status.airborne_target = true;
                infantry.set_position(Vec3::new(80.0, 0.0, 0.0));
                assert_eq!(
                    shooter.select_combat_weapon_slot(&infantry, 10.0),
                    None,
                    "authored AntiAirborneInfantry=No must remain an admission gate"
                );
                aircraft.status.airborne_target = false;
                assert_eq!(
                    shooter.select_combat_weapon_slot(&aircraft, 10.0),
                    None,
                    "authored AntiGround=No must remain an admission gate"
                );
            }
            assert_eq!(
                crate::game_logic::weapon_bootstrap::store::seed_damage_type_for(
                    "AvengerPointDefenseLaserOne",
                    999999.0
                ),
                generals_sim::damage::DamageType::Laser,
                "the independent point-defense weapon retains LASER damage"
            );
        },
    );
}

#[test]
fn missile_defender_fallback_types_admit_temporary_locked_guided_vehicle_attack() {
    isolated(
        "status_definition_tests::missile_defender_fallback_types_admit_temporary_locked_guided_vehicle_attack",
        || {
            use crate::game_logic::{
                AbleToAttackType, CanAttackResult, Object, ObjectId, WeaponLockType,
            };
            let _restore = RestoreStore::install();
            assert!(crate::game_logic::weapon_bootstrap::store::seed_known_host_weapons() > 0);
            gamelogic::weapon::with_weapon_store_mut(|store| store.mark_host_bootstrap_complete())
                .unwrap();
            gamelogic::weapon::with_weapon_store(|store| {
                let primary = store
                    .find_weapon_template(MISSILE_DEFENDER_MISSILE_WEAPON)
                    .unwrap();
                let guided = store
                    .find_weapon_template(MISSILE_DEFENDER_LASER_GUIDED_WEAPON)
                    .unwrap();
                assert_eq!(
                    primary.damage_type,
                    generals_sim::damage::DamageType::InfantryMissile
                );
                assert_eq!(primary.death_type, generals_sim::damage::DeathType::Normal);
                assert_eq!(
                    guided.damage_type,
                    generals_sim::damage::DamageType::ArmorPiercing
                );
                assert_eq!(guided.death_type, generals_sim::damage::DeathType::Normal);
                assert_eq!(guided.primary_damage, 40.0);
            })
            .unwrap();
            let mut source_template = ThingTemplate::new("FallbackGuidedShooter");
            source_template
                .add_kind_of(KindOf::Infantry)
                .set_secondary_weapon_name(MISSILE_DEFENDER_LASER_GUIDED_WEAPON);
            let secondary = source_template
                .resolve_secondary_weapon(0)
                .expect("actual fallback binding");
            let mut source = Object::new(source_template, ObjectId(811), Team::USA);
            source.armament.secondary_weapon = Some(Box::new(secondary));
            source.set_weapon_lock(1, WeaponLockType::LockedTemporarily);
            let mut target_template = ThingTemplate::new("FallbackGuidedVehicle");
            target_template
                .add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Attackable);
            let mut target = Object::new(target_template, ObjectId(812), Team::GLA);
            target.set_position(Vec3::new(180.0, 0.0, 0.0));
            let mut world = GameLogic::new();
            world.objects.insert(source.id, source);
            world.objects.insert(target.id, target);
            assert_eq!(
                world.get_able_to_attack_specific_object(
                    ObjectId(811),
                    ObjectId(812),
                    AbleToAttackType::NewTarget,
                    false
                ),
                CanAttackResult::Possible,
                "CPP special ability's locked guided missile must pass armor-adjusted NewTarget admission"
            );
        },
    );
}

#[test]
fn missile_defender_seed_does_not_replace_parsed_guided_damage_type() {
    isolated(
        "status_definition_tests::missile_defender_seed_does_not_replace_parsed_guided_damage_type",
        || {
            let _restore = RestoreStore::install();
            // An effective parsed override is authoritative even for an exact
            // retail name; fallback metadata must not overwrite that rule.
            parsed_rule(
                MISSILE_DEFENDER_LASER_GUIDED_WEAPON,
                "",
                generals_sim::object::ObjectStatusTypes::None,
            );
            let _ = crate::game_logic::weapon_bootstrap::store::seed_known_host_weapons();
            gamelogic::weapon::with_weapon_store(|store| {
                let rule = store
                    .find_weapon_template(MISSILE_DEFENDER_LASER_GUIDED_WEAPON)
                    .unwrap();
                assert_eq!(rule.damage_type, generals_sim::damage::DamageType::Status);
                assert_eq!(rule.primary_damage, 200.0);
                let status: generals_sim::object::ObjectStatusTypes = rule.damage_status_type.into();
                assert_eq!(status, generals_sim::object::ObjectStatusTypes::None);
            })
            .unwrap();
        },
    );
}
