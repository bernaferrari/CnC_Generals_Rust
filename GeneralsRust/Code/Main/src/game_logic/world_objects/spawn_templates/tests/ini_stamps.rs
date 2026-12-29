use super::*;

#[test]
fn ini_crusher_crushable_levels_stamp_live_objects() {
    // C++ ThingTemplate.cpp:226-227 parseUnsignedByte CrusherLevel/CrushableLevel.
    // C++ Object.cpp:1156-1164 getCrusherLevel/getCrushableLevel from template.
    // C++ Object.cpp:1146 crush when crusherLevel > crushableLevel.
    // C++ ToppleUpdate.cpp:352 / W3DTreeBuffer.cpp:1179 crusher_level > 1.
    let mut car_def = ObjectDefinition::new("CivilianCar01".to_string());
    car_def
        .attributes
        .insert("CrushableLevel".to_string(), "1".to_string());
    car_def
        .attributes
        .insert("KindOf".to_string(), "VEHICLE".to_string());

    let mut tank_def = ObjectDefinition::new("AmericaTankCrusader".to_string());
    tank_def
        .attributes
        .insert("CrusherLevel".to_string(), "2".to_string());
    tank_def
        .attributes
        .insert("CrushableLevel".to_string(), "2".to_string());
    tank_def
        .attributes
        .insert("KindOf".to_string(), "VEHICLE".to_string());

    let mut overlord_def = ObjectDefinition::new("ChinaTankOverlord".to_string());
    overlord_def
        .attributes
        .insert("CrusherLevel".to_string(), "3".to_string());
    overlord_def
        .attributes
        .insert("CrushableLevel".to_string(), "3".to_string());
    overlord_def
        .attributes
        .insert("KindOf".to_string(), "VEHICLE".to_string());

    let mut prop_def = ObjectDefinition::new("TreeOak".to_string());
    prop_def
        .attributes
        .insert("CrushableLevel".to_string(), "1".to_string());

    let car_t = GameLogic::build_template_from_object_definition("CivilianCar01", &car_def, None);
    let tank_t =
        GameLogic::build_template_from_object_definition("AmericaTankCrusader", &tank_def, None);
    let ov_t =
        GameLogic::build_template_from_object_definition("ChinaTankOverlord", &overlord_def, None);
    let prop_t = GameLogic::build_template_from_object_definition("TreeOak", &prop_def, None);

    assert_eq!(car_t.physics.crusher_level, 0);
    assert_eq!(car_t.physics.crushable_level, 1);
    assert_eq!(tank_t.physics.crusher_level, 2);
    assert_eq!(tank_t.physics.crushable_level, 2);
    assert_eq!(ov_t.physics.crusher_level, 3);
    assert_eq!(ov_t.physics.crushable_level, 3);
    assert_eq!(prop_t.physics.crushable_level, 1);

    let car = Object::new(car_t, ObjectId(1), Team::Neutral);
    let tank = Object::new(tank_t, ObjectId(2), Team::USA);
    let ov = Object::new(ov_t, ObjectId(3), Team::China);
    let prop = Object::new(prop_t, ObjectId(4), Team::Neutral);

    assert_eq!(car.motion.collision.crushable_level, 1);
    assert_eq!(car.motion.collision.crusher_level, 0);
    assert_eq!(tank.motion.collision.crusher_level, 2);
    assert_eq!(ov.motion.collision.crusher_level, 3);
    assert_eq!(prop.motion.collision.crushable_level, 1);
    assert!(ov.motion.collision.crusher_level > tank.motion.collision.crusher_level);

    use crate::game_logic::host_partition_collision_physics_residual::can_crush_only_residual;
    assert!(
        can_crush_only_residual(tank.motion.collision.crusher_level, car.motion.collision.crushable_level, false, false),
        "tank CrusherLevel 2 must crush car CrushableLevel 1"
    );
    assert!(
        can_crush_only_residual(tank.motion.collision.crusher_level, prop.motion.collision.crushable_level, false, false),
        "tank must crush props"
    );
    assert!(
        can_crush_only_residual(ov.motion.collision.crusher_level, tank.motion.collision.crushable_level, false, false),
        "Overlord 3 must crush tank 2"
    );
    assert!(!can_crush_only_residual(
        tank.motion.collision.crusher_level,
        ov.motion.collision.crushable_level,
        false,
        false
    ));
    assert!(!crate::game_logic::host_topple::crusher_can_topple(1));
    assert!(crate::game_logic::host_topple::crusher_can_topple(
        tank.motion.collision.crusher_level
    ));
    assert!(crate::game_logic::host_topple::crusher_can_topple(
        ov.motion.collision.crusher_level
    ));

    // KindOf Vehicle must not invent CrusherLevel=1 (pre-fix physics_motion.rs:113).
    let mut bare = ThingTemplate::new("BareCar");
    bare.add_kind_of(KindOf::Vehicle);
    let bare_obj = Object::new(bare, ObjectId(5), Team::Neutral);
    assert_eq!(bare_obj.motion.collision.crusher_level, 0);
    assert_eq!(bare_obj.motion.collision.crushable_level, 255);
}

#[test]
fn ini_geometry_stamps_live_template_not_kind_radii() {
    // C++ ThingTemplate.cpp:201-205 / Geometry.cpp:26-58 parse Geometry*.
    // Retail AmericaTankBattleMaster: BOX 13 / 9 / 10, IsSmall Yes.
    let mut def = ObjectDefinition::new("AmericaTankBattleMaster".to_string());
    def.attributes.insert(
        "KindOf".to_string(),
        "VEHICLE SELECTABLE CAN_ATTACK".to_string(),
    );
    def.attributes
        .insert("Geometry".to_string(), "BOX".to_string());
    def.attributes
        .insert("GeometryMajorRadius".to_string(), "13.0".to_string());
    def.attributes
        .insert("GeometryMinorRadius".to_string(), "9.0".to_string());
    def.attributes
        .insert("GeometryHeight".to_string(), "10.0".to_string());
    def.attributes
        .insert("GeometryIsSmall".to_string(), "Yes".to_string());
    def.attributes
        .insert("StructureRubbleHeight".to_string(), "8".to_string());

    let template =
        GameLogic::build_template_from_object_definition("AmericaTankBattleMaster", &def, None);
    assert!(template.geometry.geometry_info.authored);
    assert_eq!(
        template.geometry.geometry_info.geom_type,
        crate::game_logic::HostGeometryType::Box
    );
    assert!((template.geometry.geometry_info.major_radius - 13.0).abs() < 1e-4);
    assert!((template.geometry.geometry_info.minor_radius - 9.0).abs() < 1e-4);
    assert!((template.geometry.geometry_info.height - 10.0).abs() < 1e-4);
    assert!(template.geometry.geometry_info.is_small);
    assert_eq!(template.destruction.structure_rubble_height, 8);

    let obj = Object::new(template, ObjectId(1), Team::USA);
    let expected_circle = 13.0f32.hypot(9.0);
    assert!(
        (obj.display.selection_radius - expected_circle).abs() < 1e-4,
        "selection must be bounding circle {}, not Vehicle 15; got {}",
        expected_circle,
        obj.display.selection_radius
    );
    assert!((obj.thing().geometry.radius - expected_circle).abs() < 1e-4);
    assert!((obj.thing().geometry.bounds_max.x - 13.0).abs() < 1e-4);
    assert!((obj.thing().geometry.bounds_max.z - 9.0).abs() < 1e-4);
    assert!((obj.thing().geometry.bounds_max.y - 10.0).abs() < 1e-4);

    // Unknown Geometry token fails closed (keeps default SPHERE).
    let mut bad = ObjectDefinition::new("BogusGeom".to_string());
    bad.attributes
        .insert("Geometry".to_string(), "PYRAMID".to_string());
    let bare = GameLogic::build_template_from_object_definition("BogusGeom", &bad, None);
    assert!(!bare.geometry.geometry_info.authored);
    assert_eq!(
        bare.geometry.geometry_info.geom_type,
        crate::game_logic::HostGeometryType::Sphere
    );
}

#[test]
fn ini_shroud_reveal_to_all_range_and_kindofs() {
    let mut def = ObjectDefinition::new("AmericaStrategyCenter".to_string());
    def.attributes
        .insert("ShroudRevealToAllRange".to_string(), "50.0".to_string());
    def.attributes.insert(
        "KindOf".to_string(),
        "STRUCTURE REVEAL_TO_ALL ALWAYS_VISIBLE".to_string(),
    );
    let template =
        GameLogic::build_template_from_object_definition("AmericaStrategyCenter", &def, None);
    assert!((template.vision.shroud_reveal_to_all_range - 50.0).abs() < 1e-4);
    assert!(template.vision.reveal_to_all);
    assert!(template.vision.always_visible);
}

#[test]
fn omitted_experience_value_defaults_to_zero_not_invented_50_100() {
    let tree = GameLogic::build_template_from_object_definition(
        "Tree",
        &ObjectDefinition::new("Tree".to_string()),
        None,
    );
    assert_eq!(tree.veterancy.experience_value, 0.0);
    assert_eq!(tree.veterancy.experience_values, [0.0; 4]);

    let mut structure = ObjectDefinition::new("CivilianBuilding".to_string());
    structure
        .attributes
        .insert("KindOf".to_string(), "STRUCTURE".to_string());
    let structure =
        GameLogic::build_template_from_object_definition("CivilianBuilding", &structure, None);
    assert_eq!(structure.veterancy.experience_value, 0.0);
    assert_eq!(structure.veterancy.experience_values, [0.0; 4]);

    let mut authored = ObjectDefinition::new("AmericaInfantryRanger".to_string());
    authored
        .attributes
        .insert("ExperienceValue".to_string(), "20 20 40 60".to_string());
    let authored =
        GameLogic::build_template_from_object_definition("AmericaInfantryRanger", &authored, None);
    assert_eq!(authored.veterancy.experience_value, 20.0);
    assert_eq!(authored.veterancy.experience_values, [20.0, 20.0, 40.0, 60.0]);
}

#[test]
fn omitted_vision_range_defaults_to_zero_not_150() {
    let tree = GameLogic::build_template_from_object_definition(
        "Tree",
        &ObjectDefinition::new("Tree".to_string()),
        None,
    );
    assert_eq!(tree.vision.sight_range, 0.0);

    let mut authored = ObjectDefinition::new("AmericaInfantryRanger".to_string());
    authored
        .attributes
        .insert("VisionRange".to_string(), "150.0".to_string());
    let authored =
        GameLogic::build_template_from_object_definition("AmericaInfantryRanger", &authored, None);
    assert!((authored.vision.sight_range - 150.0).abs() < 1e-4);

    let mut zero = ObjectDefinition::new("Prop".to_string());
    zero.attributes
        .insert("VisionRange".to_string(), "0".to_string());
    let zero = GameLogic::build_template_from_object_definition("Prop", &zero, None);
    assert_eq!(zero.vision.sight_range, 0.0);
}

#[test]
fn veterancy_tables_keep_rank_offsets_and_per_level_skill_fallbacks() {
    use crate::game_logic::VeterancyLevel::{Elite, Heroic, Rookie, Veteran};

    // The full INI table starts at Rookie. A compact threshold list starts
    // at Veteran, and a short reward list repeats the Rookie value.
    for (required, rewards, expected) in [
        ("0 35 90 180", "10 20 30 40", [10., 20., 30., 40.]),
        ("35 90 180", "10 20", [10., 20., 10., 10.]),
    ] {
        let mut def = ObjectDefinition::new("VeterancyProbe".into());
        def.attributes
            .insert("ExperienceRequired".into(), required.into());
        def.attributes
            .insert("ExperienceValue".into(), rewards.into());
        def.attributes
            .insert("SkillPointValue".into(), "0 USE_EXP_VALUE -999 77".into());
        let template = GameLogic::build_template_from_object_definition_with_receiving(
            &def.name, &def, None, None, None,
        )
        .unwrap();

        let levels = [Rookie, Veteran, Elite, Heroic];
        assert_eq!(template.veterancy.veterancy_xp_thresholds, [35., 90., 180.]);
        assert_eq!(
            levels.map(|level| template.experience_value_for_level(level)),
            expected
        );
        assert_eq!(
            levels.map(|level| template.skill_point_value_for_level(level)),
            [0, 20, expected[2] as i32, 77]
        );
    }
}

#[test]
fn explicit_zero_shroud_ranges_override_vision_fallback() {
    let mut world = GameLogic::new();
    admit_fixture_source(
        &mut world,
        "VisionRanges.ini",
        r#"
Object InheritVision
  KindOf = VEHICLE
  VisionRange = 125
End
Object DisabledShroud
  KindOf = VEHICLE
  VisionRange = 125
  ShroudClearingRange = 0
  ShroudRevealToAllRange = 0
End
Object IndependentShroud
  KindOf = VEHICLE
  VisionRange = 0
  ShroudClearingRange = 75
End
"#,
        &["InheritVision", "DisabledShroud", "IndependentShroud"],
    );
    let templates = &world.definitions.templates;
    let inherited = &templates["InheritVision"];
    assert_eq!(inherited.resolved_shroud_clearing_range(), 125.);
    assert_eq!(inherited.vision.shroud_reveal_to_all_range, -1.);
    let disabled = &templates["DisabledShroud"];
    assert_eq!(disabled.vision.sight_range, 125.);
    assert_eq!(disabled.resolved_shroud_clearing_range(), 0.);
    assert_eq!(disabled.vision.shroud_reveal_to_all_range, 0.);
    let independent = &templates["IndependentShroud"];
    assert_eq!(independent.vision.sight_range, 0.);
    assert_eq!(independent.resolved_shroud_clearing_range(), 75.);
}

#[test]
fn fallible_template_builders_validate_unsigned_refund_values() {
    for value in ["65535", "65536", "-1", "12.5", "invalid"] {
        let mut def = ObjectDefinition::new("RefundProbe".into());
        def.attributes.insert("RefundValue".into(), value.into());
        let def = std::sync::Arc::new(def);
        for result in [
            GameLogic::build_template_from_object_definition_with_receiving(
                &def.name, &def, None, None, None,
            ),
            GameLogic::build_template_from_object_definition_arc_with_receiving(
                &def.name, &def, None, None, None,
            ),
        ] {
            if value == "65535" {
                assert_eq!(result.unwrap().construction.refund_value, u16::MAX);
            } else {
                let error = result.expect_err("invalid RefundValue must reject the template");
                assert!(
                    error.contains("RefundProbe") && error.contains("RefundValue"),
                    "{value}: {error}"
                );
            }
        }
    }
}

#[test]
fn omitted_threat_value_defaults_to_zero_not_build_cost() {
    let mut costly = ObjectDefinition::new("AmericaWarFactory".to_string());
    costly
        .attributes
        .insert("BuildCost".to_string(), "2000".to_string());
    let costly =
        GameLogic::build_template_from_object_definition("AmericaWarFactory", &costly, None);
    assert_eq!(costly.construction.threat_value, 0);
    assert_eq!(costly.construction.build_cost.supplies, 2000);

    let mut authored = ObjectDefinition::new("AmericaInfantryRanger".to_string());
    authored
        .attributes
        .insert("ThreatValue".to_string(), "1".to_string());
    authored
        .attributes
        .insert("BuildCost".to_string(), "225".to_string());
    let authored =
        GameLogic::build_template_from_object_definition("AmericaInfantryRanger", &authored, None);
    assert_eq!(authored.construction.threat_value, 1);
    assert_eq!(authored.construction.build_cost.supplies, 225);

    let mut zero = ObjectDefinition::new("Prop".to_string());
    zero.attributes
        .insert("ThreatValue".to_string(), "0".to_string());
    let zero = GameLogic::build_template_from_object_definition("Prop", &zero, None);
    assert_eq!(zero.construction.threat_value, 0);
}

#[test]
fn passengers_in_turret_is_admitted_per_receiving_world() {
    const TEMPLATE: &str = r#"
Object ProbeTurretContain
  KindOf = STRUCTURE SELECTABLE
  Behavior = HealContain ModuleTag_Contain
    ContainMax = 4
    PassengersInTurret = Yes
  End
End
"#;
    let mut turret_world = GameLogic::new();
    admit_fixture_source(
        &mut turret_world,
        "turret_world.ini",
        TEMPLATE,
        &["ProbeTurretContain"],
    );

    let mut chassis_world = GameLogic::new();
    admit_fixture_source(
        &mut chassis_world,
        "chassis_world.ini",
        &TEMPLATE.replace("PassengersInTurret = Yes", "PassengersInTurret = No"),
        &["ProbeTurretContain"],
    );

    assert!(
        turret_world.definitions.templates["ProbeTurretContain"]
            .transport.contain_module
            .passengers_in_turret
    );
    assert!(
        !chassis_world.definitions.templates["ProbeTurretContain"]
            .transport.contain_module
            .passengers_in_turret
    );
    assert!(turret_world.definitions.object_content.receiving_module_content.is_some());
    assert!(chassis_world.definitions.object_content.receiving_module_content.is_some());
}
