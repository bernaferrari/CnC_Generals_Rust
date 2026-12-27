use super::{
    ObjectDeclaration, ThingFactory, parse_object_block_properties, parse_object_declarations,
};

#[test]
fn parse_object_declarations_handles_object_and_reskin_blocks() {
    let contents = r#"
            Object AmericaVehicleHumvee
              Draw = W3DModelDraw ModuleTag_01
                OkToChangeModelColor = Yes
              End
            End

            ObjectReskin AmericaVehicleBattleBus AmericaVehicleHumvee
              Draw = W3DModelDraw ModuleTag_02
              End
            End
        "#;

    let parsed = parse_object_declarations(contents);
    assert_eq!(
        parsed,
        vec![
            ObjectDeclaration {
                name: "AmericaVehicleHumvee".to_string(),
                reskin_from: None,
            },
            ObjectDeclaration {
                name: "AmericaVehicleBattleBus".to_string(),
                reskin_from: Some("AmericaVehicleHumvee".to_string()),
            },
        ]
    );
}

#[test]
fn parse_object_declarations_skips_equals_style_module_blocks() {
    let contents = r#"
            Object FirstObject
              Draw = W3DModelDraw ModuleTag_01
                DefaultConditionState
                  Model = NVDeva_U2
                End
              End
              BuildCost = 100
            End

            Object SecondObject
              DisplayName = OBJECT:Second
            End
        "#;

    let parsed = parse_object_declarations(contents);
    assert_eq!(
        parsed,
        vec![
            ObjectDeclaration {
                name: "FirstObject".to_string(),
                reskin_from: None,
            },
            ObjectDeclaration {
                name: "SecondObject".to_string(),
                reskin_from: None,
            },
        ]
    );
}

#[test]
fn parse_object_block_properties_consumes_module_fields_without_leaking() {
    let contents = r#"
            Object TestObject
              DisplayName = OBJECT:Test
              Behavior = GrantUpgradeCreate ModuleTag_01
                GrantUpgrade = Upgrade_Test
              End
              Behavior = StealthUpdate ModuleTag_02
              End
              Locomotor = SET_NORMAL TestLocomotor
              BuildCost = 42
            End
        "#;
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object TestObject"))
        .expect("object declaration")
        + 1;

    let (properties, end_idx) = parse_object_block_properties(&lines, start);
    assert_eq!(
        properties.get("DisplayName").map(String::as_str),
        Some("OBJECT:Test")
    );
    assert_eq!(properties.get("BuildCost").map(String::as_str), Some("42"));
    assert_eq!(
        properties.get("Locomotor").map(String::as_str),
        Some("SET_NORMAL TestLocomotor")
    );
    assert_eq!(
        properties.get("Behavior").map(String::as_str),
        Some("GrantUpgradeCreate ModuleTag_01")
    );
    assert_eq!(
        properties.get("Behavior#1").map(String::as_str),
        Some("StealthUpdate ModuleTag_02")
    );
    assert!(!properties.contains_key("GrantUpgrade"));
    assert!(end_idx > start);
}

#[test]
fn parse_object_block_properties_keeps_w3d_condition_state_fields_nested() {
    let contents = r#"
            Object RetailDrawObject
              Draw = W3DModelDraw ModuleTag_01
                ConditionState = NONE
                  Model = TestModel
                  Animation = TestModel.TestModel
                End
                TransitionState = DOWN_DEFAULT UP_DAY
                  Model = TestTransition
                End
              End
              BuildCost = 900
            End
        "#;
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object RetailDrawObject"))
        .expect("object declaration")
        + 1;

    let (properties, _) = parse_object_block_properties(&lines, start);
    assert_eq!(properties.get("BuildCost").map(String::as_str), Some("900"));
    assert!(properties.contains_key("Draw"));
    assert!(!properties.contains_key("ConditionState"));
    assert!(!properties.contains_key("Model"));
    assert!(!properties.contains_key("Animation"));
}

/// Locate a retail Object INI the way `read_system_ini_text` does:
/// search cwd + manifest roots against relative candidates (the extracted
/// retail tree is gitignored local data, so absence is a SKIP, not a
/// failure — CI checkouts cannot carry game assets).
fn read_retail_object_ini(filename: &str) -> Option<String> {
    const CANDIDATES: &[&str] = &[
        "windows_game/extracted_big_files_v2/INI/Object",
        "../windows_game/extracted_big_files_v2/INI/Object",
        "../../windows_game/extracted_big_files_v2/INI/Object",
        "../../../windows_game/extracted_big_files_v2/INI/Object",
        "../../../../windows_game/extracted_big_files_v2/INI/Object",
    ];
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        roots.push(std::path::PathBuf::from(manifest));
    }
    for root in &roots {
        for rel in CANDIDATES {
            if let Ok(text) = std::fs::read_to_string(root.join(rel).join(filename)) {
                return Some(text);
            }
        }
    }
    None
}

#[test]
fn retail_gla_hijacker_block_stops_before_worker() {
    let Some(source) = read_retail_object_ini("GLAInfantry.ini") else {
        eprintln!("SKIP retail_gla_hijacker_block_stops_before_worker: retail INI data absent");
        return;
    };
    let lines: Vec<&str> = source.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object GLAInfantryHijacker"))
        .expect("hijacker declaration")
        + 1;

    let (_, end_idx) = parse_object_block_properties(&lines, start);
    let next = lines[end_idx..]
        .iter()
        .map(|line| super::strip_ini_comment(line).trim())
        .find(|line| !line.is_empty())
        .unwrap_or("<eof>");
    assert_eq!(next, "Object GLAInfantryWorker", "ended at line {end_idx}");
}

#[test]
fn retail_america_crusader_block_stops_before_dozer() {
    let Some(source) = read_retail_object_ini("AmericaVehicle.ini") else {
        eprintln!("SKIP retail_america_crusader_block_stops_before_dozer: retail INI data absent");
        return;
    };
    let lines: Vec<&str> = source.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object AmericaTankCrusader"))
        .expect("crusader declaration")
        + 1;

    let (_, end_idx) = parse_object_block_properties(&lines, start);
    let next = lines[end_idx..]
        .iter()
        .map(|line| super::strip_ini_comment(line).trim())
        .find(|line| !line.is_empty())
        .unwrap_or("<eof>");
    assert_eq!(
        next, "Object AmericaVehicleDozer",
        "ended at line {end_idx}"
    );
}

#[test]
fn parse_object_block_properties_consumes_nested_override_module_blocks() {
    let contents = r#"
            ObjectReskin TestObject ParentObject
              ReplaceModule ModuleTag_01
                Draw = W3DModelDraw ModuleTag_01_Override
                  DefaultConditionState
                    Model = TestModel
                  End
                End
              End
              BuildTime = 5.0
            End
        "#;
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("ObjectReskin TestObject"))
        .expect("object reskin declaration")
        + 1;

    let (properties, _) = parse_object_block_properties(&lines, start);
    assert_eq!(properties.get("BuildTime").map(String::as_str), Some("5.0"));
    assert!(!properties.contains_key("Draw"));
    assert!(!properties.contains_key("Model"));
}

#[test]
fn parse_object_block_properties_keeps_weapon_and_armor_block_indices_separate() {
    let contents = r#"
            Object TestObject
              WeaponSet
                Conditions = None
                Weapon = PRIMARY TestWeapon
                Weapon = SECONDARY OtherWeapon
              End
              ArmorSet
                Conditions = None
                Armor = TestArmor
              End
            End
        "#;
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object TestObject"))
        .expect("object declaration")
        + 1;

    let (properties, _) = parse_object_block_properties(&lines, start);
    assert_eq!(
        properties.get("WeaponSet0.Conditions").map(String::as_str),
        Some("None")
    );
    assert_eq!(
        properties.get("WeaponSet0.Weapon").map(String::as_str),
        Some("PRIMARY TestWeapon")
    );
    assert_eq!(
        properties.get("WeaponSet0.Weapon#1").map(String::as_str),
        Some("SECONDARY OtherWeapon")
    );
    assert_eq!(
        properties.get("ArmorSet0.Conditions").map(String::as_str),
        Some("None")
    );
    assert!(!properties.contains_key("ArmorSet1.Conditions"));
}

#[test]
fn parse_object_block_properties_collects_unit_specific_sound_and_fx_blocks() {
    let contents = r#"
            Object TestObject
              UnitSpecificSounds
                TurretMoveStart = RangerTurretMoveStart
                TurretMoveLoop = RangerTurretMoveLoop
              End
              UnitSpecificFX
                DeathFX = FX_RangerDie
                VeteranFX = None
              End
            End
        "#;
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object TestObject"))
        .expect("object declaration")
        + 1;

    let (properties, _) = parse_object_block_properties(&lines, start);
    assert_eq!(
        properties
            .get("UnitSpecificSounds.TurretMoveStart")
            .map(String::as_str),
        Some("RangerTurretMoveStart")
    );
    assert_eq!(
        properties
            .get("UnitSpecificSounds.TurretMoveLoop")
            .map(String::as_str),
        Some("RangerTurretMoveLoop")
    );
    assert_eq!(
        properties.get("UnitSpecificFX.DeathFX").map(String::as_str),
        Some("FX_RangerDie")
    );
    assert_eq!(
        properties
            .get("UnitSpecificFX.VeteranFX")
            .map(String::as_str),
        Some("None")
    );
}

#[test]
fn parse_object_block_properties_collects_prerequisites_block() {
    let contents = r#"
            Object TestObject
              Prerequisites
                Object = AmericaBarracks AmericaWarFactory
                Science = SCIENCE_BattleDrone
              End
            End
        "#;
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object TestObject"))
        .expect("object declaration")
        + 1;

    let (properties, _) = parse_object_block_properties(&lines, start);
    assert_eq!(
        properties.get("Prerequisites.Object").map(String::as_str),
        Some("AmericaBarracks AmericaWarFactory")
    );
    assert_eq!(
        properties.get("Prerequisites.Science").map(String::as_str),
        Some("SCIENCE_BattleDrone")
    );
}

#[test]
fn parse_object_block_properties_stores_module_body_fields() {
    let contents = r#"
            Object TestBodyObject
              Body = ActiveBody Tag
                MaxHealth = 4000
                InitialHealth = 4000
              End
              Behavior = ProductionUpdate ModuleTag_04
                NumDoorAnimations = 1
              End
            End
        "#;
    let lines: Vec<&str> = contents.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("Object TestBodyObject"))
        .expect("object declaration")
        + 1;

    let (properties, _) = parse_object_block_properties(&lines, start);
    assert_eq!(
        properties.get("Body").map(String::as_str),
        Some("ActiveBody Tag")
    );
    assert_eq!(
        properties.get("Body.MaxHealth").map(String::as_str),
        Some("4000")
    );
    assert_eq!(
        properties.get("Body.InitialHealth").map(String::as_str),
        Some("4000")
    );
    let body = properties.get("Body.__body").expect("body buffer");
    assert!(body.contains("MaxHealth = 4000"));
    assert_eq!(
        properties.get("Behavior").map(String::as_str),
        Some("ProductionUpdate ModuleTag_04")
    );
    assert_eq!(
        properties
            .get("Behavior.NumDoorAnimations")
            .map(String::as_str),
        Some("1")
    );
}

#[test]
fn load_ini_text_parses_active_body_and_production_update_fields() {
    use crate::common::thing::module::{BaseModuleData, CapturedModuleData, ModuleData};

    let contents = r#"
            Object TestBodyObject
              Body = ActiveBody Tag
                MaxHealth = 4000
                InitialHealth = 4000
              End
              Behavior = ProductionUpdate ModuleTag_04
                NumDoorAnimations = 1
              End
            End
        "#;
    let mut factory = ThingFactory::new();
    assert!(factory.load_ini_text(contents) >= 1);
    let template = factory
        .find_template("TestBodyObject", false)
        .expect("parsed template");

    let body = template
        .get_behavior_module_info()
        .iter()
        .find(|entry| entry.name.as_str() == "ActiveBody")
        .expect("ActiveBody module");
    assert!(
        body.data.read().downcast_ref::<BaseModuleData>().is_none(),
        "ActiveBody must not be empty BaseModuleData"
    );
    assert_eq!(body.data.read().get_ini_real("MaxHealth"), Some(4000.0));
    assert_eq!(body.data.read().get_ini_real("InitialHealth"), Some(4000.0));
    let body_data = body.data.read();
    let captured = body_data
        .downcast_ref::<CapturedModuleData>()
        .expect("captured ActiveBody fields");
    assert_eq!(captured.field("MaxHealth"), Some("4000"));

    let production = template
        .get_behavior_module_info()
        .iter()
        .find(|entry| entry.name.as_str() == "ProductionUpdate")
        .expect("ProductionUpdate module");
    assert_eq!(
        production.data.read().get_ini_int("NumDoorAnimations"),
        Some(1)
    );
}

#[test]
fn thing_factory_links_templates_newest_first_for_id_lookup() {
    let mut factory = ThingFactory::new();

    let first = factory.new_template("FirstObject");
    let second = factory.new_template("SecondObject");
    let third = factory.new_template("ThirdObject");

    let first_from_head = factory.first_template().expect("missing first template");
    assert_eq!(first_from_head.get_name().as_str(), "ThirdObject");
    assert_eq!(
        first_from_head
            .get_next_template()
            .map(|template| template.get_name().to_string()),
        Some("SecondObject".to_string())
    );
    assert_eq!(
        first_from_head
            .get_next_template()
            .and_then(|template| template.get_next_template())
            .map(|template| template.get_name().to_string()),
        Some("FirstObject".to_string())
    );

    assert_eq!(
        factory
            .find_by_template_id(first.get_template_id())
            .map(|template| template.get_name().as_str().to_string()),
        Some("FirstObject".to_string())
    );
    assert_eq!(
        factory
            .find_by_template_id(second.get_template_id())
            .map(|template| template.get_name().as_str().to_string()),
        Some("SecondObject".to_string())
    );
    assert_eq!(
        factory
            .find_by_template_id(third.get_template_id())
            .map(|template| template.get_name().as_str().to_string()),
        Some("ThirdObject".to_string())
    );
}

#[test]
fn object_reskin_copies_parent_then_applies_block() {
    use crate::common::ini::{INI, INIError};

    let mut factory = ThingFactory::new();
    let mut parent_ini = INI::new();
    parent_ini
        .with_inline_source("BuildCost = 800\nBuildTime = 10.0\nEnd\n", |ini| {
            factory
                .parse_object_definition(ini, "ParentTank", "")
                .map_err(|_| INIError::InvalidData)
        })
        .expect("parent object");

    let mut reskin_ini = INI::new();
    reskin_ini
        .with_inline_source("FenceWidth = 5.0\nEnd\n", |ini| {
            factory
                .parse_object_definition(ini, "ChildTank", "ParentTank")
                .map_err(|_| INIError::InvalidData)
        })
        .expect("reskin object");

    let parent = factory.find_template("ParentTank", false).expect("parent");
    let child = factory.find_template("ChildTank", false).expect("child");
    assert_eq!(child.get_build_cost(), parent.get_build_cost());
    assert_eq!(child.get_build_cost(), 800);
    assert_eq!(child.get_build_time(), 10.0);
    assert_eq!(child.get_fence_width(), 5.0);

    assert_eq!(
        child
            .get_reskinned_from()
            .map(|t| t.get_name().as_str().to_string())
            .as_deref(),
        Some("ParentTank")
    );
}

#[test]
fn new_object_draws_logic_rng_for_single_variation() {
    // C++ ThingFactory::newObject (ThingFactory.cpp:289) always draws
    // GameLogicRandomValue(0, size-1), even when size == 1.
    use crate::common::ini::{INI, INIError};
    use crate::common::random_value::{
        get_game_logic_random_seed_state, get_game_logic_random_value, init_random_with_seed,
    };
    use crate::common::thing::module::Object;
    use crate::common::thing::thing_factory::{
        ObjectCreator, ThingCreationError, set_object_creator,
    };
    use std::sync::Arc;

    struct DummyObject;
    impl Object for DummyObject {}

    struct DummyCreator;
    impl ObjectCreator for DummyCreator {
        fn create_object(
            &self,
            _template: &crate::common::thing::thing_template::ThingTemplate,
            _status_bits: super::ObjectStatusMaskType,
            _team: Option<Arc<dyn super::Team>>,
        ) -> Result<Box<dyn Object>, ThingCreationError> {
            Ok(Box::new(DummyObject))
        }
    }

    set_object_creator(Some(Arc::new(DummyCreator)));

    let mut factory = ThingFactory::new();
    let mut variation_ini = INI::new();
    variation_ini
        .with_inline_source("BuildCost = 1\nEnd\n", |ini| {
            factory
                .parse_object_definition(ini, "OnlyVar", "")
                .map_err(|_| INIError::InvalidData)
        })
        .expect("variation template");

    let mut parent_ini = INI::new();
    parent_ini
        .with_inline_source("BuildVariations = OnlyVar\nEnd\n", |ini| {
            factory
                .parse_object_definition(ini, "ParentWithOneVar", "")
                .map_err(|_| INIError::InvalidData)
        })
        .expect("parent template");

    let parent = factory
        .find_template("ParentWithOneVar", false)
        .expect("parent");
    assert_eq!(parent.get_build_variations().len(), 1);

    init_random_with_seed(12345);
    let _ = get_game_logic_random_value(0, 0);
    let expected_state = get_game_logic_random_seed_state();

    init_random_with_seed(12345);
    factory
        .new_object(parent.as_ref(), None, 0)
        .expect("new_object");
    assert_eq!(
        get_game_logic_random_seed_state(),
        expected_state,
        "single-variation newObject must consume one GameLogicRandomValue draw"
    );

    set_object_creator(None);
}

#[test]
fn duplicate_object_name_aborts_before_replacing_master() {
    // C++ DEBUG_CRASH Abort ends the load before initFromINI.
    use crate::common::ini::{INI, INIError};

    let mut factory = ThingFactory::new();
    let mut first = INI::new();
    first
        .with_inline_source("BuildCost = 10\nEnd\n", |ini| {
            factory
                .parse_object_definition(ini, "DupUnit", "")
                .map_err(|_| INIError::InvalidData)
        })
        .expect("first definition");

    let mut second = INI::new();
    let mut duplicate = Ok(());
    second
        .with_inline_source("BuildCost = 20\nEnd\n", |ini| {
            duplicate = factory.parse_object_definition(ini, "DupUnit", "");
            Ok(())
        })
        .expect("duplicate source extent");
    assert!(
        duplicate
            .expect_err("duplicate must abort")
            .contains("Duplicate factionunit DupUnit")
    );
    let template = factory.find_template("DupUnit", false).expect("DupUnit");
    assert_eq!(template.get_build_cost(), 10);
}

#[test]
fn reset_retains_frozen_receiving_template_without_compat_link_mutation() {
    let mut factory = ThingFactory::new();
    let mut frozen = crate::common::thing::thing_template::ThingTemplate::new_receiving();
    frozen.set_template_name(crate::common::rts::AsciiString::from("FrozenReceiving"));
    frozen.set_template_id(77);
    factory.add_template(std::sync::Arc::new(frozen));
    crate::common::system::subsystem_interface::SubsystemInterface::reset(&mut factory)
        .expect("frozen reset");
    assert!(factory.find_template("FrozenReceiving", false).is_some());
}

#[test]
fn create_overrides_keep_master_completed_chain_reset_and_factory_isolation() {
    use crate::common::ini::{INI, INIError, INILoadType};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn parse_inline(factory: &mut ThingFactory, name: &str, body: &str) {
        let mut ini = INI::new();
        ini.with_inline_source(body, |ini| {
            factory
                .parse_object_definition(ini, name, "")
                .map_err(|_| INIError::InvalidData)
        })
        .expect("inline object source");
    }

    fn parse_override(factory: &mut ThingFactory, name: &str, body: &str, suffix: &str) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "thing_completed_override_{}_{}_{}.ini",
            std::process::id(),
            nanos,
            suffix
        ));
        std::fs::write(&path, body).unwrap();
        let mut ini = INI::new();
        let mut result = Ok(());
        ini.with_file_source(&path, INILoadType::CreateOverrides, |ini| {
            result = factory.parse_object_definition(ini, name, "");
            Ok(())
        })
        .expect("override file source");
        result.expect("override object parse");
        let _ = std::fs::remove_file(&path);
    }

    let base = "BuildCost = 100
Scale = 1.0
End
";
    let mut first_factory = ThingFactory::new();
    let mut peer_factory = ThingFactory::new();
    parse_inline(&mut first_factory, "OverrideIdentityUnit", base);
    parse_inline(&mut peer_factory, "OverrideIdentityUnit", base);

    let master = first_factory
        .find_template("OverrideIdentityUnit", false)
        .expect("master");
    let peer_master = peer_factory
        .find_template("OverrideIdentityUnit", false)
        .expect("peer master");
    assert_eq!(master.get_build_cost(), 100);
    assert_eq!(peer_master.get_build_cost(), 100);

    parse_override(
        &mut first_factory,
        "OverrideIdentityUnit",
        "BuildCost = 200
AddModule
 Behavior = AutoHealBehavior ActualHeal
  HealingAmount = 3
 End
End
End
",
        "first",
    );
    parse_override(
        &mut first_factory,
        "OverrideIdentityUnit",
        "BuildCost = 300
End
",
        "second",
    );
    parse_override(
        &mut first_factory,
        "OverrideMapOnlyUnit",
        "BuildCost = 700
End
",
        "map-only",
    );

    // The master map entry and every preheld master handle keep boot data.
    assert!(std::sync::Arc::ptr_eq(
        &master,
        &first_factory
            .find_template("OverrideIdentityUnit", false)
            .unwrap()
    ));
    assert_eq!(master.get_build_cost(), 100);
    assert_eq!(
        peer_factory
            .find_effective_template("OverrideIdentityUnit")
            .unwrap()
            .get_build_cost(),
        100
    );

    let chain = first_factory
        .template_override_chain("OverrideIdentityUnit")
        .expect("completed override chain");
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0].get_build_cost(), 200);
    assert_eq!(chain[1].get_build_cost(), 300);
    assert_eq!(chain[0].get_template_id(), master.get_template_id());
    assert_eq!(chain[1].get_template_id(), master.get_template_id());
    assert_eq!(chain[1].get_name().as_str(), "OverrideIdentityUnit");
    assert!(
        chain[0]
            .get_behavior_module_info()
            .iter()
            .any(|entry| entry.module_tag.as_str() == "ActualHeal")
    );
    assert!(std::sync::Arc::ptr_eq(
        &chain[1],
        &crate::common::thing::thing_template::ThingTemplate::get_final_override(&master)
    ));
    assert!(std::sync::Arc::ptr_eq(
        &chain[1],
        &first_factory
            .find_effective_template("OverrideIdentityUnit")
            .unwrap()
    ));
    assert!(
        first_factory
            .find_template("OverrideMapOnlyUnit", false)
            .unwrap()
            .is_override()
    );

    crate::common::system::subsystem_interface::SubsystemInterface::reset(&mut first_factory)
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &master,
        &first_factory
            .find_template("OverrideIdentityUnit", false)
            .unwrap()
    ));
    assert_eq!(master.get_build_cost(), 100);
    assert!(
        first_factory
            .template_override_chain("OverrideIdentityUnit")
            .is_none()
    );
    assert!(std::sync::Arc::ptr_eq(
        &master,
        &crate::common::thing::thing_template::ThingTemplate::get_final_override(&master)
    ));
    assert!(
        first_factory
            .find_template("OverrideMapOnlyUnit", false)
            .is_none()
    );
    assert_eq!(
        peer_factory
            .find_effective_template("OverrideIdentityUnit")
            .unwrap()
            .get_build_cost(),
        100
    );
}

#[test]
fn create_overrides_new_template_is_marked_override() {
    // C++ ThingFactory.cpp:360-365 markAsOverride for new CREATE_OVERRIDES templates
    use crate::common::ini::{INI, INIError, INILoadType};
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "thing_override_{}_{}.ini",
        std::process::id(),
        nanos
    ));
    std::fs::write(&path, "BuildCost = 5\nEnd\n").unwrap();

    let mut factory = ThingFactory::new();
    let mut ini = INI::new();
    ini.with_file_source(&path, INILoadType::CreateOverrides, |ini| {
        factory
            .parse_object_definition(ini, "MapOnlyUnit", "")
            .map_err(|_| INIError::InvalidData)
    })
    .expect("override template");

    let template = factory
        .find_template("MapOnlyUnit", false)
        .expect("MapOnlyUnit");
    assert!(template.is_override());

    let _ = std::fs::remove_file(&path);
}

#[test]
fn template_missing_object_fields_counts_high_kindof_bits() {
    use crate::common::system::kind_of::KindOfMask;

    let mut factory = ThingFactory::new();
    let mut high_kindof = factory.new_template("HighKindOfOnly");
    std::sync::Arc::make_mut(&mut high_kindof).set_kindof_mask(KindOfMask::HERO.bits());
    assert_eq!(high_kindof.get_kindof_mask(), KindOfMask::HERO.bits());
    assert_ne!(high_kindof.get_kindof_bits(), 0);
    assert!(!super::template_missing_object_fields(&high_kindof));

    let empty = factory.new_template("EmptyObject");
    assert!(super::template_missing_object_fields(&empty));
}
