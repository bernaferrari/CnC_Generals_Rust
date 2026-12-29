use super::*;

#[test]
fn scud_storm_anthrax_beta_spawns_poison_field_upgraded_large() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        SCUD_POISON_UPGRADED_OBJECT_NAME, SCUD_STORM_POISON_DURATION_FRAMES, ScudStormAnthraxTier,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut scud = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    scud.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLAScudStorm".into(), scud);
    let caster = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let tid = logic
        .special_ops.special_power_strikes
        .spawn_scud_poison_field_with_tier(
            caster,
            Team::GLA,
            Vec3::new(160.0, 0.0, 160.0),
            logic.timing.frame,
            1,
            ScudStormAnthraxTier::AnthraxBeta,
        );
    logic.spawn_anthrax_toxin_field_objects_for_new_fields();
    let field = logic
        .special_ops.special_power_strikes
        .toxin_fields()
        .iter()
        .find(|f| f.id == tid)
        .expect("toxin field");
    assert_eq!(field.object_template, SCUD_POISON_UPGRADED_OBJECT_NAME);
    assert!(ScudStormAnthraxTier::AnthraxBeta.is_upgraded());
    let obj = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.anthrax_toxin_field && o.identity.template_name == SCUD_POISON_UPGRADED_OBJECT_NAME)
        .expect("PoisonFieldUpgradedLarge");
    assert!((obj.active_body_ledger.health.maximum - 120.0).abs() < 0.01);
    let oid = obj.id;
    logic.timing.frame = SCUD_STORM_POISON_DURATION_FRAMES + 5;
    logic.update_anthrax_toxin_field_objects().unwrap();
    assert!(
        logic
            .host_object(oid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn scud_storm_spawns_poison_field_large_object() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        SCUD_POISON_OBJECT_NAME, SCUD_STORM_POISON_DURATION_FRAMES,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut scud = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    scud.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLAScudStorm".into(), scud);
    let caster = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let tid = logic.special_ops.special_power_strikes.spawn_scud_poison_field(
        caster,
        Team::GLA,
        Vec3::new(150.0, 0.0, 150.0),
        logic.timing.frame,
        1,
    );
    logic.spawn_anthrax_toxin_field_objects_for_new_fields();
    let field = logic
        .special_ops.special_power_strikes
        .toxin_fields()
        .iter()
        .find(|f| f.id == tid)
        .expect("toxin field");
    assert_eq!(field.object_template, SCUD_POISON_OBJECT_NAME);
    let obj = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.anthrax_toxin_field && o.identity.template_name == SCUD_POISON_OBJECT_NAME)
        .expect("PoisonFieldLarge object");
    assert_eq!(field.object_id, Some(obj.id));
    let oid = obj.id;
    logic.timing.frame = SCUD_STORM_POISON_DURATION_FRAMES + 5;
    logic.update_anthrax_toxin_field_objects().unwrap();
    assert!(
        logic
            .host_object(oid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn anthrax_bomb_spawns_toxin_field_object() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        ANTHRAX_TOXIN_DURATION_FRAMES, ANTHRAX_TOXIN_OBJECT_NAME,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut scud = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    scud.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLAScudStorm".into(), scud);
    let caster = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let tid = logic.special_ops.special_power_strikes.spawn_toxin_field(
        caster,
        Team::GLA,
        Vec3::new(120.0, 0.0, 120.0),
        logic.timing.frame,
        1,
    );
    logic.spawn_anthrax_toxin_field_objects_for_new_fields();
    assert!(logic.special_ops.special_power_strikes.toxin_objects_spawned() >= 1);
    let obj = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.anthrax_toxin_field)
        .expect("toxin field object");
    assert_eq!(obj.identity.template_name, ANTHRAX_TOXIN_OBJECT_NAME);
    let oid = obj.id;
    let bound = logic
        .special_ops.special_power_strikes
        .toxin_fields()
        .iter()
        .find(|f| f.id == tid)
        .and_then(|f| f.object_id);
    assert_eq!(bound, Some(oid));
    logic.timing.frame = ANTHRAX_TOXIN_DURATION_FRAMES + 5;
    logic.update_anthrax_toxin_field_objects().unwrap();
    assert!(
        logic
            .host_object(oid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn nuclear_missile_spawns_radiation_field_object() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        NUKE_RADIATION_DURATION_FRAMES, NUKE_RADIATION_OBJECT_NAME,
    };
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let caster = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let rid = logic.special_ops.special_power_strikes.spawn_radiation_field(
        caster,
        Team::China,
        Vec3::new(100.0, 0.0, 100.0),
        logic.timing.frame,
        1,
    );
    logic.spawn_nuke_radiation_field_objects_for_new_fields();
    assert!(logic.special_ops.special_power_strikes.radiation_objects_spawned() >= 1);
    let obj = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.nuke_radiation_field)
        .expect("radiation field object");
    assert_eq!(obj.identity.template_name, NUKE_RADIATION_OBJECT_NAME);
    let oid = obj.id;
    let bound = logic
        .special_ops.special_power_strikes
        .radiation_fields()
        .iter()
        .find(|f| f.id == rid)
        .and_then(|f| f.object_id);
    assert_eq!(bound, Some(oid));
    logic.timing.frame = NUKE_RADIATION_DURATION_FRAMES + 5;
    logic.update_nuke_radiation_field_objects().unwrap();
    assert!(
        logic
            .host_object(oid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn live_toxin_tick_damages_landed_aircraft() {
    // Weapon.cpp:1351 excludes only victims that are significantly above
    // terrain; AIRCRAFT KindOf alone must not make a landed aircraft immune.
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    // Enhanced rules harm through the dose in the ground instead.
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    ensure_test_tank_template(&mut logic);
    logic
        .definitions.templates
        .get_mut("TestTank")
        .unwrap()
        .add_kind_of(KindOf::Aircraft);
    let caster = logic
        .create_object("TestTank", Team::GLA, Vec3::new(-1000.0, 0.0, 0.0))
        .unwrap();
    let victim = logic
        .create_object("TestTank", Team::USA, Vec3::ZERO)
        .unwrap();
    logic.special_ops.special_power_strikes.spawn_toxin_field(
        caster,
        Team::GLA,
        Vec3::ZERO,
        logic.timing.frame,
        1,
    );
    let before = logic.objects[&victim].active_body_ledger.health.current;
    logic.update_anthrax_toxin_fields().unwrap();
    let after = logic.objects[&victim].active_body_ledger.health.current;
    assert!(
        after < before,
        "landed aircraft must remain a toxin victim: before={before} after={after}"
    );
    let field_object = logic.special_ops.special_power_strikes.toxin_fields()[0].object_id.unwrap();
    assert_eq!(
        logic.objects[&victim].condition.damage.last_damage_source,
        Some(field_object),
        "even the spawn-frame tick is sourced by the residual field object"
    );
}

#[test]
fn live_radiation_tick_admits_victim_by_bounding_sphere_not_center() {
    use crate::game_logic::HostGeometryType;
    let mut logic = GameLogic::new();
    // Enhanced rules harm through the dose in the ground instead.
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    ensure_test_tank_template(&mut logic);
    {
        let geometry = &mut logic
            .definitions.templates
            .get_mut("TestTank")
            .unwrap()
            .geometry.geometry_info;
        geometry.geom_type = HostGeometryType::Sphere;
        geometry.major_radius = 15.0;
        geometry.minor_radius = 15.0;
        geometry.height = 15.0;
    }
    let caster = logic
        .create_object("TestTank", Team::China, Vec3::new(-1000.0, 0.0, 0.0))
        .unwrap();
    let victim = logic
        .create_object("TestTank", Team::USA, Vec3::new(210.0, 0.0, 0.0))
        .unwrap();
    logic.special_ops.special_power_strikes.spawn_radiation_field(
        caster,
        Team::China,
        Vec3::ZERO,
        logic.timing.frame,
        1,
    );
    let before = logic.objects[&victim].active_body_ledger.health.current;
    logic.update_nuclear_radiation_fields().unwrap();
    let after = logic.objects[&victim].active_body_ledger.health.current;
    assert!(
        after < before,
        "bounding-sphere edge must admit the victim: before={before} after={after}"
    );
    let field_object = logic.special_ops.special_power_strikes.radiation_fields()[0].object_id.unwrap();
    assert_eq!(
        logic.objects[&victim].condition.damage.last_damage_source,
        Some(field_object),
        "even the spawn-frame tick is sourced by the residual field object"
    );
}

#[test]
fn radiation_field_object_carries_cleanup_hazard_kindof_and_hazardous_armor() {
    use crate::game_logic::KindOf;
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::armor::adjust_damage;
    use crate::game_logic::special_power_strikes::NUKE_RADIATION_OBJECT_NAME;
    let mut logic = GameLogic::new();
    let mut definitions = generals_sim::armor::ArmorDefinitions::new();
    definitions.register_template(
        crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR,
        crate::game_logic::armor::hazardous_material_armor_fallback(),
    );
    logic.admit_armor_definitions(std::sync::Arc::new(definitions));
    ensure_test_tank_template(&mut logic);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let caster = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    logic.special_ops.special_power_strikes.spawn_radiation_field(
        caster,
        Team::China,
        Vec3::new(100.0, 0.0, 100.0),
        logic.timing.frame,
        1,
    );
    logic.spawn_nuke_radiation_field_objects_for_new_fields();
    let obj = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.nuke_radiation_field)
        .expect("radiation field object");
    assert!(std::sync::Arc::ptr_eq(
        obj.get_template().body.armor_definitions.as_ref().unwrap(),
        logic.current_armor_definitions().unwrap(),
    ));
    // C++ NukeRadiationFieldWeapon KindOf: the ambulance
    // CleanupHazardUpdate partition scan (CleanupHazardUpdate.cpp:250) only
    // targets KINDOF_CLEANUP_HAZARD objects; INERT/NO_COLLIDE round out retail.
    for kind in [
        KindOf::Immobile,
        KindOf::CleanupHazard,
        KindOf::Inert,
        KindOf::NoCollide,
    ] {
        assert!(obj.is_kind_of(kind), "radiation field missing {kind:?}");
    }
    // C++ HazardousMaterialArmor: HAZARD_CLEANUP 100%, FLAME 0% (flame cannot
    // clean). Pre-fix fallback was StructureArmor (HAZARD_CLEANUP 0%, FLAME 50%).
    assert_eq!(adjust_damage(obj, DamageType::Flame, 100.0), 0.0);
    let cleanup = adjust_damage(obj, DamageType::HazardCleanup, 100.0);
    assert!(
        (cleanup - 100.0).abs() < 0.01,
        "HAZARD_CLEANUP must be 100%, got {cleanup}"
    );
    let tmpl = logic
        .definitions.templates
        .get(NUKE_RADIATION_OBJECT_NAME)
        .expect("synthesized radiation template");
    assert!(
        tmpl.body.armor_sets
            .iter()
            .any(|s| s.armor.as_deref() == Some("HazardousMaterialArmor"))
    );
}

#[test]
fn toxin_field_object_carries_cleanup_hazard_kindof_and_hazardous_armor() {
    use crate::game_logic::KindOf;
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::armor::adjust_damage;
    let mut logic = GameLogic::new();
    let mut definitions = generals_sim::armor::ArmorDefinitions::new();
    definitions.register_template(
        crate::game_logic::armor::HAZARDOUS_MATERIAL_ARMOR,
        crate::game_logic::armor::hazardous_material_armor_fallback(),
    );
    logic.admit_armor_definitions(std::sync::Arc::new(definitions));
    ensure_test_tank_template(&mut logic);
    let mut scud = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    scud.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLAScudStorm".into(), scud);
    let caster = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    logic.special_ops.special_power_strikes.spawn_toxin_field(
        caster,
        Team::GLA,
        Vec3::new(120.0, 0.0, 120.0),
        logic.timing.frame,
        1,
    );
    logic.spawn_anthrax_toxin_field_objects_for_new_fields();
    let obj = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.anthrax_toxin_field)
        .expect("toxin field object");
    for kind in [
        KindOf::Immobile,
        KindOf::CleanupHazard,
        KindOf::Inert,
        KindOf::NoCollide,
    ] {
        assert!(obj.is_kind_of(kind), "toxin field missing {kind:?}");
    }
    assert!(std::sync::Arc::ptr_eq(
        obj.get_template().body.armor_definitions.as_ref().unwrap(),
        logic.current_armor_definitions().unwrap(),
    ));
    // C++ HazardousMaterialArmor: flame cannot clean poison fields either.
    assert_eq!(adjust_damage(obj, DamageType::Flame, 100.0), 0.0);
    let cleanup = adjust_damage(obj, DamageType::HazardCleanup, 100.0);
    assert!(
        (cleanup - 100.0).abs() < 0.01,
        "HAZARD_CLEANUP must be 100%, got {cleanup}"
    );
}
