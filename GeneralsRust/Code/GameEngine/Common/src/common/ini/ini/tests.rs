//! Unit tests for the Common `INI` reader, token parsers, and block dispatch.

use std::collections::HashMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::common::ascii_string::AsciiString;
use crate::common::rts::special_power::{
    SpecialPowerType, get_special_power_store, reset_special_power_store,
};

use super::block_parsers::{
    parse_field_line, parse_named_property_block, parse_weapon_property_block,
};
use super::{INI, INI_MAX_CHARS_PER_LINE, INIError, INILoadType};

#[test]
fn unsigned_duration_wraps_the_retail_deletion_lifetime() {
    assert_eq!(INI::parse_duration_unsigned_int("-1").unwrap(), 128_849_016);
    assert_eq!(INI::parse_duration_unsigned_int("-0").unwrap(), 0);
    assert_eq!(INI::parse_duration_unsigned_int("1000").unwrap(), 30);
    // C++ INI::parseDurationUnsignedInt uses scanUnsignedInt ("%u"):
    // "1s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
    assert_eq!(INI::parse_duration_unsigned_int("1s").unwrap(), 1);
    assert_eq!(INI::parse_duration_unsigned_int("2s").unwrap(), 1);
    assert!(INI::parse_duration_unsigned_int("-").is_err());
}

#[test]
fn real_duration_matches_cpp_scan_real_and_allows_negative() {
    // C++ INI::parseDurationReal (INI.cpp:1685-1689) uses scanReal ("%f"):
    // "1s" scans 1 ms -> 0.03 frames, and negative durations are preserved.
    assert_eq!(INI::parse_duration_real("1000").unwrap(), 30.0);
    assert_eq!(INI::parse_duration_real("1500ms").unwrap(), 45.0);
    assert_eq!(INI::parse_duration_real("1s").unwrap(), 0.03);
    assert_eq!(INI::parse_duration_real("-1").unwrap(), -0.03);
    assert_eq!(INI::parse_duration_real("-100").unwrap(), -3.0);
    assert_eq!(
        INI::parse_duration_real("1.5s").unwrap(),
        INI::convert_duration_msecs_to_frames(1.5)
    );
    assert!(INI::parse_duration_real("-").is_err());
}

#[test]
fn scalar_token_parsers_match_cpp_sscanf_and_scan_bool() {
    // scanBool: only Yes/No (case-insensitive)
    assert_eq!(INI::parse_bool("Yes"), Ok(true));
    assert_eq!(INI::parse_bool("YES"), Ok(true));
    assert_eq!(INI::parse_bool("no"), Ok(false));
    assert_eq!(INI::parse_bool("true"), Err(INIError::InvalidData));
    assert_eq!(INI::parse_bool("false"), Err(INIError::InvalidData));
    assert_eq!(INI::parse_bool("1"), Err(INIError::InvalidData));
    assert_eq!(INI::parse_bool("0"), Err(INIError::InvalidData));

    // scanInt: sscanf("%d") prefix parsing
    assert_eq!(INI::parse_int("12abc"), Ok(12));
    assert_eq!(INI::parse_int("0x10"), Ok(0));
    assert_eq!(INI::parse_int(" -42tail"), Ok(-42));
    assert_eq!(INI::parse_int("1.5"), Ok(1));
    assert_eq!(INI::parse_int("abc"), Err(INIError::InvalidData));

    // scanReal: sscanf("%f") prefix parsing
    assert_eq!(INI::parse_real("12.5f"), Ok(12.5));
    assert_eq!(INI::parse_real("3.25abc"), Ok(3.25));
    assert_eq!(INI::parse_real(" -0.5e2rest"), Ok(-50.0));
    assert_eq!(INI::parse_real("1e+"), Ok(1.0));
    assert_eq!(INI::parse_real("."), Err(INIError::InvalidData));
}

#[test]
fn unsigned_scan_matches_cpp_decimal_prefix_and_sign_cases() {
    for (token, expected) in [
        ("123", 123),
        ("  +42rest", 42),
        ("-1", u32::MAX),
        ("-4294967295suffix", 1),
        ("0x10", 0),
        ("4294967295", u32::MAX),
    ] {
        assert_eq!(
            INI::parse_unsigned_int(token).unwrap(),
            expected,
            "{token:?}"
        );
    }
    for token in ["", "text", "+", "-", "4294967296", "-4294967296"] {
        assert_eq!(
            INI::parse_unsigned_int(token),
            Err(INIError::InvalidData),
            "{token:?}"
        );
    }
}

#[test]
fn strict_loader_rejects_model_top_level_token() {
    let input = tempfile::NamedTempFile::new().unwrap();
    fs::write(input.path(), "Model\n  Name = invented\nEnd\n").unwrap();

    let result = INI::new().load(input.path(), INILoadType::Overwrite);

    assert_eq!(result, Err(INIError::UnknownToken));
}

#[test]
fn truncated_head_loader_accepts_comment_only_defaults() {
    let input = tempfile::NamedTempFile::new().unwrap();
    fs::write(input.path(), "; Default/Voice.ini\r\n\r\n  ; No defaults here.").unwrap();
    let mut ini = INI::new();

    assert_eq!(ini.load_recovering_truncated_head(input.path()), Ok(()));

    fs::write(input.path(), "; Header\r\nunknown data\r\n; End").unwrap();
    assert_eq!(
        ini.load_recovering_truncated_head(input.path()),
        Err(INIError::UnknownToken)
    );

    let intact = "AudioEvent TestCue\r\nEnd";
    fs::write(input.path(), format!("damaged header\r\n{intact}")).unwrap();
    assert_eq!(
        ini.read_recovering_truncated_head_source(input.path()).unwrap(),
        intact
    );
}

#[test]
fn ascii_string_lone_quote_is_empty_without_panicking() {
    assert_eq!(INI::parse_ascii_string("\"").unwrap(), "");
    assert_eq!(INI::parse_ascii_string("\"\"").unwrap(), "");
    assert_eq!(INI::parse_ascii_string("\"héllo\"").unwrap(), "héllo");
    assert_eq!(
        INI::parse_ascii_string("\"unfinished").unwrap(),
        "unfinished"
    );
    assert_eq!(INI::parse_ascii_string("\"two words").unwrap(), "two words");
    assert_eq!(INI::parse_ascii_string("plain").unwrap(), "plain");
}

#[test]
fn rgb_color_consumes_components_in_cpp_order() {
    let expected = (64.0 / 255.0, 128.0 / 255.0, 1.0);
    assert_eq!(
        INI::parse_rgb_color(&["R:64", "g:128", "B:255"]).unwrap(),
        expected
    );
    assert_eq!(
        INI::parse_rgb_color(&["R:", "64", "G", "128", "B:", "255"]).unwrap(),
        expected
    );
    assert_eq!(
        INI::parse_rgb_color(&["R:64", "G:128", "B:255", "ignored"]).unwrap(),
        expected
    );
    for tokens in [
        &["G:128", "R:64", "B:255"][..],
        &["R:64", "R:128", "G:128", "B:255"][..],
        &["R:64", "G:128"][..],
        &["R:256", "G:128", "B:255"][..],
    ] {
        assert!(INI::parse_rgb_color(tokens).is_err(), "accepted {tokens:?}");
    }
}

#[test]
fn coordinates_consume_components_in_cpp_order() {
    assert_eq!(
        INI::parse_coord_2d(&["X:1.5", "y:-2", "ignored"]).unwrap(),
        (1.5, -2.0)
    );
    assert_eq!(
        INI::parse_coord_3d(&["X:", "1", "Y", "-2", "z:3.5f"]).unwrap(),
        (1.0, -2.0, 3.5)
    );
    assert!(INI::parse_coord_2d(&["Y:2", "X:1"]).is_err());
    assert!(INI::parse_coord_3d(&["X:1", "Y:2", "Y:3", "Z:4"]).is_err());
    assert!(INI::parse_coord_3d(&["X:1", "Y:2"]).is_err());
}

#[test]
fn field_line_uses_equals_as_separator() {
    assert_eq!(
        parse_field_line("TauntSound1 =Taunts_Grainger061"),
        Some(("TauntSound1", vec!["Taunts_Grainger061"]))
    );
    assert_eq!(
        parse_field_line("Key=Value Other"),
        Some(("Key", vec!["Value", "Other"]))
    );
    assert_eq!(
        parse_field_line("  StartsEnabled = yes"),
        Some(("StartsEnabled", vec!["yes"]))
    );
}

#[test]
fn special_power_block_populates_rts_store() {
    if crate::common::ini::global_fixture::run(
        module_path!(),
        "special_power_block_populates_rts_store",
        "GENERALS_COMMON_SPECIAL_POWER_FIXTURE_CHILD",
        "SpecialPower",
    ) {
        return;
    }
    reset_special_power_store();

    let mut ini = INI::new();
    ini.with_inline_source(
        "\
SpecialPower TestClusterMines
  Enum = SPECIAL_CLUSTER_MINES
  ReloadTime = 5000
  PublicTimer = Yes
  ViewObjectRange = 225.5
End
",
        |ini| ini.parse_current_file(),
    )
    .unwrap();

    let store = get_special_power_store();
    let template = store
        .find_template("TestClusterMines")
        .expect("SpecialPower block should register in RTS store");
    assert_eq!(template.id, 1);
    assert_eq!(template.power_type, SpecialPowerType::ClusterMines);
    assert_eq!(template.reload_time, 150);
    assert!(template.public_timer);
    assert_eq!(template.view_object_range, 225.5);
}

#[test]
fn special_power_block_rejects_duplicate_without_override_load() {
    if crate::common::ini::global_fixture::run(
        module_path!(),
        "special_power_block_rejects_duplicate_without_override_load",
        "GENERALS_COMMON_SPECIAL_POWER_FIXTURE_CHILD",
        "SpecialPower",
    ) {
        return;
    }
    reset_special_power_store();

    let mut ini = INI::new();
    let result = ini.with_inline_source(
        "\
SpecialPower DuplicatePower
  Enum = SPECIAL_DAISY_CUTTER
End

SpecialPower DuplicatePower
  Enum = SPECIAL_SCUD_STORM
End
",
        |ini| ini.parse_current_file(),
    );

    assert_eq!(result, Err(INIError::InvalidData));

    let store = get_special_power_store();
    assert_eq!(store.get_num_special_powers(), 1);
    assert_eq!(
        store.find_template("DuplicatePower").unwrap().power_type,
        SpecialPowerType::DaisyCutter
    );
}

#[test]
fn named_blocks_keep_repeated_weapon_bonus_keys() {
    let mut ini = INI::new();
    ini.with_inline_source(
        "\
Weapon RangerACR
  PrimaryDamage = 20
  WeaponBonus = DRONE_SPOTTING RATE_OF_FIRE 200%
  WeaponBonus = DRONE_SPOTTING RANGE 200%
  WeaponBonus = DRONE_SPOTTING DAMAGE 200%
  ScatterTarget = 0.0 0.0
  ScatterTarget = 1.0 0.5
End
",
        |ini| {
            ini.read_line()?;
            let (_name, properties) = parse_named_property_block(ini)?;
            assert!(properties.contains_key("WeaponBonus"));
            assert!(properties.contains_key("WeaponBonus#1"));
            assert!(properties.contains_key("WeaponBonus#2"));
            assert!(properties.contains_key("ScatterTarget"));
            assert!(properties.contains_key("ScatterTarget#1"));
            assert!(
                properties
                    .get("WeaponBonus")
                    .unwrap()
                    .contains("RATE_OF_FIRE")
            );
            assert!(properties.get("WeaponBonus#2").unwrap().contains("DAMAGE"));
            Ok(())
        },
    )
    .expect("parse weapon bonuses");
}

#[test]
fn retail_comanche_scatter_targets_admit_from_ini_in_authored_order() {
    use crate::common::ini::ini_weapon::{WeaponStore, WeaponTemplate};
    let source = r#"Weapon ComancheRocketPodWeapon
  PrimaryDamage = 30.0
  ScatterTargetScalar = 50
  ScatterTarget           = X: 0.000 Y: 0.133
  ScatterTarget           = X: 0.133 Y:-0.200
  ScatterTarget           = X:-0.067 Y: 0.667
  ScatterTarget           = X: 0.300 Y: 0.300
  ScatterTarget           = X: 0.767 Y: 0.000
  ScatterTarget           = X: 0.500 Y:-0.567
  ScatterTarget           = X:-0.333 Y:-0.800
  ScatterTarget           = X:-0.600 Y:-0.1333
  ScatterTarget           = X:-0.567 Y: 0.433
  ScatterTarget           = X: 0.000 Y: 0.133
  ScatterTarget           = X: 0.133 Y:-0.200
  ScatterTarget           = X:-0.067 Y: 0.667
  ScatterTarget           = X: 0.300 Y: 0.300
  ScatterTarget           = X: 0.767 Y: 0.000
  ScatterTarget           = X: 0.500 Y:-0.567
  ScatterTarget           = X:-0.333 Y:-0.800
  ScatterTarget           = X:-0.600 Y:-0.1333
  ScatterTarget           = X:-0.567 Y: 0.433
  ScatterTarget           = X: 0.000 Y: 0.133
  ScatterTarget           = X: 0.133 Y:-0.200
End
"#;
    let mut ini = INI::new();
    let (name, properties) = ini
        .with_inline_source(source, |ini| {
            ini.read_line()?;
            parse_weapon_property_block(ini)
        })
        .expect("actual retail weapon INI/property reader");
    assert_eq!(name, "ComancheRocketPodWeapon");
    assert_eq!(
        properties.get("ScatterTarget").unwrap(),
        "X: 0.000 Y: 0.133"
    );
    assert_eq!(
        properties.get("ScatterTarget#19").unwrap(),
        "X: 0.133 Y:-0.200"
    );
    let defaults = WeaponTemplate::new(AsciiString::from("UnspecifiedScatter"));
    assert!(defaults.scatter_targets.is_empty());
    assert_eq!(defaults.scatter_target_scalar, 0.);
    let mut store = WeaponStore::new();
    let name = AsciiString::from(name.as_str());
    store
        .register_definition(name.clone(), &properties, INILoadType::Overwrite)
        .expect("retail ScatterTarget whitespace must not reject the weapon");
    let expected = vec![
        (0., 0.133),
        (0.133, -0.200),
        (-0.067, 0.667),
        (0.300, 0.300),
        (0.767, 0.),
        (0.500, -0.567),
        (-0.333, -0.800),
        (-0.600, -0.1333),
        (-0.567, 0.433),
        (0., 0.133),
        (0.133, -0.200),
        (-0.067, 0.667),
        (0.300, 0.300),
        (0.767, 0.),
        (0.500, -0.567),
        (-0.333, -0.800),
        (-0.600, -0.1333),
        (-0.567, 0.433),
        (0., 0.133),
        (0.133, -0.200),
    ];
    let template = store.find_template(&name).unwrap();
    assert_eq!(
        template.scatter_targets, expected,
        "duplicates and #10+ order must survive"
    );
    assert_eq!(template.scatter_target_scalar, 50.);
    assert_eq!(template.primary_damage, 30.);
    // C++ newOverride copies the template before repeated lines append.
    let mut extension = HashMap::new();
    extension.insert("ScatterTarget".into(), "X: -0.25 Y: 0.75".into());
    store
        .register_definition(name.clone(), &extension, INILoadType::CreateOverrides)
        .expect("override retains existing target order");
    let template = store.find_template(&name).unwrap();
    assert_eq!(&template.scatter_targets[..20], expected.as_slice());
    assert_eq!(template.scatter_targets[20], (-0.25, 0.75));
    assert_eq!(template.scatter_targets.len(), 21);
    assert_eq!(template.scatter_target_scalar, 50.);
}

#[test]
fn load_directory_loads_current_dir_before_subdirs() {
    match crate::test_process::run_bounded(
        module_path!(),
        "load_directory_loads_current_dir_before_subdirs",
    ) {
        crate::test_process::TestProcess::ParentVerified => return,
        crate::test_process::TestProcess::Child => {}
    }
    pollster::block_on(async {
        // C++ INI::loadDirectory (INI.cpp:188-237): current-dir files first,
        // then subdirectory files. Last write wins for the same Weapon name.
        use crate::common::ini::ini_weapon::{get_weapon_store, reset_weapon_store};

        let root = std::env::temp_dir().join(format!(
            "ini_load_dir_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let sub = root.join("nested");
        fs::create_dir_all(&sub).expect("temp ini tree");
        fs::write(
            root.join("base.ini"),
            "Weapon CurrentDirProbe\n  PrimaryDamage = 1\nEnd\n",
        )
        .unwrap();
        fs::write(
            sub.join("override.ini"),
            "Weapon SubDirProbe\n  PrimaryDamage = 99\nEnd\n",
        )
        .unwrap();

        reset_weapon_store();
        let mut ini = INI::new();
        ini.load_directory(&root, true, INILoadType::Overwrite)
            .await
            .expect("load_directory");

        let store = get_weapon_store().expect("weapon store");
        let names: Vec<&str> = store
            .get_template_names()
            .into_iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            names,
            vec!["CurrentDirProbe", "SubDirProbe"],
            "current-dir files must register before subdirectory files"
        );

        let _ = fs::remove_dir_all(&root);
    });
}

#[test]
fn read_line_keeps_trailing_whitespace_and_caps_at_1028() {
    // C++ INI::readLine (INI.cpp:397-464)
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path =
        std::env::temp_dir().join(format!("ini_readline_{}_{}.ini", std::process::id(), nanos));
    let mut long = "A".repeat(INI_MAX_CHARS_PER_LINE + 40);
    long.push('\n');
    let contents = format!("Key = Value  \n{long}Tail\n");
    fs::write(&path, contents).unwrap();

    let mut ini = INI::new();
    ini.with_file_source(&path, INILoadType::Overwrite, |ini| {
        ini.read_line()?;
        assert_eq!(ini.get_buffer(), "Key = Value  ");
        assert_eq!(ini.get_first_token().as_deref(), Some("Key"));

        ini.read_line()?;
        assert_eq!(ini.get_buffer().len(), INI_MAX_CHARS_PER_LINE);
        assert!(ini.get_buffer().chars().all(|c| c == 'A'));

        ini.read_line()?;
        assert_eq!(ini.get_buffer(), "A".repeat(40));

        ini.read_line()?;
        assert_eq!(ini.get_buffer(), "Tail");
        Ok(())
    })
    .expect("read_line");

    let _ = fs::remove_file(&path);
}

#[test]
fn particle_system_block_registers_authored_properties() {
    match crate::test_process::run_bounded(
        module_path!(),
        "particle_system_block_registers_authored_properties",
    ) {
        crate::test_process::TestProcess::ParentVerified => return,
        crate::test_process::TestProcess::Child => {}
    }
    let src = "ParticleSystem MapOverrideSmoke\n  Priority = NONE\n  IsOneShot = Yes\nEnd\n";
    let mut ini = INI::new();
    ini.with_inline_source(src, |ini| ini.parse_current_file())
        .expect("ParticleSystem NONE must parse");
    let template = super::super::ini_particle_sys::IniParticleSys::find_template_by_name(
        &AsciiString::from("MapOverrideSmoke"),
    )
    .expect("registered particle template");
    assert_eq!(template.priority, 0);
    assert!(template.is_one_shot);
}
