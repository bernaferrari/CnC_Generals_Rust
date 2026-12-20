use super::test_support::*;
use super::*;
use crate::modules::ContainModuleInterfaceExt;
use crate::object::behavior::FloatUpdate;
use crate::object::draw::W3DDebrisDraw;
use crate::object::drawable::{Drawable, DrawableArcExt, DrawableExt};
use generals_sim::object_creation_list::AnimSet;

#[test]
fn floating_disposition_enables_float_update_if_present() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_float: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("FloatingCrate");
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::FLOATING);
    let pos = Coord3D::new(0.0, 0.0, 0.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created floating object");
    let obj = created.read().unwrap();
    let enabled = obj
        .with_update_behavior_downcast::<FloatUpdate, _, _>("FloatUpdate", |fu| fu.is_enabled())
        .expect("FloatUpdate attached");
    assert!(enabled);
}

#[test]
fn fade_in_path_does_not_panic_and_fades_drawable() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_drawable: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("FadeUnit");
    nugget.fade_in = true;
    nugget.fade_frames = 15;
    nugget.fade_sound_name = "TestFadeSound".to_string();
    let pos = Coord3D::new(1.0, 2.0, 3.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created fade object");
    let obj = created.read().unwrap();
    let drawable = obj.get_drawable().expect("drawable attached");
    let draw = drawable.read().unwrap();
    assert_eq!(draw.fading_mode(), Drawable::FADING_IN);
    assert_eq!(draw.time_to_fade(), 15);
}

#[test]
fn extra_friction_is_applied_on_send_it_out() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_physics: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("FrictionChunk");
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::SEND_IT_OUT);
    nugget.extra_friction = -0.25;
    nugget.disposition_intensity = 1.0;
    let pos = Coord3D::new(0.0, 0.0, 0.0);
    assert!(
        nugget
            .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
            .is_some()
    );
    assert!((*factory.extra_friction.lock().unwrap() + 0.25).abs() < f32::EPSILON);
}

#[test]
fn on_ground_aligned_non_ground_layer_adds_one_z() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let terrain = LayeredTerrain {
        layer: PathfindLayerEnum::Bridge1,
        height: 40.0,
    };
    let ctx = test_ctx_with_terrain(&factory, &terrain);
    let mut nugget = object_nugget("BridgeCrate");
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::ON_GROUND_ALIGNED);
    let pos = Coord3D::new(8.0, 9.0, 0.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created layered object");
    let z = created.read().unwrap().get_position().z;
    assert!(
        (z - 41.0).abs() < 1e-4,
        "C++ ON_GROUND_ALIGNED adds +1.0 on non-ground layers, got {z}"
    );
    assert_eq!(
        created.read().unwrap().get_layer(),
        PathfindLayerEnum::Bridge1
    );
}

#[test]
fn dies_on_bad_land_water_uses_death_flooded_not_generic_kill() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    // CPP ActiveBody.cpp547: frame0's previous-frame value equals the
    // constructor timestamp sentinel; exercise a real runtime damage frame.
    let _frame = crate::system::game_logic::enter_update_frame(1);
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        register: true,
        ..FactoryOptions::default()
    });
    let terrain = UnderwaterTerrain { water_z: 20.0 };
    let ctx = test_ctx_with_terrain(&factory, &terrain);
    let mut nugget = object_nugget("DrowningScout");
    nugget.dies_on_bad_land = true;
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let pos = Coord3D::new(15.0, 15.0, 5.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created drowning object");
    let obj = created.read().unwrap();
    let last = obj
        .get_last_damage_info()
        .expect("water path must attempt_damage, not skip");
    assert_eq!(last.input.damage_type, crate::damage::DamageType::Water);
    assert_eq!(last.input.death_type, crate::damage::DeathType::Flooded);
    assert_eq!(
        obj.get_last_death_type(),
        Some(crate::damage::DeathType::Flooded)
    );
}

#[test]
fn contain_inside_without_contain_module_destroys_object() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        register_logic: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("StillbornPassenger");
    nugget.contain_inside_source_object = true;
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let source = source_with_optional_contain(None, false);
    let pos = *source.get_position();
    let created = nugget
        .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
        .expect("C++ still returns the object after destroyObject");
    assert!(
        created.read().unwrap().is_destroyed(),
        "no contain module must stillborn the created object"
    );
}

#[test]
fn contain_inside_valid_container_contains_and_hides_when_source_hidden() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_drawable: true,
        register_logic: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("HiddenPassenger");
    nugget.contain_inside_source_object = true;
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let source = source_with_optional_contain(Some(true), true);
    let pos = *source.get_position();
    let created = nugget
        .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
        .expect("created contained object");
    let obj = created.read().unwrap();
    assert!(
        !obj.is_destroyed(),
        "valid container must not destroy the created object"
    );
    let contain = source.get_contain().expect("test contain attached");
    assert_eq!(contain.get_contained_count(), 1);
    assert_eq!(contain.get_contained_objects(), vec![obj.get_id()]);
    let drawable = obj.get_drawable().expect("created drawable");
    assert!(
        drawable.is_drawable_effectively_hidden(),
        "C++ hides the new drawable when the source drawable is effectively hidden"
    );
}

#[test]
fn contain_inside_invalid_capacity_destroys_object() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        register_logic: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("OverflowPassenger");
    nugget.contain_inside_source_object = true;
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let source = source_with_optional_contain(Some(false), false);
    let pos = *source.get_position();
    let created = nugget
        .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
        .expect("C++ still returns the object after destroyObject");
    assert!(
        created.read().unwrap().is_destroyed(),
        "invalid isValidContainerFor must stillborn the created object"
    );
    let contain = source.get_contain().expect("test contain attached");
    assert_eq!(contain.get_contained_count(), 0);
}

#[test]
fn dies_on_bad_land_missing_pathfind_cell_treated_as_impassable_kills() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    use generals_sim::pathfinding::PathfindCellType;
    // Default the_ai pathfinder is a 1000x1000 Clear grid; negative cells are absent.
    let pos = Coord3D::new(-50.0, -50.0, 5.0);
    assert_eq!(
        super::pathfind_cell_type_at(&pos, PathfindLayerEnum::Ground),
        PathfindCellType::Impassable,
        "C++ missing PathfindCell is CELL_IMPASSABLE"
    );
    let factory = TestFactory::new(FactoryOptions {
        register: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("ImpassableScout");
    nugget.dies_on_bad_land = true;
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created object on missing pathfind cell");
    let obj = created.read().unwrap();
    assert!(
        obj.is_effectively_dead() || obj.is_destroyed(),
        "C++ missing PathfindCell is CELL_IMPASSABLE and kill()s the object"
    );
}

#[test]
fn like_existing_structure_calls_flatten() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        kind_of_structure: true,
        ..FactoryOptions::default()
    });
    let terrain = SpyFlattenTerrain {
        flatten_count: std::sync::atomic::AtomicUsize::new(0),
    };
    let ctx = test_ctx_with_terrain(&factory, &terrain);
    let mut nugget = object_nugget("SneakAttackBunker");
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let pos = Coord3D::new(30.0, 40.0, 7.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created structure");
    assert_eq!(
        terrain
            .flatten_count
            .load(std::sync::atomic::Ordering::SeqCst),
        1,
        "LIKE_EXISTING KINDOF_STRUCTURE must flatten terrain"
    );
    let z = created.read().unwrap().get_position().z;
    assert!(
        (z - 12.0).abs() < 1e-4,
        "flatten path restamps z to ground height, got {z}"
    );
    assert!(created.read().unwrap().is_kind_of(KindOf::Structure));
}

#[test]
fn debris_set_model_name_called_when_not_name_are_objects() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_debris_draw: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = debris_nugget("EXRockChunk");
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    nugget.anim_sets.push(AnimSet {
        anim_initial: "AnimInit".to_string(),
        anim_flying: "AnimFly".to_string(),
        anim_final: "AnimLand".to_string(),
    });
    nugget.shadow_type = crate::common::SHADOW_DECAL;
    let pos = Coord3D::new(2.0, 3.0, 4.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created debris");
    let obj = created.read().unwrap();
    let drawable = obj.get_drawable().expect("drawable");
    let draw = drawable.read().unwrap();
    draw.module_by_name(&AsciiString::from("W3DDebrisDraw"))
        .expect("W3DDebrisDraw attached")
        .with_module_downcast::<W3DDebrisDraw, _, _>(|module| {
            assert_eq!(module.model_name().as_str(), "EXRockChunk");
            assert_eq!(module.anim_initial().as_str(), "AnimInit");
            assert_eq!(module.anim_flying().as_str(), "AnimFly");
            assert_eq!(module.anim_final().as_str(), "AnimLand");
        })
        .expect("downcast W3DDebrisDraw");
}

#[test]
fn inherit_veterancy_skips_when_created_tracker_is_not_trainable() {
    // C++ ObjectCreationList.cpp:996 isTrainable gate.
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_experience: true,
        trainable: false,
        register: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("EjectedPilot");
    nugget.inherit_veterancy = true;
    let mut source = Object::new_test(70_100, 100.0);
    source.attach_experience_tracker_for_test(true);
    let required_100: [i32; 4] = std::array::from_fn(|level| {
        source.get_template().get_experience_required(level)
    });
    source
        .with_experience_tracker_mut(|tracker| {
            tracker.set_veterancy_level_with_requirements(VeterancyLevel::Elite, &required_100);
        })
        .expect("source must carry the attached tracker");
    source.set_name(AsciiString::from("NamedPilot"));
    let pos = *source.get_position();
    let created = nugget
        .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
        .expect("created");
    let obj = created.read().unwrap();
    let level = obj
        .with_experience_tracker(|tracker| tracker.get_veterancy_level())
        .expect("created object must have an experience tracker");
    assert_eq!(level, VeterancyLevel::Regular);
    assert!(obj.get_name().is_empty());
}

#[test]
fn inherit_veterancy_sets_rank_and_transfers_script_name() {
    // C++ ObjectCreationList.cpp:996-1005 isTrainable + transferObjectName.
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_experience: true,
        trainable: true,
        register: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("EjectedPilot");
    nugget.inherit_veterancy = true;
    let mut source = Object::new_test(70_101, 100.0);
    source.attach_experience_tracker_for_test(true);
    let required_101: [i32; 4] = std::array::from_fn(|level| {
        source.get_template().get_experience_required(level)
    });
    source
        .with_experience_tracker_mut(|tracker| {
            tracker.set_veterancy_level_with_requirements(VeterancyLevel::Elite, &required_101);
        })
        .expect("source must carry the attached tracker");
    source.set_name(AsciiString::from("NamedPilot"));
    let pos = *source.get_position();
    let created = nugget
        .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
        .expect("created");
    let obj = created.read().unwrap();
    let level = obj
        .with_experience_tracker(|tracker| tracker.get_veterancy_level())
        .expect("created object must have an experience tracker");
    assert_eq!(level, VeterancyLevel::Elite);
    assert_eq!(obj.get_name().as_str(), "NamedPilot");
    assert_eq!(
        crate::scripting::engine::get_named_object_tracker()
            .get_object_id("NamedPilot")
            .expect("script name lookup"),
        Some(obj.get_id())
    );
}
