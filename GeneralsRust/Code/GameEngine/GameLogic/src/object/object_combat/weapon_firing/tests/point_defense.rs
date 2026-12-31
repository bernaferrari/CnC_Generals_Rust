use super::*;
use crate::common::{ObjectStatusMaskType, Relationship};
use crate::contain_module_overrides::register_native_module_data_catalog;
use crate::team::Team;
use crate::weapon::{WeaponAntiMask, WeaponContinuation};
use game_engine::common::name_key_generator::NameKeyNamespace;
use game_engine::common::thing::module_factory::ModuleFactory;

fn defense(
    world: &Arc<WorldServices>,
    relation: Relationship,
    dual: bool,
) -> (Actor, Actor, ObjectID) {
    let (launcher, victim, id) = launch_interceptable(world);
    let attackers = world
        .team_factory()
        .lock()
        .unwrap()
        .create_team_on_prototype_with_id(&crate::team::TeamPrototype::new("Attackers".into()), 21)
        .unwrap();
    for actor in [&launcher, &world.object_registry().get_object(id).unwrap()] {
        let mut unit = actor.write().unwrap();
        unit.membership.pin = Some(Arc::clone(&attackers));
        unit.membership.id = Some(21);
    }
    let mut team = Team::new("Defenders".into(), 22);
    team.set_override_team_relationship(21, relation);
    let mut catalog = ModuleFactory::new_receiving(NameKeyNamespace::new());
    register_native_module_data_catalog(&mut catalog).unwrap();
    let module = |tag| {
        format!(
            " Behavior = PointDefenseLaserUpdate ModuleTag_{tag}
        WeaponTemplate = GuardLaser
        PrimaryTargetTypes = SMALL_MISSILE BALLISTIC_MISSILE
        ScanRate = 500
        ScanRange = 160
      End\n"
        )
    };
    let ini = format!(
        "Object Guard\n{}{}End\n",
        module(1),
        if dual { module(2) } else { String::new() }
    );
    assert_eq!(
        world
            .common()
            .thing_factory
            .lock()
            .as_mut()
            .unwrap()
            .load_ini_text_with_module_factory(&ini, &mut catalog),
        1
    );
    let template =
        crate::helpers::TheThingFactory::find_template_in(world.common(), "Guard").unwrap();
    let mut guard = Object::new_raw(
        template,
        31,
        ObjectStatusMaskType::none(),
        Some(Arc::new(RwLock::new(team))),
    );
    guard.bind_owner_world_for_test(world);
    guard.set_prepared_position(&Coord3D::new(50., 0., 0.));
    let guard = Arc::new(RwLock::new(guard));
    world.object_registry().register_object(31, &guard);
    let mut laser = WeaponTemplate::new("GuardLaser".into());
    laser.anti_mask = WeaponAntiMask::new(WeaponAntiMask::SMALL_MISSILE | WeaponAntiMask::GROUND);
    laser.attack_range = 65.;
    laser.primary_damage = 25.;
    laser.min_delay_between_shots = 2;
    laser.max_delay_between_shots = 2;
    laser.laser_name = "PointDefenseLaserBeam".into();
    let gun = launcher
        .read()
        .unwrap()
        .get_weapon_in_slot(WeaponSlotType::Primary)
        .unwrap()
        .get_template()
        .clone();
    let cell = world.weapon_store();
    let mut store = cell.write();
    let catalog = store.as_mut().unwrap();
    catalog.add_weapon_template((*gun).clone());
    catalog.add_weapon_template(laser);
    (guard, victim, id)
}

#[test]
fn automatic_lasers_have_independent_slots_and_never_attack_friendly_missiles() {
    let world = new_world_services();
    let peer = new_world_services();
    let (carrier, victim, id) = defense(&world, Relationship::Enemies, true);
    let (_, peer_victim, peer_id) = defense(&peer, Relationship::Allies, true);
    with_world_services(&peer, || {
        WeaponStore::resolve_due(&world, 13).unwrap();
        assert!(!world.object_registry().contains(id));
        assert!(!carrier.read().unwrap().has_any_weapon());
        WeaponStore::resolve_due(&peer, 13).unwrap();
        assert!(peer.object_registry().contains(peer_id));
        WeaponStore::resolve_due(&peer, 30).unwrap();
        WeaponStore::resolve_due(&world, 30).unwrap();
        assert_eq!(health(&victim), 100.);
        assert_eq!(health(&peer_victim), 75.);
    });
}

#[test]
fn automatic_laser_reloads_and_resumes_tracking_on_the_receiving_world() {
    let a = new_world_services();
    let b = new_world_services();
    let (_, _, id) = defense(&a, Relationship::Enemies, false);
    let (_, victim, _) = defense(&b, Relationship::Enemies, false);
    set_frame(&a, 13);
    WeaponStore::resolve_due(&a, 13).unwrap();
    assert_eq!(health(&a.object_registry().get_object(id).unwrap()), 15.);
    // The source launcher has been destroyed before the save. A replacement
    // launcher on the receiver cannot supply the original missile's team.
    a.object_registry().unregister_object(1);
    let bytes = generals_save::encode(&WeaponContinuation::capture(&a).unwrap().unwrap()).unwrap();
    let saved: WeaponContinuation = generals_save::decode(&bytes).unwrap();
    with_world_services(&a, || WeaponContinuation::restore(&b, Some(&saved))).unwrap();
    let receiving_team = b
        .team_factory()
        .lock()
        .unwrap()
        .instances()
        .find_by_id(21)
        .unwrap();
    let restored = b.object_registry().get_object(id).unwrap();
    let team = restored.read().unwrap().get_team().unwrap();
    assert!(Arc::ptr_eq(&receiving_team, &team));
    for frame in [13, 14, 15] {
        WeaponStore::resolve_due(&b, frame).unwrap();
        assert_eq!(health(&b.object_registry().get_object(id).unwrap()), 15.);
    }
    WeaponStore::resolve_due(&b, 16).unwrap();
    assert!(!b.object_registry().contains(id));
    assert!(a.object_registry().contains(id));
    WeaponStore::resolve_due(&b, 30).unwrap();
    assert_eq!(health(&victim), 100.);
}

#[test]
fn sparse_carrier_index_classifies_borrowed_registrations_and_drops_reused_ids() {
    let world = new_world_services();
    let registry = world.object_registry();
    let (carrier, _, id) = defense(&world, Relationship::Enemies, true);
    assert_eq!(registry.point_defense_carriers().len(), 1);
    let ordinary = actor(&world, 31, 0.);
    assert!(registry.point_defense_carriers().is_empty());
    {
        let _borrow = ordinary.write().unwrap();
        registry.register_object(31, &ordinary);
        WeaponStore::resolve_due(&world, 13).unwrap();
    }
    WeaponStore::resolve_due(&world, 14).unwrap();
    assert!(registry.point_defense_carriers().is_empty());
    assert!(registry.contains(id));
    {
        let _borrow = carrier.write().unwrap();
        registry.register_object(31, &carrier);
        WeaponStore::resolve_due(&world, 15).unwrap();
    }
    WeaponStore::resolve_due(&world, 16).unwrap();
    assert!(!registry.contains(id));
    registry.unregister_object(31);
    assert!(registry.point_defense_carriers().is_empty());
    registry.register_object(31, &carrier);
    assert_eq!(registry.point_defense_carriers().len(), 1);
    registry.clear();
    assert!(registry.point_defense_carriers().is_empty());
}
