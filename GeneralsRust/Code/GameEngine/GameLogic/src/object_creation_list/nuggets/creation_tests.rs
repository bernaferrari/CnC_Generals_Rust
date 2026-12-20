use super::test_support::*;
use super::*;
use crate::modules::ContainModuleInterfaceExt;
use crate::object::behavior::{FloatUpdate, LifetimeUpdate};
use crate::object::drawable::{Drawable, DrawableExt};
use crate::object_creation_list::store::{
    ObjectCreationList, get_object_creation_list_store, load_object_creation_lists_from_str,
};
use generals_sim::object_creation_list::calc_random_force_xyz;

#[test]
fn calc_random_force_xyz_matches_cpp_identity_and_up_pitch() {
    let flat = calc_random_force_xyz(0.0, 0.0, 10.0);
    assert!((flat.x - 10.0).abs() < 1e-5);
    assert!(flat.y.abs() < 1e-5);
    assert!(flat.z.abs() < 1e-5);

    let up = calc_random_force_xyz(0.0, std::f32::consts::FRAC_PI_2, 10.0);
    assert!(up.x.abs() < 1e-4);
    assert!(up.y.abs() < 1e-4);
    assert!((up.z - 10.0).abs() < 1e-4);
}

#[test]
fn create_uses_neutral_player_team_when_source_is_missing() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let nugget = object_nugget("AmericaInfantryRanger");
    let pos = Coord3D::new(10.0, 20.0, 0.0);
    let created = nugget.create_with_angle(&ctx, None, &pos, &pos, 0.0, 0);
    assert!(
        created.is_some(),
        "C++ still creates via Neutral default team"
    );
    assert_eq!(factory.created.lock().unwrap().len(), 1);
}

#[test]
fn canonical_team_is_unlocked_for_container_and_passenger_creation() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    let team = ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_contain: true,
        ..FactoryOptions::default()
    });
    let mut nugget = object_nugget("OclPassenger");
    nugget.put_in_container = "OclContainer".into();
    nugget.debris_to_generate = 2;
    let pos = Coord3D::new(10.0, 20.0, 0.0);
    let first = nugget
        .create_with_angle(&test_ctx(&factory), None, &pos, &pos, 0.0, 0)
        .expect("first created object is the container (CPP1320)");
    let created = factory.created.lock().unwrap();
    assert_eq!(
        created.len(),
        3,
        "container is created before both passengers"
    );
    for object in created.iter() {
        let assigned = object.read().unwrap().get_team().expect("admitted team");
        assert!(
            Arc::ptr_eq(&assigned, &team),
            "preserve canonical team identity"
        );
    }
    assert!(Arc::ptr_eq(&first, &created[0]));
    let passenger_ids: Vec<_> = created[1..]
        .iter()
        .map(|object| object.read().unwrap().get_id())
        .collect();
    assert_eq!(
        created[0]
            .read()
            .unwrap()
            .get_contain()
            .expect("container interface")
            .get_contained_objects(),
        passenger_ids
    );
}

#[test]
fn requires_live_player_returns_none_when_source_is_missing() {
    // C++ ObjectCreationList.cpp:1298-1299 — missing sourceObj is NULL.
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("UsefulPilot");
    nugget.requires_live_player = true;
    let pos = Coord3D::new(0.0, 0.0, 0.0);
    assert!(
        nugget
            .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
            .is_none()
    );
    assert!(factory.created.lock().unwrap().is_empty());
}

#[test]
fn requires_live_player_returns_none_when_controlling_player_is_missing() {
    // C++ ObjectCreationList.cpp:1298-1299 — source without getControllingPlayer().
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("UsefulPilot");
    nugget.requires_live_player = true;
    let source = Object::new_test(70_010, 100.0);
    let pos = *source.get_position();
    assert!(
        nugget
            .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
            .is_none()
    );
    assert!(factory.created.lock().unwrap().is_empty());
}

#[test]
fn requires_live_player_returns_none_when_player_is_inactive() {
    // C++ ObjectCreationList.cpp:1298-1299 — !isPlayerActive().
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let dummy = register_dummy_for_team_control();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("UsefulPilot");
    nugget.requires_live_player = true;
    let source = source_with_live_player(true);
    assert!(
        source.with_controlling_player(|_| ()).is_some(),
        "test setup must attach a controlling player"
    );
    let pos = *source.get_position();
    assert!(
        nugget
            .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
            .is_none()
    );
    assert!(factory.created.lock().unwrap().is_empty());
    crate::object::registry::OBJECT_REGISTRY.unregister_object(dummy);
}

#[test]
fn requires_live_player_creates_when_player_is_active() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let dummy = register_dummy_for_team_control();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("UsefulPilot");
    nugget.requires_live_player = true;
    let source = source_with_live_player(false);
    let pos = *source.get_position();
    assert!(
        nugget
            .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
            .is_some()
    );
    assert_eq!(factory.created.lock().unwrap().len(), 1);
    crate::object::registry::OBJECT_REGISTRY.unregister_object(dummy);
}

#[test]
fn create_internal_still_runs_later_nuggets_when_one_needs_live_player() {
    // C++ ObjectCreationList.cpp:1524-1534 createInternal runs every nugget.
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut gated = object_nugget("DeadPilot");
    gated.requires_live_player = true;
    let live = object_nugget("FireFieldSmall");
    let mut ocl = ObjectCreationList::new();
    ocl.add_nugget(Arc::new(gated));
    ocl.add_nugget(Arc::new(live));
    let pos = Coord3D::new(1.0, 2.0, 0.0);
    // Lists require a source (CPP1524); this ownerless source still rejects
    // the RequiresLivePlayer nugget while allowing the later ungated one.
    let source = Object::new_test(70_011, 100.0);
    assert!(source.get_controlling_player().is_none());
    let created = ocl.create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0);
    assert!(
        created.is_some(),
        "later CreateObject must still run after RequiresLivePlayer rejects the ownerless source"
    );
    assert_eq!(factory.created.lock().unwrap().len(), 1);
}

#[test]
fn generic_debris_is_skipped_when_lod_is_debris_skipped() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    crate::helpers::TheGameLODManager::set_dynamic_debris_skip_mask(7);
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let nugget = debris_nugget("wreckage.w3d");
    let pos = Coord3D::new(0.0, 0.0, 0.0);
    let created = nugget.create_with_angle(&ctx, None, &pos, &pos, 0.0, 0);
    crate::helpers::TheGameLODManager::set_dynamic_debris_skip_mask(0);
    assert!(created.is_none());
    assert!(factory.created.lock().unwrap().is_empty());
}

#[test]
fn lifetime_override_is_applied_when_module_exists() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions {
        attach_lifetime: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("TimedCrate");
    nugget.min_frames = 100;
    nugget.max_frames = 200;
    let pos = Coord3D::new(0.0, 0.0, 0.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 45)
        .expect("created lifetime object");
    let die_frame = created
        .read()
        .unwrap()
        .with_update_behavior_downcast::<LifetimeUpdate, _, _>("LifetimeUpdate", |lup| {
            lup.get_die_frame()
        })
        .expect("LifetimeUpdate attached");
    // Explicit caller lifetime wins over the authored range; TestLogic
    // frame is 0, so the die frame is exact.
    assert_eq!(die_frame, 45);

    // With no explicit lifetime the authored min/max range applies.
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created authored-range object");
    let die_frame = created
        .read()
        .unwrap()
        .with_update_behavior_downcast::<LifetimeUpdate, _, _>("LifetimeUpdate", |lup| {
            lup.get_die_frame()
        })
        .expect("LifetimeUpdate attached");
    assert_eq!(die_frame, 100);
}

#[test]
fn preserve_layer_copies_source_layer_when_not_contained() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("BridgeChunk");
    nugget.preserve_layer = true;
    // LIKE_EXISTING avoids ON_GROUND_ALIGNED overwriting the copied layer
    // (C++ doStuffToObj also calls setLayer from terrain when that flag is set).
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let mut source = Object::new_test(70_001, 100.0);
    source.set_layer(PathfindLayerEnum::Bridge1);
    let pos = *source.get_position();
    let created = nugget
        .create_with_angle(&ctx, Some(&source), &pos, &pos, 0.0, 0)
        .expect("created layered object");
    assert_eq!(
        created.read().unwrap().get_layer(),
        PathfindLayerEnum::Bridge1
    );
}

#[test]
fn particle_sys_name_dummy_template_does_not_panic() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("ParticleChunk");
    nugget.particle_sys_name = "OclDummyNoSuchParticleTemplate".to_string();
    let pos = Coord3D::new(0.0, 0.0, 0.0);
    let created = nugget.create_with_angle(&ctx, None, &pos, &pos, 0.0, 0);
    assert!(
        created.is_some(),
        "object create must succeed without particle template"
    );
}

#[test]
fn particle_sys_name_registered_template_records_object_id() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    if !crate::helpers::register_test_particle_template("OclNuggetSmoke") {
        return;
    }
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("ParticleChunk");
    nugget.particle_sys_name = "OclNuggetSmoke".to_string();
    let pos = Coord3D::new(0.0, 0.0, 0.0);
    let before = crate::helpers::test_particle_attach_count();
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("created object");
    let object_id = created.read().unwrap().get_id();
    assert_eq!(crate::helpers::test_particle_attach_count(), before + 1);
    assert_eq!(
        crate::helpers::test_last_attached_object_id(),
        Some(object_id)
    );
}

#[test]
fn parse_ini_create_object_drives_fade_and_friction_fields() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let ini = r#"
ObjectCreationList OCL_NuggetCreateGaps
  CreateObject
    ObjectNames = AmericaInfantryRanger
    Count = 1
    Disposition = FLOATING SEND_IT_OUT
    ExtraFriction = -0.3
    FadeIn = Yes
    FadeTime = 1000
  End
End
"#;
    load_object_creation_lists_from_str(ini).expect("parse OCL");
    let store_cell = get_object_creation_list_store();
    let store = store_cell.read();
    let ocl = store
        .as_ref()
        .and_then(|s| s.find_object_creation_list("OCL_NuggetCreateGaps"))
        .expect("parsed OCL");
    let nugget = ObjectCreationNugget::as_any(ocl.nuggets()[0].as_ref())
        .downcast_ref::<GenericObjectCreationNugget>()
        .expect("CreateObject nugget");
    assert!(nugget.disposition.has(DebrisDisposition::FLOATING));
    assert!(nugget.disposition.has(DebrisDisposition::SEND_IT_OUT));
    assert!(nugget.fade_in);
    assert_eq!(nugget.fade_frames, 30);
    // C++ parseFrictionPerSec stores ExtraFriction * SECONDS_PER_LOGICFRAME_REAL (1/30).
    assert!((nugget.extra_friction + 0.01).abs() < 1e-5);

    let factory = TestFactory::new(FactoryOptions {
        attach_float: true,
        attach_physics: true,
        attach_drawable: true,
        ..FactoryOptions::default()
    });
    let ctx = test_ctx(&factory);
    let pos = Coord3D::new(5.0, 5.0, 0.0);
    let created = nugget
        .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
        .expect("INI-driven create");
    let obj = created.read().unwrap();
    assert!(
        obj.with_update_behavior_downcast::<FloatUpdate, _, _>("FloatUpdate", |fu| fu
            .is_enabled())
            .unwrap()
    );
    assert!((*factory.extra_friction.lock().unwrap() + 0.01).abs() < 1e-5);
    let drawable = obj.get_drawable().unwrap();
    assert_eq!(drawable.read().unwrap().fading_mode(), Drawable::FADING_IN);
}

#[test]
fn particle_name_attach_does_not_panic() {
    let _guard = TEST_GLOBALS.lock().unwrap();
    ensure_neutral_player_with_team();
    let factory = TestFactory::new(FactoryOptions::default());
    let ctx = test_ctx(&factory);
    let mut nugget = object_nugget("SparkCrate");
    nugget.particle_sys_name = "OclMissingParticleSystem".to_string();
    nugget.disposition = DebrisDisposition::new(DebrisDisposition::LIKE_EXISTING);
    let pos = Coord3D::new(1.0, 1.0, 1.0);
    assert!(
        nugget
            .create_with_angle(&ctx, None, &pos, &pos, 0.0, 0)
            .is_some()
    );
}
