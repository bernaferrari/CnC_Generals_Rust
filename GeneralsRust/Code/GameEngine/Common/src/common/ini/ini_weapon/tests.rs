use super::fields::{parse_f32_field, parse_scatter_coord, parse_shot_delay, shot_delay_msecs};
use super::*;

#[test]
fn shot_delay_integer_prefix_matches_original_defined_scan() {
    for (token, expected) in [
        ("250.0", 250),
        ("250.99", 250),
        ("+250junk", 250),
        ("-250.0", -250),
        ("1e3", 1),
        ("0x10", 0),
        (" 34.9", 34),
        ("2147483647", i32::MAX),
        ("-2147483648", i32::MIN),
    ] {
        let actual = shot_delay_msecs(token).unwrap();
        assert_eq!(actual, expected, "{token}");
        println!("SHOT_DELAY_SCAN={actual}");
    }
    for invalid in ["", "+", "-", ".25", "word", "2147483648", "-2147483649"] {
        assert!(shot_delay_msecs(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn decimal_shot_delay_retains_weapon_and_original_min_max_frame_conversion() {
    let mut store = WeaponStore::new();
    let name = AsciiString::from("BattleShipGunReal");
    let properties = HashMap::from([
        ("PrimaryDamage".to_owned(), "1000".to_owned()),
        ("DelayBetweenShots".to_owned(), "250.0".to_owned()),
    ]);
    store
        .register_definition(name.clone(), &properties, INILoadType::Overwrite)
        .unwrap();
    let weapon = store.find_template(&name).unwrap();
    assert_eq!(weapon.primary_damage, 1000.0);
    assert_eq!(
        (
            weapon.min_delay_between_shots,
            weapon.max_delay_between_shots
        ),
        (8, 8)
    );
    assert_eq!(parse_shot_delay("Min: 34.99 Max: 250.9").unwrap(), (2, 8));
    assert_eq!(parse_shot_delay("Min: 34.99").unwrap(), (2, 2));
    assert!(parse_shot_delay("Min:").is_err());
    assert!(parse_shot_delay("Min: 34 Max:").is_err());
}

#[test]
fn weapon_real_fields_accept_scan_real_numeric_prefix() {
    // INI::scanReal (INI.cpp:1577) is sscanf("%f"): a parsed numeric prefix is accepted.
    let mut store = WeaponStore::new();
    let name = AsciiString::from("ScanRealPrefixWeapon");
    let properties = HashMap::from([
        ("PrimaryDamage".to_owned(), "75.5f".to_owned()),
        ("AttackRange".to_owned(), "150.0junk".to_owned()),
        ("PrimaryDamageRadius".to_owned(), "1e1x".to_owned()),
    ]);
    store
        .register_definition(name.clone(), &properties, INILoadType::Overwrite)
        .unwrap();
    let weapon = store.find_template(&name).unwrap();
    assert_eq!(weapon.primary_damage, 75.5);
    assert_eq!(weapon.range, 150.0);
    assert_eq!(weapon.damage_radius, 10.0);
    for (token, expected) in [("-2.5e", Some(-2.5)), (".5", Some(0.5)), ("7.", Some(7.0))] {
        assert_eq!(parse_f32_field("X", token).ok(), expected, "{token}");
    }
    for invalid in ["", "junk", "+", ".", "-.e1"] {
        assert!(parse_f32_field("X", invalid).is_err(), "{invalid}");
    }
}

#[test]
fn test_damage_type_parsing() {
    assert_eq!(DamageType::from_string("explosive"), DamageType::Explosive);
    assert_eq!(DamageType::from_string("LASER"), DamageType::Laser);
    assert_eq!(
        DamageType::from_string("CustomDamage"),
        DamageType::Custom("CustomDamage".to_string())
    );
}

#[test]
fn test_attack_type_parsing() {
    assert_eq!(AttackType::from_string("area"), AttackType::Area);
    assert_eq!(
        AttackType::from_string("PROJECTILE"),
        AttackType::Projectile
    );
    assert_eq!(
        AttackType::from_string("CustomAttack"),
        AttackType::Custom("CustomAttack".to_string())
    );
}

#[test]
fn test_weapon_template_creation() {
    // C++ WeaponTemplate::WeaponTemplate (Weapon.cpp:231-303)
    let name = AsciiString::from("TestWeapon");
    let template = WeaponTemplate::new(name.clone());

    assert_eq!(template.name, name);
    assert_eq!(template.primary_damage, 0.0);
    assert_eq!(template.range, 0.0);
    assert_eq!(template.projectile_speed, 999999.0);
    assert!(matches!(template.damage_type, DamageType::Explosive));
    assert!(!template.can_target_air);
    assert!(template.can_target_ground);
    assert!(template.is_valid());
}

#[test]
fn weapon_definition_rejects_duplicate_without_override_load() {
    let mut store = WeaponStore::new();
    let name = AsciiString::from("ExistingWeapon");
    let mut properties = HashMap::new();
    properties.insert("PrimaryDamage".to_string(), "25".to_string());

    store
        .register_definition(name.clone(), &properties, INILoadType::Overwrite)
        .unwrap();

    let result = store.register_definition(name, &properties, INILoadType::Overwrite);
    assert_eq!(result, Err(WeaponError::AlreadyExists));
    assert_eq!(store.get_template_count(), 1);
}

#[test]
fn weapon_override_preserves_existing_order_and_fields() {
    let mut store = WeaponStore::new();

    let first_name = AsciiString::from("FirstWeapon");
    let second_name = AsciiString::from("SecondWeapon");
    let mut first_properties = HashMap::new();
    first_properties.insert("PrimaryDamage".to_string(), "25".to_string());
    first_properties.insert("AttackRange".to_string(), "100".to_string());
    let mut second_properties = HashMap::new();
    second_properties.insert("PrimaryDamage".to_string(), "50".to_string());
    second_properties.insert("AttackRange".to_string(), "150".to_string());

    store
        .register_definition(
            first_name.clone(),
            &first_properties,
            INILoadType::Overwrite,
        )
        .unwrap();
    store
        .register_definition(
            second_name.clone(),
            &second_properties,
            INILoadType::Overwrite,
        )
        .unwrap();

    let mut override_properties = HashMap::new();
    override_properties.insert("PrimaryDamage".to_string(), "77".to_string());
    store
        .register_definition(
            first_name.clone(),
            &override_properties,
            INILoadType::CreateOverrides,
        )
        .unwrap();

    let first = store.find_template(&first_name).unwrap();
    assert_eq!(first.primary_damage, 77.0);
    assert_eq!(first.range, 100.0);
    assert_eq!(
        store
            .get_template_names()
            .into_iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["FirstWeapon", "SecondWeapon"]
    );
    assert_eq!(store.get_template_count(), 2);
}

#[test]
fn repeated_weapon_bonus_and_scatter_lines_are_kept() {
    let mut properties = HashMap::new();
    properties.insert(
        "WeaponBonus".to_string(),
        "DRONE_SPOTTING RATE_OF_FIRE 200%".to_string(),
    );
    properties.insert(
        "WeaponBonus#1".to_string(),
        "DRONE_SPOTTING RANGE 200%".to_string(),
    );
    properties.insert(
        "WeaponBonus#2".to_string(),
        "DRONE_SPOTTING DAMAGE 200%".to_string(),
    );
    properties.insert("ScatterTarget".to_string(), "X:0.0 Y:0.0".to_string());
    properties.insert("ScatterTarget#1".to_string(), "X:1.0 Y:0.5".to_string());

    let mut template = WeaponTemplate::new(AsciiString::from("RangerACR"));
    template
        .update_from_properties(&properties)
        .expect("weapon fields");
    assert_eq!(template.weapon_bonus[6][3], 2.0);
    assert_eq!(template.weapon_bonus[6][2], 2.0);
    assert_eq!(template.weapon_bonus[6][0], 2.0);
    assert_eq!(template.weapon_bonus[0][0], 1.0);
    assert_eq!(template.scatter_targets, vec![(0.0, 0.0), (1.0, 0.5)]);
}

#[test]
fn scatter_coordinates_use_cpp_label_and_number_separators() {
    for value in [
        "X:1.25 Y:-2.5",
        "X: 1.25 Y: -2.5",
        "X : 1.25 Y : -2.5",
        "x:1.25\ty:-2.5",
        "X=1.25 Y=-2.5",
    ] {
        assert_eq!(parse_scatter_coord(value).unwrap(), (1.25, -2.5), "{value}");
    }
    for value in [
        "",
        "1.25 -2.5",
        "Y:-2.5 X:1.25",
        "X:1.25",
        "X:bad Y:-2.5",
        "X:1.25 Z:-2.5",
    ] {
        assert!(
            parse_scatter_coord(value).is_err(),
            "C++ requires ordered X/Y: {value}"
        );
    }
}

#[test]
fn test_template_properties_update() {
    let mut template = WeaponTemplate::new(AsciiString::from("Test"));
    let mut properties = HashMap::new();
    properties.insert("DamageType".to_string(), "FLAME".to_string());
    properties.insert("PrimaryDamage".to_string(), "75.0".to_string());
    properties.insert("AttackRange".to_string(), "200.0".to_string());
    properties.insert("WeaponSpeed".to_string(), "400.0".to_string());
    properties.insert("ProjectileObject".to_string(), "TestProjectile".to_string());
    properties.insert("FireSound".to_string(), "WeaponFire".to_string());

    template.update_from_properties(&properties).unwrap();

    assert_eq!(template.damage_type_index, 6);
    assert_eq!(template.primary_damage, 75.0);
    assert_eq!(template.range, 200.0);
    assert_eq!(template.projectile_speed.to_bits(), 0x4155_5556);
    assert_eq!(
        template.effects.projectile_object.as_str(),
        "TestProjectile"
    );
    assert_eq!(template.effects.sound_effect.as_str(), "WeaponFire");
}

#[test]
fn weapon_template_accepts_cpp_weapon_field_names() {
    let mut properties = HashMap::new();
    properties.insert("PrimaryDamage".to_string(), "125.0".to_string());
    properties.insert("PrimaryDamageRadius".to_string(), "20.5".to_string());
    properties.insert("AttackRange".to_string(), "260.0".to_string());
    properties.insert("MinimumAttackRange".to_string(), "35.0".to_string());
    properties.insert("WeaponSpeed".to_string(), "999.0".to_string());
    properties.insert("ProjectileObject".to_string(), "TestProjectile".to_string());
    properties.insert("FireSound".to_string(), "TestWeaponFire".to_string());
    properties.insert("RequestAssistRange".to_string(), "300.0".to_string());
    properties.insert("SecondaryDamageRadius".to_string(), "12.0".to_string());

    let template =
        IniWeapon::parse_weapon_template_block(AsciiString::from("CxxWeapon"), properties).unwrap();

    assert_eq!(template.primary_damage, 125.0);
    assert_eq!(template.damage_radius, 20.5);
    assert_eq!(template.range, 260.0);
    assert_eq!(template.min_range, 35.0);
    assert_eq!(template.projectile_speed.to_bits(), 0x4205_3334);
    assert_eq!(
        template.effects.projectile_object.as_str(),
        "TestProjectile"
    );
    assert_eq!(template.effects.sound_effect.as_str(), "TestWeaponFire");
    assert!(!template.properties.contains_key("PrimaryDamageRadius"));
    assert!(!template.properties.contains_key("AttackRange"));
    assert!(!template.properties.contains_key("MinimumAttackRange"));
    assert!(!template.properties.contains_key("WeaponSpeed"));
    assert_eq!(template.request_assist_range, 300.0);
    assert_eq!(template.secondary_damage_radius, 12.0);
    assert!(!template.properties.contains_key("RequestAssistRange"));
    assert!(!template.properties.contains_key("SecondaryDamageRadius"));
}

#[test]
fn weapon_block_rejects_invalid_parsed_field_values() {
    let mut properties = HashMap::new();
    properties.insert("PrimaryDamage".to_string(), "heavy".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(AsciiString::from("BadDamage"), properties).is_err()
    );

    let mut properties = HashMap::new();
    properties.insert("WeaponSpeed".to_string(), "fast".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(AsciiString::from("BadWeaponSpeed"), properties)
            .is_err()
    );

    let mut properties = HashMap::new();
    properties.insert("RequestAssistRange".to_string(), "far".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(
            AsciiString::from("BadRequestAssistRange"),
            properties
        )
        .is_err()
    );

    let mut properties = HashMap::new();
    properties.insert("ScaleWeaponSpeed".to_string(), "sometimes".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(
            AsciiString::from("BadScaleWeaponSpeed"),
            properties
        )
        .is_err()
    );

    let mut properties = HashMap::new();
    properties.insert("ClipSize".to_string(), "many".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(AsciiString::from("BadClipSize"), properties)
            .is_err()
    );
}

#[test]
fn weapon_block_rejects_fields_outside_cpp_parse_table() {
    let mut properties = HashMap::new();
    properties.insert("Range".to_string(), "200.0".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(AsciiString::from("RustRange"), properties).is_err()
    );

    let mut properties = HashMap::new();
    properties.insert("CanTargetAir".to_string(), "false".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(AsciiString::from("RustCanTargetAir"), properties)
            .is_err()
    );

    let mut properties = HashMap::new();
    properties.insert("TotallyUnknown".to_string(), "value".to_string());
    assert!(
        IniWeapon::parse_weapon_template_block(AsciiString::from("UnknownWeaponField"), properties)
            .is_err()
    );
}

#[test]
fn test_firing_effects() {
    let mut template = WeaponTemplate::new(AsciiString::from("TestWeapon"));
    template.effects.muzzle_flash = AsciiString::from("MuzzleFlash01");
    template.effects.hit_effect = AsciiString::from("ExplosionSmall");
    template.effects.sound_effect = AsciiString::from("WeaponFire");

    assert_eq!(template.effects.muzzle_flash.as_str(), "MuzzleFlash01");
    assert_eq!(template.effects.hit_effect.as_str(), "ExplosionSmall");
    assert_eq!(template.effects.sound_effect.as_str(), "WeaponFire");
}

#[test]
fn test_parse_bool() {
    // C++ INI.cpp:584-626 accepts only Yes/No, ignoring case.
    for value in ["yes", "YES", "Yes"] {
        assert_eq!(parse_bool(value), Ok(true));
    }
    for value in ["no", "NO", "No"] {
        assert_eq!(parse_bool(value), Ok(false));
    }
    assert_eq!(parse_bool("Yes trailing text"), Ok(true));
    assert_eq!(parse_bool("No trailing text"), Ok(false));
    for invalid in ["true", "TRUE", "1", "false", "FALSE", "0", "invalid", ""] {
        assert!(parse_bool(invalid).is_err());
    }
}

#[test]
fn test_validate_name() {
    assert!(IniWeapon::validate_name(&AsciiString::from("ValidName")));
    assert!(!IniWeapon::validate_name(&AsciiString::from("")));
}
