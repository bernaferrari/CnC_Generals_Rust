//! Real Object INI projection -> ordinary Main Ranger creation.
//! CPP WeaponSet.cpp:279–320 allocates only authored getNth(slot).
//! ActiveBody.cpp:108-111 defaults InitialHealth to 0, so the body authors it.
use super::*;
use crate::game_logic::GameLogic;

fn parsed_ranger(name: &str, weapon_set: &str) -> (ThingTemplate, String) {
    let source = format!(
        "Object {name}\n  KindOf = INFANTRY SELECTABLE\n  Body = ActiveBody ModuleTag_Body\n    MaxHealth = 100\n    InitialHealth = 100\n  End\n{weapon_set}End\n"
    );
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&source, "ranger_primary_admission.ini")
        .expect("real Object INI parser");
    let definition = parser
        .get_definition(name)
        .expect("parsed Ranger definition");
    assert!(crate::game_logic::host_ranger::is_ranger_template(name));
    let template = GameLogic::build_template_from_object_definition(name, definition, None);
    assert!(template.is_kind_of(KindOf::Infantry));
    assert!(template.is_kind_of(KindOf::Attackable));
    assert_eq!(template.body.max_health, 100.0);
    (template, source)
}

/// C++ ThingFactory creates Objects only from the INI it parsed into module
/// data (ThingFactory.cpp parseObjectDefinition), so the same authored source
/// is admitted as this world's Object content before creation.
fn ordinary_create(
    template: ThingTemplate,
    source: &str,
) -> (GameLogic, crate::game_logic::ObjectId) {
    ordinary_create_with_weapons(template, source, "")
}

/// The same, with the Weapon.ini text this world's WeaponStore parsed (C++
/// TheWeaponStore is filled from Weapon.ini before any Object is created).
fn ordinary_create_with_weapons(
    template: ThingTemplate,
    source: &str,
    weapon_ini: &str,
) -> (GameLogic, crate::game_logic::ObjectId) {
    let name = template.name.clone();
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([("ranger_primary_admission.ini".to_string(), source.to_string())])
        .expect("fixture Object content admitted before NewGame");
    if !weapon_ini.is_empty() {
        let mut rules = std::collections::HashMap::new();
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut rules,
            weapon_ini,
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        );
        world
            .admit_receiving_weapon_snapshot(
                rules.into_values().map(|rule| (rule.name.clone(), rule)).collect(),
            )
            .expect("fixture Weapon content admitted before live Objects");
    }
    let id = world
        .create_object(&name, Team::USA, Vec3::ZERO)
        .expect("ordinary Main creation of actual projected definition");
    assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 100.0);
    (world, id)
}

#[test]
fn ranger_primary_admission_authored_none_stays_unarmed() {
    isolated(
        "ranger_primary_admission_tests::ranger_primary_admission_authored_none_stays_unarmed",
        || {
            let _restore = RestoreStore::install();
            let (template, source) = parsed_ranger(
                "AuthoredPrimaryNoneRanger",
                "  WeaponSet\n    Conditions = None\n    Weapon = PRIMARY None\n  End\n",
            );
            assert!(
                template.weapons.primary_weapon_explicitly_none,
                "projection retains authored None"
            );
            assert!(
                !template.weapons.primary_auto_choose_none,
                "this witness isolates PRIMARY None"
            );
            assert!(template.weapons.primary_weapon_name.is_none());
            assert!(template.weapons.primary_weapon.is_none());
            assert!(
                template.resolve_primary_weapon(0).is_none(),
                "resolution is already correctly unarmed"
            );
            let (world, id) = ordinary_create(template, &source);
            let object = world.host_object(id).unwrap();
            assert!(object.thing().template.weapons.primary_weapon_explicitly_none);
            assert!(object.thing().template.weapons.primary_weapon_name.is_none());
            assert!(object.thing().template.weapons.primary_weapon.is_none());
            assert!(object.armament.secondary_weapon.is_none());
            assert!(object.armament.tertiary_weapon.is_none());
            assert!(
                object.armament.weapon.is_none(),
                "actual creation must not re-arm authored PRIMARY None via Ranger name fallback"
            );
            assert!(!object.can_attack());
        },
    );
}

#[test]
fn ranger_primary_admission_named_auto_choose_none_keeps_real_weapon() {
    isolated(
        "ranger_primary_admission_tests::ranger_primary_admission_named_auto_choose_none_keeps_real_weapon",
        || {
            let _restore = RestoreStore::install();
            const RULE: &str = "AuthoredPrimaryRangerRule";
            assert_eq!(
                crate::assets::ini_template_loader::register_weapons_from_ini_text(
                    "Weapon AuthoredPrimaryRangerRule\n  PrimaryDamage = 37\n  AttackRange = 123\n  DelayBetweenShots = 1000\n  WeaponSpeed = 30000000\n  ClipSize = 8\n  DamageType = SMALL_ARMS\n  AntiGround = Yes\n  ProjectileObject = NONE\nEnd\n"
                ),
                1
            );
            let (template, source) = parsed_ranger(
                "AuthoredPrimaryNamedRanger",
                "  WeaponSet\n    Conditions = None\n    Weapon = PRIMARY AuthoredPrimaryRangerRule\n    AutoChooseSources = PRIMARY NONE\n  End\n",
            );
            assert!(!template.weapons.primary_weapon_explicitly_none);
            assert!(
                template.weapons.primary_auto_choose_none,
                "autonomous source policy is not absence of a valid weapon"
            );
            assert_eq!(template.weapons.primary_weapon_name.as_deref(), Some(RULE));
            assert!(template.weapons.primary_weapon.is_none());
            let resolved = template
                .resolve_primary_weapon(0)
                .expect("real named rule resolves before auto-choose suppression");
            assert_eq!(resolved.damage, 37.0);
            assert_eq!(resolved.range, 123.0);
            let (world, id) = ordinary_create_with_weapons(
                template,
                &source,
                "Weapon AuthoredPrimaryRangerRule\n  PrimaryDamage = 37\n  AttackRange = 123\n  DelayBetweenShots = 1000\n  WeaponSpeed = 30000000\n  ClipSize = 8\n  DamageType = SMALL_ARMS\n  AntiGround = Yes\n  ProjectileObject = NONE\nEnd\n",
            );
            let object = world.host_object(id).unwrap();
            assert!(object.thing().template.weapons.primary_auto_choose_none);
            assert_eq!(
                object.thing().template.weapons.primary_weapon_name.as_deref(),
                Some(RULE)
            );
            let weapon = object
                .armament.weapon
                .as_ref()
                .expect("actual authored primary retained");
            assert_eq!(weapon.damage, 37.0);
            assert_eq!(weapon.range, 123.0);
            assert_eq!(weapon.ammo, Some(8));
            assert!(object.can_attack());
        },
    );
}

#[test]
fn ranger_primary_admission_missing_rule_stays_unarmed() {
    isolated(
        "ranger_primary_admission_tests::ranger_primary_admission_missing_rule_stays_unarmed",
        || {
            let _restore = RestoreStore::install();
            let (template, source) = parsed_ranger("MissingPrimaryRanger", "");
            assert!(!template.weapons.primary_weapon_explicitly_none);
            assert!(!template.weapons.primary_auto_choose_none);
            assert!(template.weapons.primary_weapon_name.is_none());
            assert!(template.weapons.primary_weapon.is_none());
            let (world, id) = ordinary_create(template, &source);
            let object = world.host_object(id).unwrap();
            // WeaponSet.cpp:279-320 allocates only authored getNth(slot): a Ranger
            // whose WeaponSet authors nothing stays unarmed (no name fallback).
            assert!(object.armament.weapon.is_none());
            assert!(!object.can_attack());
        },
    );
}
