use super::*;

#[test]
fn test_parse_simple_ini() {
    let ini_content = r#"
; Test INI content
Object USA_Ranger
  Type = Infantry
  DisplayName = "USA Ranger"
  Model = "USA_INFANTRY_RANGER.w3d"
  Texture = "USA_RANGER.tga"
  ArmorType = infantry
  HitPoints = 60
End
"#;

    let mut parser = IniParser::new();
    let count = parser.parse_ini_content(ini_content, "test.ini").unwrap();

    assert_eq!(count, 1);
    let def = parser.get_definition("USA_Ranger").unwrap();
    assert_eq!(def.object_type, "Infantry");
    assert_eq!(def.display_name, "USA Ranger");
    assert_eq!(def.model_name, Some("USA_INFANTRY_RANGER.w3d".to_string()));
    assert_eq!(def.hit_points, Some(60.0));
}

#[test]
fn locomotor_rows_accept_all_source_set_tokens_and_reject_unknown() {
    let valid = [
        "SET_NORMAL",
        "SET_NORMAL_UPGRADED",
        "SET_FREEFALL",
        "SET_WANDER",
        "SET_PANIC",
        "SET_TAXIING",
        "SET_SUPERSONIC",
        "SET_SLUGGISH",
    ];
    let body = valid
        .iter()
        .map(|set| format!("  Locomotor = {set} None"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(&format!("Object Loco\n{body}\nEnd\n"), "valid.ini")
        .expect("all source locomotor set tokens are valid");

    let mut lowercase_parser = IniParser::new();
    lowercase_parser
        .parse_ini_content(
            &format!("Object Lower\n{}\nEnd\n", body.to_ascii_lowercase()),
            "lower.ini",
        )
        .expect("C++ scanIndexList is case-insensitive");
    assert_eq!(
        lowercase_parser
            .get_definition("Lower")
            .unwrap()
            .locomotor_sets
            .len(),
        valid.len()
    );

    let mut parser = IniParser::new();
    let error = parser
        .parse_ini_content(
            "Object Loco\n Locomotor = SET_NOT_A_SET Foo\nEnd\n",
            "bad.ini",
        )
        .expect_err("unknown source locomotor set must fail");
    assert!(error.to_string().contains("invalid Locomotor set token"));
    let mut parser = IniParser::new();
    let error = parser
        .parse_ini_content("Object Loco\n Locomotor =\nEnd\n", "empty.ini")
        .expect_err("missing source locomotor set must fail");
    assert!(error.to_string().contains("missing Locomotor set token"));

    let duplicate =
        "Object Loco\n Locomotor = SET_NORMAL Ground\n Locomotor = SET_NORMAL Wheels\nEnd\n";
    let mut parser = IniParser::new();
    assert!(
        parser
            .parse_ini_content(duplicate, "duplicate.ini")
            .is_err()
    );
    let mut parser = IniParser::new();
    parser
        .parse_ini_content_with_overrides(duplicate, "duplicate_override.ini", true)
        .expect("create overrides replaces duplicate row");
    assert_eq!(
        parser.get_definition("Loco").unwrap().locomotor_sets[0].locomotor_names,
        vec!["Wheels"]
    );
}

#[test]
fn display_name_label_is_kept_for_the_owning_client_to_translate() {
    let ini_content = r#"
Object AmericaInfantryRanger
  DisplayName = OBJECT:AmericaRanger
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "display_name.ini")
        .expect("parse");
    let def = parser.get_definition("AmericaInfantryRanger").unwrap();
    assert_eq!(def.display_name, "OBJECT:AmericaRanger");
    let shown = display_label_text(&def.display_name, |label| {
        assert_eq!(label, "OBJECT:AmericaRanger");
        "Ranger".to_string()
    });
    assert_eq!(shown, "Ranger");
    assert_eq!(display_label_text("USA Ranger", |_| unreachable!()), "USA Ranger");
}

#[test]
fn test_parse_multiple_objects() {
    let ini_content = r#"
Object Unit1
  Type = Infantry
End

Object Unit2
  Type = Vehicle
End

Object Unit3
  Type = Building
End
"#;

    let mut parser = IniParser::new();
    let count = parser.parse_ini_content(ini_content, "test.ini").unwrap();

    assert_eq!(count, 3);
    assert!(parser.get_definition("Unit1").is_some());
    assert!(parser.get_definition("Unit2").is_some());
    assert!(parser.get_definition("Unit3").is_some());
}

#[test]
fn behavior_modules_keep_dock_fields_with_their_own_module() {
    let source = r#"
Object RetailDockProbe
  Behavior = SomeOtherUpdate ModuleTag_01
    Slots = 99
  End
  Behavior = SupplyWarehouseDockUpdate ModuleTag_06
    StartingBoxes = 400
    NumberApproachPositions = 9
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "retail_dock_probe.ini")
        .expect("parse dock probe");
    let definition = parser
        .get_definition("RetailDockProbe")
        .expect("dock probe definition");

    assert_eq!(definition.behavior_modules.len(), 2);
    assert_eq!(
        definition.behavior_modules[0].attribute("Slots"),
        Some("99"),
        "a repeated field belongs to its preceding Behavior block"
    );
    let dock = &definition.behavior_modules[1];
    assert_eq!(dock.class_name, "SupplyWarehouseDockUpdate");
    assert_eq!(dock.module_tag.as_deref(), Some("ModuleTag_06"));
    assert_eq!(dock.attribute("StartingBoxes"), Some("400"));
    assert_eq!(dock.attribute("NumberApproachPositions"), Some("9"));
    assert_eq!(dock.attribute("Slots"), None);
}

#[test]
fn behavior_module_keeps_deploy_style_fields_after_nested_turret() {
    // Retail DeployStyleAIUpdate places its timing and policy fields
    // *after* a nested Turret block.  They must remain attached to the
    // same Behavior rather than being silently discarded at Turret::End.
    let source = r#"
Object DeployStyleProbe
  Behavior = DeployStyleAIUpdate ModuleTag_04
    Turret
      TurretTurnRate = 80
    End
    PackTime = 3333
    UnpackTime = 3333
    ResetTurretBeforePacking = No
    TurretsFunctionOnlyWhenDeployed = Yes
    TurretsMustCenterBeforePacking = Yes
    ManualDeployAnimations = Yes
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "deploy_style_probe.ini")
        .expect("parse deploy-style probe");
    let definition = parser
        .get_definition("DeployStyleProbe")
        .expect("deploy-style definition");
    let module = definition
        .behavior_modules
        .iter()
        .find(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("DeployStyleAIUpdate")
        })
        .expect("DeployStyleAIUpdate module");

    assert_eq!(module.attribute("TurretTurnRate"), Some("80"));
    assert_eq!(module.attribute("PackTime"), Some("3333"));
    assert_eq!(module.attribute("UnpackTime"), Some("3333"));
    assert_eq!(module.attribute("ResetTurretBeforePacking"), Some("No"));
    assert_eq!(
        module.attribute("TurretsFunctionOnlyWhenDeployed"),
        Some("Yes")
    );
    assert_eq!(
        module.attribute("TurretsMustCenterBeforePacking"),
        Some("Yes")
    );
    assert_eq!(module.attribute("ManualDeployAnimations"), Some("Yes"));
}

#[test]
fn test_parse_object_reskin_parent_header() {
    let ini_content = r#"
Object BaseTree
  Type = Structure
  Model = BASETREE
End

ObjectReskin FancyTree BaseTree
  ModelName = FANCYTREE
End
"#;

    let mut parser = IniParser::new();
    let count = parser.parse_ini_content(ini_content, "test.ini").unwrap();

    assert_eq!(count, 2);
    let def = parser.get_definition("FancyTree").unwrap();
    assert_eq!(def.parent_name.as_deref(), Some("BaseTree"));
    assert_eq!(def.model_name.as_deref(), Some("FANCYTREE"));
}

#[test]
fn test_nested_end_does_not_terminate_object() {
    let ini_content = r#"
Object TestStructure
  Draw = W3DModelDraw ModuleTag_01
    ConditionState = NONE
      Model = TESTMODEL
    End
    ConditionState = RUBBLE
      Model = NONE
    End
  End
  KindOf = STRUCTURE SELECTABLE
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 1500
  End
End
"#;

    let mut parser = IniParser::new();
    let count = parser
        .parse_ini_content(ini_content, "test_nested.ini")
        .unwrap();

    assert_eq!(count, 1);
    let def = parser.get_definition("TestStructure").unwrap();
    assert_eq!(def.model_name.as_deref(), Some("TESTMODEL"));
    assert_eq!(def.hit_points, Some(1500.0));
    assert_eq!(
        def.attributes.get("KindOf").map(|s| s.as_str()),
        Some("STRUCTURE SELECTABLE")
    );
}

#[test]
fn prerequisites_block_keeps_and_or_object_lines() {
    let ini_content = r#"
Object GLABlackMarket
  KindOf = STRUCTURE
  Prerequisites
    Object = GLAPalace
  End
  BuildCost = 2500
End
Object AmericaStrategyCenter
  KindOf = STRUCTURE
  Prerequisites
    Object = AmericaWarFactory AmericaAirfield
    Object = AmericaCommandCenter
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "prereq_probe.ini")
        .unwrap();
    let market = parser.get_definition("GLABlackMarket").unwrap();
    assert_eq!(
        market.prerequisite_lines,
        vec![("Object".to_string(), "GLAPalace".to_string())]
    );
    assert_eq!(
        market.attributes.get("BuildCost").map(String::as_str),
        Some("2500")
    );
    assert!(
        !market.attributes.contains_key("Object"),
        "Prerequisites Object must not leak into the lossy attribute map"
    );
    let strategy = parser.get_definition("AmericaStrategyCenter").unwrap();
    assert_eq!(
        strategy.prerequisite_lines,
        vec![
            (
                "Object".to_string(),
                "AmericaWarFactory AmericaAirfield".to_string()
            ),
            ("Object".to_string(), "AmericaCommandCenter".to_string()),
        ]
    );
}

#[test]
fn unknown_source_condition_token_fails_closed_instead_of_selecting_default() {
    let ini_content = r#"
Object UnsupportedConditionProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ProbePristine
    End
    ConditionState = PORT_ONLY_CONDITION
      Model = WouldBeWrongToGuess
    End
  End
End
"#;

    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "unsupported_condition_probe.ini")
        .expect("parse source Draw state table");
    let definition = parser
        .get_definition("UnsupportedConditionProbe")
        .expect("parsed object definition");
    assert_eq!(
        definition.select_primary_model_for_conditions(0),
        AuthoredConditionModelSelection::Unresolved,
        "unsupported source state must not silently disappear during matching"
    );
}

#[test]
fn test_child_object_header_parsing() {
    let ini_content = r#"
ChildObject ChildTemplate ParentTemplate
  Model = CHILDMODEL
End
"#;

    let mut parser = IniParser::new();
    let count = parser.parse_ini_content(ini_content, "child.ini").unwrap();
    assert_eq!(count, 1);
    let def = parser.get_definition("ChildTemplate").unwrap();
    assert_eq!(def.model_name.as_deref(), Some("CHILDMODEL"));
}

#[test]
fn test_modelname_and_draw_parse() {
    let ini_content = r#"
ObjectReskin Bush08 Bush01
  Draw = W3DTreeDraw ModuleTag_01
    ModelName = PTBush08
    TextureName = PTBush01.tga
  End
End
"#;

    let mut parser = IniParser::new();
    let count = parser
        .parse_ini_content(ini_content, "nature_prop.ini")
        .unwrap();
    assert_eq!(count, 1);
    let def = parser.get_definition("Bush08").unwrap();
    assert_eq!(def.model_name.as_deref(), Some("PTBush08"));
    assert_eq!(def.draw_module.as_deref(), Some("W3DTreeDraw ModuleTag_01"));
    assert_eq!(
        def.textures.get("TextureName").map(|s| s.as_str()),
        Some("PTBush01.tga")
    );
    assert!(!def.textures.contains_key("texturename"));
}

#[test]
fn tree_spruce03_object_reskin_uses_modelname_not_object_name() {
    let ini_content = r#"
Object GenericOptTree
  Draw = W3DTreeDraw ModuleTag_01
    ModelName = PTDogwod01
    TextureName = PTDogwod01.tga
  End
End

ObjectReskin TreeSpruce03 GenericOptTree
  Draw = W3DTreeDraw ModuleTag_01
    ModelName = PTXPine03
    TextureName = PTXPine03.tga
  End
End
"#;

    let mut parser = IniParser::new();
    let count = parser
        .parse_ini_content(ini_content, "NatureProp.ini")
        .unwrap();
    assert_eq!(count, 2);
    let def = parser.get_definition("TreeSpruce03").unwrap();
    assert_eq!(def.model_name.as_deref(), Some("PTXPine03"));
    assert_eq!(
        def.select_primary_model_for_conditions(0),
        AuthoredConditionModelSelection::Model("PTXPine03".to_string()),
        "W3DTreeDraw ModelName must be the selectable mesh, not TreeSpruce03"
    );
    let draw_models = def
        .select_draw_models_for_conditions(0)
        .expect("W3DTreeDraw ModelName is selectable Draw state");
    assert_eq!(draw_models.len(), 1);
    assert_eq!(draw_models[0].model_key, "PTXPine03");
}

#[test]
fn test_object_assignment_does_not_start_template() {
    let ini_content = r#"
Object TestStructure
  Behavior = GrantScienceUpgrade ModuleTag_Science
    GrantScience = SCIENCE_Test
    Object = TestHelperObject
  End
End
"#;

    let mut parser = IniParser::new();
    let count = parser
        .parse_ini_content(ini_content, "object_assignment.ini")
        .unwrap();

    assert_eq!(count, 1);
    assert!(parser.get_definition("TestStructure").is_some());
    assert!(parser.get_definition("=").is_none());
}

#[test]
fn parses_each_concrete_weapon_slot_without_overwrite() {
    let ini_content = r#"
Object USA_Ranger
  Type = Infantry
  Weapon = PRIMARY AmericaRangerMachineGun
  Weapon = SECONDARY AmericaRangerFlashBangGrenade
  Weapon = TERTIARY AmericaRangerTertiaryTest
  HitPoints = 120
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "weapon_primary.ini")
        .unwrap();
    let def = parser.get_definition("USA_Ranger").expect("def");
    assert_eq!(
        def.primary_weapon.as_deref(),
        Some("AmericaRangerMachineGun"),
        "PRIMARY must stick when SECONDARY follows"
    );
    assert_eq!(
        def.secondary_weapon.as_deref(),
        Some("AmericaRangerFlashBangGrenade"),
        "SECONDARY must be recorded independently of PRIMARY"
    );
    assert_eq!(
        def.tertiary_weapon.as_deref(),
        Some("AmericaRangerTertiaryTest"),
        "TERTIARY must remain a concrete third slot"
    );
}

#[test]
fn parses_secondary_none_does_not_register() {
    let ini_content = r#"
Object GLA_Scorpion
  Type = Vehicle
  Weapon = PRIMARY ScorpionTankGun
  Weapon = SECONDARY None
  Weapon = TERTIARY None
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "weapon_secondary_none.ini")
        .unwrap();
    let def = parser.get_definition("GLA_Scorpion").expect("def");
    assert_eq!(def.primary_weapon.as_deref(), Some("ScorpionTankGun"));
    assert!(
        def.secondary_weapon.is_none(),
        "SECONDARY None must fail-closed (no name)"
    );
    assert!(
        def.tertiary_weapon.is_none(),
        "TERTIARY None must fail-closed (no name)"
    );
}

#[test]
fn nested_weapon_sets_preserve_the_retail_mine_detail_row_without_flattening_it() {
    let ini_content = r#"
Object AmericaVehicleDozer
  WeaponSet
    Conditions = None
    Weapon = PRIMARY None
  End
  WeaponSet
    Conditions = MINE_CLEARING_DETAIL
    Weapon = PRIMARY DozerMineDisarmingWeapon
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "dozer_mine_weapon_set.ini")
        .expect("parse mine detail WeaponSet");
    let definition = parser
        .get_definition("AmericaVehicleDozer")
        .expect("dozer definition");

    assert_eq!(definition.weapon_sets.len(), 2);
    assert!(definition.base_weapon_name(0).is_none());
    assert_eq!(
        definition.mine_clearing_primary_weapon_name(),
        Some("DozerMineDisarmingWeapon")
    );
    assert!(
        definition.primary_weapon.is_none() && !definition.attributes.contains_key("Weapon"),
        "nested Weapon rows must not overwrite the legacy top-level view"
    );
}

#[test]
fn adjacent_sets_keep_their_fields_and_close_before_the_next_object() {
    let source = r#"
Object First
  ArmorSet
    Conditions = PLAYER_UPGRADE
    Armor = UpgradedArmor
    DamageFX = TankDamage
  End
  WeaponSet
    Conditions = VETERAN
    Weapon = PRIMARY VeteranGun
  End
  Weapon = PRIMARY BaseGun
End
Object Second
  Weapon = PRIMARY OtherGun"#;
    let mut parser = IniParser::new();
    assert_eq!(parser.parse_ini_content(source, "sets.ini").unwrap(), 2);
    let first = parser.get_definition("First").unwrap();
    assert_eq!(first.armor_sets[0].conditions, ["PLAYER_UPGRADE"]);
    assert_eq!(first.armor_sets[0].armor.as_deref(), Some("UpgradedArmor"));
    assert_eq!(first.armor_sets[0].damage_fx.as_deref(), Some("TankDamage"));
    assert_eq!(first.weapon_sets[0].conditions, ["VETERAN"]);
    assert_eq!(
        first.weapon_sets[0].primary_weapon.as_deref(),
        Some("VeteranGun")
    );
    assert_eq!(first.primary_weapon.as_deref(), Some("BaseGun"));
    assert!(!first.attributes.contains_key("Conditions"));
    let second = parser.get_definition("Second").unwrap();
    assert!(second.armor_sets.is_empty() && second.weapon_sets.is_empty());
    assert_eq!(second.primary_weapon.as_deref(), Some("OtherGun"));
}
