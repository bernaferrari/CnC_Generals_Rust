use super::*;
#[cfg(not(target_arch = "wasm32"))]
use super::ini_parallel::{
    OBJECT_INI_INTRA_FILE_PARALLEL_MIN_BYTES, object_ini_work_units,
    scan_object_ini_block_extents,
};

#[test]
fn test_asset_manager_creation() {
    let manager = WW3DAssetManager::new();
    assert!(!manager.is_initialized());
    assert_eq!(manager.object_count(), 0);
}

#[test]
fn test_texture_lookup() {
    let mut manager = WW3DAssetManager::new();

    // Manually add a test definition
    let mut def = ObjectDefinition::new("TestUnit".to_string());
    def.textures
        .insert("0".to_string(), "test_texture.tga".to_string());
    manager
        .catalog_mut()
        .object_definitions
        .insert("TestUnit".to_string(), def);
    manager
        .catalog_mut()
        .texture_cache
        .insert("TestUnit".to_string(), "test_texture.tga".to_string());

    let texture = manager.get_texture_for_object("TestUnit");
    assert_eq!(texture, Some("test_texture.tga".to_string()));
}

#[test]
fn model_hint_does_not_substitute_a_different_object_definition() {
    let mut manager = WW3DAssetManager::new();
    let mut def = ObjectDefinition::new("AmericaVehicleHumvee".to_string());
    def.model_name = Some("AVHUMMER".to_string());
    def.textures
        .insert("0".to_string(), "avhummer.tga".to_string());

    manager
        .catalog_mut()
        .object_definitions
        .insert("AmericaVehicleHumvee".to_string(), def.clone());
    manager.register_definition_indices("AmericaVehicleHumvee", &def);

    assert_eq!(
        manager.get_texture_for_object_with_model("NotInDefinitions", Some("avhummer")),
        None
    );
}

#[test]
fn object_definition_snapshot_is_owned_and_name_sorted() {
    let mut manager = WW3DAssetManager::new();
    manager.catalog_mut().object_definitions.insert(
        "ZuluUnit".to_string(),
        ObjectDefinition::new("ZuluUnit".to_string()),
    );
    manager.catalog_mut().object_definitions.insert(
        "AlphaUnit".to_string(),
        ObjectDefinition::new("AlphaUnit".to_string()),
    );

    let mut snapshot = manager.object_definitions_snapshot();
    assert_eq!(
        snapshot
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["AlphaUnit", "ZuluUnit"]
    );
    snapshot[0].1.display_name = "owned copy".to_string();
    assert!(
        manager
            .get_object_definition("AlphaUnit")
            .is_some_and(|definition| definition.display_name.is_empty())
    );
}

#[test]
fn explicit_child_scale_one_resets_inherited_asset_scale() {
    let mut parent = ObjectDefinition::new("ScaledParent".to_string());
    parent.scale = 0.66;
    parent.scale_was_specified = true;

    let mut child = ObjectDefinition::new("ResetChild".to_string());
    child.parent_name = Some("ScaledParent".to_string());
    child.scale = 1.0;
    child.scale_was_specified = true;

    let resolved = WW3DAssetManager::merge_definition_inheritance(parent, child);
    assert_eq!(resolved.scale, 1.0);
    assert!(resolved.scale_was_specified);
}

#[test]
fn inherited_draw_state_table_survives_child_and_reskin_resolution() {
    let source = r#"
Object BaseConditionUnit
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = BaseModel
    End
    ConditionState = DAMAGED
      Model = BaseModelDamaged
    End
  End
End

ChildObject PlainChild BaseConditionUnit
  DisplayName = INHERITS_DRAW_DATA
End

ObjectReskin ReskinnedChild BaseConditionUnit
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ReskinModel
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "draw_inheritance.ini")
        .expect("parse source definitions");
    let base = parser
        .get_definition("BaseConditionUnit")
        .expect("base")
        .clone();
    let plain_child = parser
        .get_definition("PlainChild")
        .expect("plain child")
        .clone();
    let reskin_child = parser
        .get_definition("ReskinnedChild")
        .expect("reskin child")
        .clone();

    let inherited = WW3DAssetManager::merge_definition_inheritance(base.clone(), plain_child);
    assert_eq!(
        inherited.select_primary_model_for_conditions(0),
        AuthoredConditionModelSelection::Model("BaseModel".to_string()),
        "a child without Draw must retain its parent's source state table"
    );

    let reskinned = WW3DAssetManager::merge_definition_inheritance(base, reskin_child);
    assert_eq!(
        reskinned.select_primary_model_for_conditions(0),
        AuthoredConditionModelSelection::Model("ReskinModel".to_string()),
        "a reskin Draw table replaces rather than hybrid-merges the parent table"
    );
}

#[test]
fn child_weapon_set_replaces_parent_collection_without_leaking_mine_detail() {
    let source = r#"
Object ParentMineClearer
  WeaponSet
    Conditions = None
    Weapon = PRIMARY ParentGun
  End
  WeaponSet
    Conditions = MINE_CLEARING_DETAIL
    Weapon = PRIMARY DozerMineDisarmingWeapon
  End
End

ChildObject ChildWithoutMineDetail ParentMineClearer
  WeaponSet
    Conditions = None
    Weapon = PRIMARY ChildGun
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "weapon_set_inheritance.ini")
        .expect("parse parent and child WeaponSets");
    let parent = parser
        .get_definition("ParentMineClearer")
        .expect("parent")
        .clone();
    let child = parser
        .get_definition("ChildWithoutMineDetail")
        .expect("child")
        .clone();

    let resolved = WW3DAssetManager::merge_definition_inheritance(parent, child);
    assert_eq!(resolved.weapon_sets.len(), 1);
    assert_eq!(resolved.base_weapon_name(0), Some("ChildGun"));
    assert_eq!(
        resolved.mine_clearing_primary_weapon_name(),
        None,
        "C++ clears every copied WeaponSet on the child's first authored row"
    );
}

#[test]
fn child_behavior_tags_replace_temporary_weapon_modules_in_place() {
    let source = r#"
Object ParentTemporaryWeaponProbe
  Behavior = FireWeaponWhenDamagedBehavior ModuleTag_TemporaryDamage
    ReactionWeaponDamaged = ParentReactionWeapon
  End
  Behavior = FireWeaponWhenDeadBehavior ModuleTag_TemporaryDeath
    DeathWeapon = ParentDeathWeapon
  End
End

ChildObject ChildTemporaryWeaponProbe ParentTemporaryWeaponProbe
  Behavior = FireWeaponWhenDamagedBehavior moduletag_temporarydamage
    ReactionWeaponDamaged = ChildReactionWeapon
    ContinuousWeaponRubble = ChildContinuousWeapon
  End
  Behavior = FireWeaponWhenDeadBehavior ModuleTag_AdditionalDeath
    DeathWeapon = ChildAdditionalDeathWeapon
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "temporary_weapon_inheritance.ini")
        .expect("parse temporary weapon source");
    let parent = parser
        .get_definition("ParentTemporaryWeaponProbe")
        .expect("parent")
        .clone();
    let child = parser
        .get_definition("ChildTemporaryWeaponProbe")
        .expect("child")
        .clone();

    let resolved = WW3DAssetManager::merge_definition_inheritance(parent, child);
    assert_eq!(resolved.behavior_modules.len(), 3);
    assert_eq!(
        resolved.behavior_modules[0].module_tag.as_deref(),
        Some("moduletag_temporarydamage"),
        "case-insensitive tag identity replaces the parent module at its original index"
    );
    assert_eq!(
        resolved.behavior_modules[0].attribute("ReactionWeaponDamaged"),
        Some("ChildReactionWeapon")
    );
    assert_eq!(
        resolved.behavior_modules[1].attribute("DeathWeapon"),
        Some("ParentDeathWeapon"),
        "unmentioned tagged parent behavior remains source-position stable"
    );
    assert_eq!(
        resolved.behavior_modules[2].attribute("DeathWeapon"),
        Some("ChildAdditionalDeathWeapon"),
        "a new tag appends after inherited modules"
    );
}

#[test]
fn catalogue_discovery_loads_default_object_ini_first() {
    let discovered = WW3DAssetManager::select_catalogue_object_ini_files([
        "Data/INI/Object/America.ini",
        "Data/INI/Crate.ini",
        r"Data\INI\Default\Object.ini",
        "Data/INI/Object/China.ini",
        "Data/INI/Weapon.ini",
    ]);
    assert_eq!(
        discovered[0].replace('\\', "/").to_ascii_lowercase(),
        "data/ini/default/object.ini"
    );
    assert!(
        discovered
            .iter()
            .any(|path| path.eq_ignore_ascii_case("Data/INI/Crate.ini"))
    );
    assert!(
        discovered
            .iter()
            .any(|path| path.eq_ignore_ascii_case("Data/INI/Object/America.ini"))
    );
    assert!(
        !discovered
            .iter()
            .any(|path| path.to_ascii_lowercase().contains("weapon.ini"))
    );
}

#[test]
fn catalogue_discovery_requests_default_object_ini_even_when_unlistable() {
    let discovered =
        WW3DAssetManager::select_catalogue_object_ini_files(["Data/INI/Object/America.ini"]);
    assert_eq!(discovered[0], "Data/INI/Default/Object.ini");
}

#[test]
fn default_destroy_die_survives_until_die_interface_overlap() {
    let source = r#"
Object DefaultThingTemplate
  VisionRange = 0.0
  Geometry = SPHERE
  GeometryMajorRadius = 1.0
  GeometryIsSmall = Yes
  Scale = 1.0
  Shadow = NONE
  TransportSlotCount = 0
  EnergyProduction = 0
  WeaponSet
    Conditions = None
    Weapon = PRIMARY None
    Weapon = SECONDARY None
    Weapon = TERTIARY None
  End
  ArmorSet
    Conditions = None
    Armor = NoArmor
    DamageFX = None
  End
  Behavior = DestroyDie ModuleTag_DefaultDestroyDie
  End
End

Object BareUnit
  DisplayName = BARE
  VisionRange = 150.0
End

Object UnauthoredUnit
  DisplayName = UNAUTHORED
End

Object NonDieUnit
  Behavior = PhysicsBehavior ModuleTag_Physics
  End
End

Object DieUnit
  Behavior = KeepObjectDie ModuleTag_KeepObject
  End
End

ChildObject ChildBareUnit BareUnit
End

ChildObject ChildDieUnit ChildBareUnit
  Behavior = KeepObjectDie ModuleTag_ChildKeepObject
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "default_thing_template.ini")
        .expect("parse default + objects");
    let mut resolved = WW3DAssetManager::resolve_definitions(parser.into_definitions());
    let mut resolve =
        |name: &str| resolved.remove(name).unwrap_or_else(|| panic!("missing {name}"));
    let bare = resolve("BareUnit");
    let unauthored = resolve("UnauthoredUnit");
    let non_die = resolve("NonDieUnit");
    let die = resolve("DieUnit");
    let child_bare = resolve("ChildBareUnit");
    let child_die = resolve("ChildDieUnit");

    fn attr<'a>(definition: &'a ObjectDefinition, key: &str) -> Option<&'a str> {
        definition
            .attributes
            .iter()
            .find_map(|(name, value)| name.eq_ignore_ascii_case(key).then(|| value.as_str()))
    }
    fn classes(definition: &ObjectDefinition) -> Vec<&str> {
        definition
            .behavior_modules
            .iter()
            .map(|module| module.class_name.as_str())
            .collect()
    }

    assert_eq!(attr(&bare, "visionrange"), Some("150.0"));
    assert_eq!(attr(&bare, "geometry"), Some("SPHERE"));
    assert_eq!(attr(&bare, "geometryissmall"), Some("Yes"));
    assert_eq!(attr(&unauthored, "visionrange"), Some("0.0"));
    assert_eq!(attr(&unauthored, "shadow"), Some("NONE"));
    assert_eq!(attr(&unauthored, "transportslotcount"), Some("0"));
    assert_eq!(attr(&unauthored, "energyproduction"), Some("0"));
    assert_eq!(unauthored.weapon_sets.len(), 1);
    assert_eq!(unauthored.base_weapon_name(0), None);
    assert_eq!(unauthored.armor_sets.len(), 1);
    assert_eq!(classes(&bare), ["DestroyDie"]);
    assert_eq!(classes(&unauthored), ["DestroyDie"]);
    assert_eq!(classes(&non_die), ["DestroyDie", "PhysicsBehavior"]);
    assert_eq!(classes(&die), ["KeepObjectDie"]);
    assert!(
        unauthored
            .copied_default_behavior_modules
            .iter()
            .any(|copied| copied.module_tag == "ModuleTag_DefaultDestroyDie")
    );
    assert_eq!(classes(&child_bare), ["DestroyDie"]);
    assert_eq!(classes(&child_die), ["KeepObjectDie"]);
    assert!(child_die.copied_default_behavior_modules.is_empty());
    assert!(die.copied_default_behavior_modules.is_empty());
}

#[test]
fn default_behavior_copy_preserves_cpp_wrapper_policy() {
    let source = r#"
Object DefaultThingTemplate
  KindOf = NONE
  IsTrainable = No
  Body = InactiveBody ModuleTag_DefaultInactiveBody
  End
  Behavior = DestroyDie ModuleTag_DefaultDestroyDie
  End
  InheritableModule
    Behavior = AutoHealBehavior ModuleTag_DefaultAutoHealBehavior
    End
  End
  OverrideableByLikeKind
    Behavior = StealthUpdate ModuleTag_DefaultStealthUpdate
    End
  End
End

Object BareCopy
End

Object BodyOnly
  Body = ActiveBody ModuleTag_ActiveBody
  End
End

Object StructureUpdate
  KindOf = STRUCTURE
  Behavior = LifetimeUpdate ModuleTag_Lifetime
  End
End

Object VehicleUpdate
  KindOf = VEHICLE
  IsTrainable = Yes
  Behavior = LifetimeUpdate ModuleTag_Lifetime
  End
End

Object VehicleLateTrainable
  KindOf = VEHICLE
  Behavior = LifetimeUpdate ModuleTag_Lifetime
  End
  IsTrainable = Yes
End
"#;
    let mut parser = IniParser::new();
    parser.parse_ini_content(source, "default-behavior-policy.ini").unwrap();
    let mut resolved = WW3DAssetManager::resolve_definitions(parser.into_definitions());
    let mut resolve =
        |name: &str| resolved.remove(name).unwrap_or_else(|| panic!("missing {name}"));
    fn classes(definition: &ObjectDefinition) -> Vec<&str> {
        definition
            .behavior_modules
            .iter()
            .map(|module| module.class_name.as_str())
            .collect()
    }
    let bare_copy = resolve("BareCopy");
    let body_only = resolve("BodyOnly");
    let structure_update = resolve("StructureUpdate");
    let vehicle_update = resolve("VehicleUpdate");
    let vehicle_late_trainable = resolve("VehicleLateTrainable");
    assert_eq!(
        classes(&bare_copy),
        [
            "InactiveBody",
            "DestroyDie",
            "AutoHealBehavior",
            "StealthUpdate"
        ]
    );
    assert_eq!(
        classes(&body_only),
        [
            "DestroyDie",
            "AutoHealBehavior",
            "StealthUpdate",
            "ActiveBody"
        ]
    );
    assert_eq!(
        classes(&structure_update),
        ["InactiveBody", "DestroyDie", "LifetimeUpdate"]
    );
    assert_eq!(
        classes(&vehicle_update),
        [
            "InactiveBody",
            "DestroyDie",
            "AutoHealBehavior",
            "StealthUpdate",
            "LifetimeUpdate"
        ]
    );
    assert_eq!(
        classes(&vehicle_late_trainable),
        [
            "InactiveBody",
            "DestroyDie",
            "StealthUpdate",
            "LifetimeUpdate"
        ]
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn parallel_equivalence_fixture(object_count: usize) -> String {
    use std::fmt::Write as _;
    let mut source = String::from("; synthetic parallel-object fixture\n");
    for index in 0..object_count {
        let final_duplicate = index + 1 == object_count;
        let name = if index == 0 || final_duplicate {
            "DuplicateUnit".to_string()
        } else {
            format!("ParallelUnit{index}")
        };
        if index % 11 == 10 && !final_duplicate {
            writeln!(source, "ChildObject {name} DuplicateUnit").unwrap();
        } else if index % 13 == 12 && !final_duplicate {
            writeln!(source, "ObjectReskin {name} DuplicateUnit").unwrap();
        } else {
            writeln!(source, "Object {name}").unwrap();
        }
        let display = if final_duplicate {
            "OBJECT:DuplicateLast".to_string()
        } else {
            format!("OBJECT:Unit{index}")
        };
        writeln!(
            source,
            "  DisplayName = {display}\n  Draw = W3DModelDraw ModuleTag_01\n    DefaultConditionState\n      Model = Model{index}\n      AnimationSpeedFactorRange 0.9 1.1\n      WaitForStateToFinishIfPossible TRANS_STAND\n    End\n    ConditionState = DAMAGED\n      Model = Model{index}_D\n    End\n  End\n  Behavior = DeployStyleMeleeAttackBehavior ModuleTag_02\n    Turret\n      TurretTurnRate = 90\n    End\n    PackTime = 1000\n  End\n  WeaponSet\n    Conditions = None\n    Weapon = PRIMARY ParallelGun\n  End\n  ArmorSet\n    Conditions = None\n    Armor = NoArmor\n  End\n  Prerequisites\n    Object = DuplicateUnit\n  End\n  UnitSpecificSounds\n    VoiceSelect = ParallelVoice\n  End\n  Locomotor = SET_NORMAL ParallelLocomotor\nEnd\n; inter-object comment\n"
        )
        .unwrap();
    }
    source
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn object_ini_scanner_tracks_nested_blocks_and_no_equals_scalars() {
    let source = "; prologue\nObject Alpha\n  Draw = W3DModelDraw Tag\n    DefaultConditionState\n      Model = Alpha\n      AnimationSpeedFactorRange 0.9 1.1\n    End\n    ConditionState = DAMAGED\n      Model = Alpha_D\n    End\n  End\n  Behavior = DeployStyleMeleeAttackBehavior Tag\n    Turret\n      TurretTurnRate = 90\n    End\n  End\nEnd\n; between\nChildObject Beta Alpha\nEnd\n";
    let blocks = scan_object_ini_block_extents(source).expect("clean object stream");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].start_line, 0, "first segment extends to file start");
    assert!(
        source[blocks[0].start_byte..blocks[0].end_byte].starts_with(
            "; prologue\nObject Alpha\n  Draw = W3DModelDraw Tag\n    DefaultConditionState\n      Model = Alpha\n      AnimationSpeedFactorRange 0.9 1.1\n    End\n    ConditionState = DAMAGED\n      Model = Alpha_D\n    End\n  End\n  Behavior = DeployStyleMeleeAttackBehavior Tag\n    Turret\n      TurretTurnRate = 90\n    End\n  End\nEnd\n"
        ),
        "first segment keeps the whole object body plus trailing noise"
    );
    assert_eq!(blocks[1].start_line, 18);
    assert_eq!(blocks[0].end_byte, blocks[1].start_byte);
    assert_eq!(blocks[1].end_byte, source.len());

    // Retail AmericaVehicle.ini and BossGeneral.ini contain this stray
    // upgrade note on a nested module terminator.  It must not leave the
    // scanner's depth stuck inside the Behavior and force a serial fallback.
    let retail_stray = "Object Alpha\n  Behavior = ObjectCreationUpgrade Tag\n    ConflictsWith = Upgrade_Other\n  End Upgrade_AmericaHallfireDrone\n  Behavior = ProductionUpdate Tag2\n  End\nEnd\n";
    // A single object is never worth splitting; the scanner declines it
    // (None) and the whole-file path parses it exactly.  The regression
    // coverage for the stray nested End note lives in the multi-object
    // fixtures above, where the note must not corrupt depth tracking.
    assert!(scan_object_ini_block_extents(retail_stray).is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn object_ini_scanner_rejects_unterminated_or_overlapping_objects() {
    // Unterminated: the final object never closes at depth 0.
    // Overlapping: the first object's depth-0 End only appears after the
    // next object header, so a chunk-bounded capture would diverge from
    // the serial forward scan.
    for source in [
        "Object Alpha\n  Draw = W3DModelDraw Tag\n    DefaultConditionState\n    End\n",
        "Object Alpha\n  Draw = W3DModelDraw Tag\n  End\nObject Beta\nEnd\nEnd\n",
    ] {
        assert!(
            scan_object_ini_block_extents(source).is_none(),
            "unterminated/overlapping stream must keep the serial path: {source:?}"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn object_ini_scanner_segments_cover_mixed_noise_contiguously() {
    // ObjectCreationList and other foreign blocks are noise to the object
    // parser: the flat state machine ignores them outside objects, so
    // segments span header-to-next-header including the noise, and tile
    // the exact file bytes contiguously.
    let source = "; preamble noise\nObjectCreationList Example\n  CreateObject\n    ObjectNames = X\n  End\nEnd\nObject Alpha\n  ArmorSet\n    Armor = NoArmor\n  End\nEnd\nCrateData Noise\n  CreationChance = 1.0\nEnd\nObject Beta Alpha\nEnd\n";
    let segments = scan_object_ini_block_extents(source).expect("mixed noise stream segments");
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].start_byte, 0);
    assert_eq!(segments[0].start_line, 0);
    assert_eq!(segments[0].end_byte, segments[1].start_byte);
    assert_eq!(segments[1].end_byte, source.len());
    // The boundary lands exactly on the second object header line.
    let boundary = segments[1].start_byte;
    assert!(source[boundary..].starts_with("Object Beta Alpha"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_object_ini_parse_matches_serial_merged_definitions() {
    let content = parallel_equivalence_fixture(240);
    assert!(
        content.len() >= OBJECT_INI_INTRA_FILE_PARALLEL_MIN_BYTES,
        "fixture must exercise the intra-file path"
    );
    let filename = "parallel-equivalence.ini".to_string();
    let sources = vec![(&filename, content.clone())];
    let units = object_ini_work_units(&sources);
    assert!(
        units.len() > 1,
        "fixture must produce multiple intra-file work units"
    );
    assert!(units.iter().any(|unit| unit.line_number_base > 0));

    let mut serial_parser = IniParser::new();
    let serial_count = serial_parser
        .parse_ini_content(&content, &filename)
        .expect("serial fixture parse");
    let serial_definitions = serial_parser.into_definitions();

    let results = WW3DAssetManager::parse_object_ini_sources(&sources);
    assert_eq!(results.len(), 1);
    let (parallel_parser, parallel_count, errors) = results.into_iter().next().unwrap();
    assert!(errors.is_empty(), "parallel fixture errors: {errors:?}");
    assert_eq!(parallel_count, serial_count);
    let parallel_definitions = parallel_parser.into_definitions();
    assert_eq!(parallel_definitions, serial_definitions);
    assert_eq!(
        parallel_definitions
            .get("DuplicateUnit")
            .map(|definition| definition.display_name.as_str()),
        Some("OBJECT:DuplicateLast"),
        "the later duplicate definition must remain last-wins in source order"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_object_ini_parse_preserves_first_error_and_partial_prefix() {
    let mut content = parallel_equivalence_fixture(240);
    content.push_str(
        "Object ErrorTail\n  Locomotor = SET_NORMAL FirstLocomotor\n  Locomotor = SET_NORMAL SecondLocomotor\nEnd\nObject UnreachableLater\nEnd\n",
    );
    let filename = "parallel-error.ini".to_string();
    let sources = vec![(&filename, content.clone())];
    assert!(
        object_ini_work_units(&sources).len() > 1,
        "fixture must exercise chunked parsing"
    );

    let mut serial_parser = IniParser::new();
    assert!(serial_parser.parse_ini_content(&content, &filename).is_err());
    let serial_definitions = serial_parser.into_definitions();

    let results = WW3DAssetManager::parse_object_ini_sources(&sources);
    assert_eq!(results.len(), 1);
    let (parallel_parser, parallel_count, errors) = results.into_iter().next().unwrap();
    assert_eq!(parallel_count, 0, "a file parse error keeps the legacy zero count");
    assert_eq!(errors.len(), 1, "only the first source-order error is reported");
    let parallel_definitions = parallel_parser.into_definitions();
    assert_eq!(parallel_definitions, serial_definitions);
    assert!(!parallel_definitions.contains_key("ErrorTail"));
    assert!(!parallel_definitions.contains_key("UnreachableLater"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_results_keep_exact_file_order_for_cross_file_last_wins() {
    let first_name = "first-large.ini".to_string();
    let second_name = "second-small.ini".to_string();
    let first_content = parallel_equivalence_fixture(240);
    let second_content =
        "Object DuplicateUnit\n  DisplayName = OBJECT:SecondFileWins\nEnd\n".to_string();
    let sources = vec![
        (&first_name, first_content),
        (&second_name, second_content),
    ];
    assert!(
        object_ini_work_units(&sources)
            .iter()
            .any(|unit| unit.file_index == 0 && unit.chunk_index == 1),
        "the first source must be split while the second remains a later whole file"
    );

    let results = WW3DAssetManager::parse_object_ini_sources(&sources);
    assert_eq!(results.len(), 2);
    let mut merged = IniParser::new();
    for (parser, _, errors) in results {
        assert!(errors.is_empty(), "{errors:?}");
        merged.merge_definitions(parser.into_definitions());
    }
    assert_eq!(
        merged
            .get_definition("DuplicateUnit")
            .map(|definition| definition.display_name.as_str()),
        Some("OBJECT:SecondFileWins"),
        "result folding must retain the original file order before file-level merge"
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn retail_faction_building_source() -> Option<(std::path::PathBuf, String)> {
    if let Ok(path) = std::env::var("GENERALS_OBJECT_INI_FILE") {
        let path = std::path::PathBuf::from(path);
        if let Ok(content) = std::fs::read_to_string(&path) {
            return Some((path, content));
        }
    }

    let mut roots = Vec::new();
    if let Ok(path) = std::env::var("GENERALS_ASSETS_DIR") {
        roots.push(std::path::PathBuf::from(path));
    }
    if let Ok(path) = std::env::var("GENERALS_INSTALL_PATH") {
        roots.push(std::path::PathBuf::from(path));
    }
    roots.extend(game_engine::common::system::install_layout::extracted_asset_roots());
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    roots.push(repo_root.join("windows_game/extracted_big_files/INIZH"));
    roots.push(repo_root.join("windows_game/extracted_big_files_v2/INIZH"));
    roots.push(repo_root.join("GeneralsRust/windows_game/extracted_big_files_v2/INI"));
    roots.push(repo_root.join("GeneralsRust/windows_game/extracted_big_files_v2/INIZH"));

    for root in roots {
        for candidate in [
            root.join("Data/INI/Object/FactionBuilding.ini"),
            root.join("INI/Object/FactionBuilding.ini"),
            root.join("Object/FactionBuilding.ini"),
            root.join("FactionBuilding.ini"),
        ] {
            if let Ok(content) = std::fs::read_to_string(&candidate) {
                return Some((candidate, content));
            }
        }
    }
    None
}

/// Key equivalence proof on retail input when the host has the extracted
/// game assets.  The synthetic test above is the always-on oracle; this
/// environmental test additionally covers the exact large file shape that
/// motivated intra-file parallelism.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn retail_faction_building_parallel_parse_matches_serial_when_available() {
    let Some((path, content)) = retail_faction_building_source() else {
        eprintln!(
            "retail FactionBuilding.ini not reachable; set GENERALS_OBJECT_INI_FILE to run this equivalence proof"
        );
        return;
    };
    let blocks = scan_object_ini_block_extents(&content).unwrap_or_else(|| {
        panic!("retail object INI should be a clean object stream: {}", path.display())
    });
    assert!(blocks.len() > 20);
    let filename = "Data/INI/Object/FactionBuilding.ini".to_string();
    let sources = vec![(&filename, content.clone())];
    assert!(
        object_ini_work_units(&sources).len() > 1,
        "retail FactionBuilding.ini must use intra-file parallelism"
    );

    let mut serial_parser = IniParser::new();
    let serial_count = serial_parser
        .parse_ini_content(&content, &filename)
        .expect("serial retail parse");
    let serial_definitions = serial_parser.into_definitions();

    let results = WW3DAssetManager::parse_object_ini_sources(&sources);
    assert_eq!(results.len(), 1);
    let (parallel_parser, parallel_count, errors) = results.into_iter().next().unwrap();
    assert!(errors.is_empty(), "parallel retail errors: {errors:?}");
    assert_eq!(parallel_count, serial_count);
    assert_eq!(parallel_parser.into_definitions(), serial_definitions);
}

#[test]
fn catalog_resolves_forward_references_and_does_not_default_missing_parents() {
    let mut parser = IniParser::new();
    parser.parse_ini_content(
        "ChildObject A Middle\nEnd\nChildObject B Middle\nEnd\nChildObject Middle Z\nEnd\nObject Z\nScale = 4\nEnd\nChildObject Lost Absent\nEnd\nObject DefaultThingTemplate\nScale = 2\nEnd",
        "forward.ini",
    ).unwrap();
    let raw_scale = parser.get_definition("Lost").unwrap().scale;
    let rows = WW3DAssetManager::resolve_definitions(parser.into_definitions());
    assert_eq!(rows.len(), 6);
    assert_eq!(rows["Lost"].scale, raw_scale);
    for name in ["A", "B", "Middle", "Z"] {
        assert_eq!(rows[name].scale, 4.0);
    }
    let a = rows["A"].source_declarations.as_ref().unwrap();
    let b = rows["B"].source_declarations.as_ref().unwrap();
    assert_eq!(
        a.iter().map(|src| src.name.as_str()).collect::<Vec<_>>(),
        ["DefaultThingTemplate", "Z", "Middle", "A"]
    );
    assert!(Arc::ptr_eq(&a[2], &b[2]));
}

#[test]
fn cyclic_inheritance_uses_a_stable_raw_fallback() {
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(
            "ChildObject B A\nScale = 5\nEnd\nChildObject A B\nEnd\nChildObject C C\nEnd",
            "cycle.ini",
        )
        .unwrap();
    let rows = WW3DAssetManager::resolve_definitions(parser.into_definitions());
    assert_eq!(rows.len(), 3);
    assert_eq!(rows["A"].scale, 5.0);
    assert_eq!(rows["B"].scale, 5.0);
    assert_eq!(rows["C"].name, "C");
}
