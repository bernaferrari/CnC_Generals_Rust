//! Use the real fire path on either side of a binary transfer. The receiving
//! actors and definitions have identical authored names and independent storage.
use super::*;
use crate::weapon::WeaponContinuation;

fn encoded(world: &WorldServices) -> WeaponContinuation {
    let saved = WeaponContinuation::capture(world).unwrap().unwrap();
    let bytes = generals_save::encode(&saved).unwrap();
    let recovered = generals_save::decode(&bytes).unwrap();
    assert_eq!(saved, recovered);
    recovered
}

fn admit_template(world: &WorldServices, shooter: &Actor) {
    let actor = shooter.read().unwrap();
    let gun = actor.get_weapon_in_slot(WeaponSlotType::Primary).unwrap();
    world
        .weapon_store()
        .write()
        .as_mut()
        .unwrap()
        .add_weapon_template((**gun.get_template()).clone());
}

#[test]
fn encoded_missile_volley_rebinds_the_receiving_stream_and_target() {
    let source = new_world_services();
    let (launcher, original) = launch_missile(&source, "");
    set_frame(&source, 13);
    launcher
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    set_frame(&source, 14);
    WeaponStore::resolve_due(&source, 14).unwrap();
    let saved = encoded(&source);

    let receiver = new_world_services();
    // The outgoing weapon must not happen to own the saved stream ID.
    for _ in 0..4 {
        receiver.allocate_projectile_id();
    }
    let (second, target) = launch_missile(&receiver, "");
    let before = encoded(&receiver);
    let error = WeaponContinuation::restore(&receiver, Some(&saved)).unwrap_err();
    assert!(error.contains("unknown saved weapon TestWeapon"), "{error}");
    assert_eq!(WeaponStore::projectile_visuals(&receiver).flights.len(), 1);
    assert_eq!(encoded(&receiver), before);
    admit_template(&receiver, &second);
    // End the fixture's synthetic firing callback. Restore must set the
    // receiving driver's own clock even when no callback is active.
    receiver
        .session_flags()
        .in_update_frame_plus_one
        .store(0, Ordering::Relaxed);
    with_world_services(&source, || {
        WeaponContinuation::restore(&receiver, Some(&saved)).unwrap();
        assert_eq!(receiver.logic_frame(), 14);
        assert_eq!(encoded(&receiver), saved);
        let ribbons = WeaponStore::visible_projectile_streams(&receiver);
        assert_eq!(ribbons.len(), 1);
        assert_eq!(
            ribbons[0].geometry.lines,
            WeaponStore::visible_projectile_streams(&source)[0]
                .geometry
                .lines
        );
        target
            .write()
            .unwrap()
            .set_prepared_position(&Coord3D::new(80., 45., 0.));
        WeaponStore::resolve_due(&receiver, 40).unwrap();
        assert_eq!(health(&target), 50.);
        assert_eq!(health(&original), 100.);
        assert_eq!(encoded(&source), saved);
    });
}

#[test]
fn encoded_interception_preserves_damage_and_replaces_the_old_body() {
    let source = new_world_services();
    let (_launcher, _victim, id) = launch_interceptable(&source);
    let rocket = source.object_registry().get_object(id).unwrap();
    rocket
        .read()
        .unwrap()
        .get_body_module()
        .unwrap()
        .lock()
        .unwrap()
        .internal_change_health(-13.)
        .unwrap();
    set_frame(&source, 12);
    let saved = encoded(&source);
    let receiver = new_world_services();
    let (second, target, old) = launch_interceptable(&receiver);
    assert_eq!(old, id);
    let old = receiver.object_registry().get_object(id).unwrap();
    admit_template(&receiver, &second);
    set_frame(&receiver, 12);
    WeaponContinuation::restore(&receiver, Some(&saved)).unwrap();
    let restored = receiver.object_registry().get_object(id).unwrap();
    assert!(!Arc::ptr_eq(&restored, &old));
    assert_eq!(health(&restored), 27.);
    assert_eq!(encoded(&receiver), saved);
    WeaponStore::resolve_due(&receiver, 40).unwrap();
    assert_eq!(health(&target), 75.);
    assert!(receiver.object_registry().get_object(id).is_none());
    assert_eq!(health(&rocket), 27.);
}

#[test]
fn encoded_shell_resumes_original_arc_and_does_not_replay_after_impact() {
    use game_engine::common::thing::thing_factory::ThingFactory;
    let world = new_world_services();
    let mut templates = ThingFactory::new();
    assert_eq!(templates.load_ini_text(
        "Object Shell\n Behavior = DumbProjectileBehavior ModuleTag_Flight\n FirstHeight = 10\n End\nEnd\n"
    ),1);
    *world.common().thing_factory.lock() = Some(templates);
    let shooter = arm(&world, |rule| {
        rule.projectile_name = "Shell".into();
        rule.weapon_speed = 10.;
        rule.primary_damage_radius = 5.;
    });
    let victim = actor(&world, 2, 100.);
    shooter
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    admit_template(&world, &shooter);
    set_frame(&world, 14);
    WeaponStore::resolve_due(&world, 14).unwrap();
    let saved = encoded(&world);
    WeaponContinuation::restore(&world, None).unwrap();
    WeaponStore::resolve_due(&world, 50).unwrap();
    assert_eq!(health(&victim), 100.);
    WeaponContinuation::restore(&world, Some(&saved)).unwrap();
    assert_eq!(encoded(&world), saved);
    WeaponStore::resolve_due(&world, 15).unwrap();
    assert_eq!(health(&victim), 100.);
    WeaponStore::resolve_due(&world, 50).unwrap();
    WeaponStore::resolve_due(&world, 60).unwrap();
    assert_eq!(health(&victim), 75.);
    assert!(WeaponContinuation::capture(&world).unwrap().is_none());
}

#[test]
fn encoded_kill_delay_carries_the_trail_without_rearming_the_warhead() {
    let world = new_world_services();
    let (shooter, _target) = launch_missile(
        &world,
        "IgnitionDelay = 50\n FuelLifetime = 50\n DetonateOnNoFuel = Yes",
    );
    let near = actor(&world, 20, 20.0);
    set_frame(&world, 13);
    shooter
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    admit_template(&world, &shooter);
    set_frame(&world, 15);
    WeaponStore::resolve_due(&world, 15).unwrap();
    assert_eq!(health(&near), 75.0);
    let saved = encoded(&world);
    let live = WeaponStore::projectile_visuals(&world);
    assert_eq!(live.flights.len(), 1);
    assert_eq!(live.streams[0].geometry.lines[0].len(), 2);
    WeaponContinuation::restore(&world, None).unwrap();
    WeaponContinuation::restore(&world, Some(&saved)).unwrap();
    assert_eq!(encoded(&world), saved);
    let restored = WeaponStore::projectile_visuals(&world);
    assert_eq!(restored.flights.len(), 1);
    assert_eq!(restored.flights[0].id, live.flights[0].id);
    assert_eq!(
        restored.streams[0].geometry.lines,
        live.streams[0].geometry.lines
    );
    WeaponStore::resolve_due(&world, 16).unwrap();
    assert_eq!(health(&near), 75.);
    assert!(WeaponStore::visible_projectile_streams(&world).is_empty());
    WeaponStore::resolve_due(&world, 40).unwrap();
    assert_eq!(health(&near), 50.0);
    assert!(WeaponStore::projectile_visuals(&world).flights.is_empty());
}

#[test]
fn encoded_delayed_hit_never_reconnects_to_a_recycled_id() {
    let world = new_world_services();
    let shooter = arm(&world, |rule| rule.weapon_speed = 10.);
    let victim = actor(&world, 2, 45.);
    shooter
        .write()
        .unwrap()
        .fire_current_weapon_at_target_id(2)
        .unwrap();
    let replacement = actor(&world, 2, 45.);
    admit_template(&world, &shooter);
    let saved = encoded(&world);
    WeaponContinuation::restore(&world, Some(&saved)).unwrap();
    WeaponStore::resolve_due(&world, 40).unwrap();
    assert_eq!(health(&replacement), 100.);
    assert_eq!(health(&victim), 100.);
}
