#[test]
fn test_snapshot_serialization_is_deterministic_for_same_state() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "test_snapshot_serialization_is_deterministic_for_same_state",
    ) {
        return;
    }
    let mut client = GameClient::new().unwrap();

    let mut first = BasicDrawable::new(DrawableId::INVALID);
    first.set_template_name(Some("Tank".to_string()));
    first.set_position(Vector3::new(10.0, 20.0, 0.0));
    client.register_drawable(Box::new(first)).unwrap();

    let mut second = BasicDrawable::new(DrawableId::INVALID);
    second.set_template_name(Some("Jeep".to_string()));
    second.set_position(Vector3::new(-5.0, 4.0, 0.0));
    client.register_drawable(Box::new(second)).unwrap();

    let mut skipped = BasicDrawable::new(DrawableId::INVALID);
    skipped.set_template_name(Some("ShouldSkip".to_string()));
    let mut status = skipped.get_status();
    status.set(DrawableStatus::NO_SAVE);
    skipped.set_status(status);
    client.register_drawable(Box::new(skipped)).unwrap();

    let first_save = capture_client(&mut client);
    let second_save = capture_client(&mut client);
    assert_eq!(first_save, second_save);
}

#[test]
fn test_snapshot_serialization_uses_native_roster_not_hashmap_iteration() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "test_snapshot_serialization_uses_native_roster_not_hashmap_iteration",
    ) {
        return;
    }
    let mut client_a = GameClient::new().unwrap();
    insert_basic_drawable_for_test(&mut client_a, 100, "Tank", Vector3::new(10.0, 20.0, 0.0));
    insert_basic_drawable_for_test(&mut client_a, 10, "Jeep", Vector3::new(-2.0, 3.0, 0.0));
    insert_basic_drawable_for_test(&mut client_a, 55, "Humvee", Vector3::new(1.0, 9.0, 0.0));

    let mut client_b = GameClient::new().unwrap();
    insert_basic_drawable_for_test(&mut client_b, 100, "Tank", Vector3::new(10.0, 20.0, 0.0));
    insert_basic_drawable_for_test(&mut client_b, 10, "Jeep", Vector3::new(-2.0, 3.0, 0.0));
    insert_basic_drawable_for_test(&mut client_b, 55, "Humvee", Vector3::new(1.0, 9.0, 0.0));

    let bytes_a = capture_client(&mut client_a);
    let bytes_b = capture_client(&mut client_b);
    assert_eq!(bytes_a, bytes_b);
}

#[test]
fn test_snapshot_round_trip_reconstructs_cpp_prepend_order() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "test_snapshot_round_trip_reconstructs_cpp_prepend_order",
    ) {
        return;
    }
    ensure_templates_registered(&["RoundTripAlpha", "RoundTripBeta", "RoundTripGamma"]);

    let mut original = GameClient::new().unwrap();
    insert_basic_drawable_for_test(
        &mut original,
        30,
        "RoundTripAlpha",
        Vector3::new(1.0, 2.0, 0.0),
    );
    insert_basic_drawable_for_test(
        &mut original,
        5,
        "RoundTripBeta",
        Vector3::new(-4.0, 7.5, 0.0),
    );
    insert_basic_drawable_for_test(
        &mut original,
        77,
        "RoundTripGamma",
        Vector3::new(9.0, -3.0, 0.0),
    );

    let first_save = capture_client(&mut original);
    let mut loaded = restore_client(&first_save);
    let second_save = capture_client(&mut loaded);

    let mut reversed_roster = GameClient::new().unwrap();
    insert_basic_drawable_for_test(
        &mut reversed_roster,
        77,
        "RoundTripGamma",
        Vector3::new(9.0, -3.0, 0.0),
    );
    insert_basic_drawable_for_test(
        &mut reversed_roster,
        5,
        "RoundTripBeta",
        Vector3::new(-4.0, 7.5, 0.0),
    );
    insert_basic_drawable_for_test(
        &mut reversed_roster,
        30,
        "RoundTripAlpha",
        Vector3::new(1.0, 2.0, 0.0),
    );
    // C++ GameClient::loadPostProcess advances the receiver allocator past
    // the largest decoded Drawable ID (GameClient.cpp:1577-1579). The
    // hand-built comparison roster must carry that same semantic cursor;
    // direct test admission bypasses normal ID allocation.
    reversed_roster.drawables.next_drawable_id = DrawableId(78);
    assert_eq!(second_save, capture_client(&mut reversed_roster));
    assert_ne!(first_save, second_save);
}

#[test]
fn test_snapshot_archive_tracks_native_roster_with_nonmonotonic_ids() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "test_snapshot_archive_tracks_native_roster_with_nonmonotonic_ids",
    ) {
        return;
    }
    let fixtures: Vec<(u32, &str, Vector3)> = vec![
        (41, "Alpha", Vector3::new(1.0, 2.0, 0.0)),
        (7, "Beta", Vector3::new(3.0, -2.0, 0.0)),
        (18, "Alpha", Vector3::new(-4.0, 5.0, 0.0)),
        (99, "Gamma", Vector3::new(6.0, 1.0, 0.0)),
        (3, "Delta", Vector3::new(-7.0, -8.0, 0.0)),
        (64, "Gamma", Vector3::new(2.5, 9.5, 0.0)),
        (12, "Epsilon", Vector3::new(0.0, 0.0, 0.0)),
        (55, "Beta", Vector3::new(8.0, -3.0, 0.0)),
    ];

    let mut baseline_client = GameClient::new().unwrap();
    for (id, name, pos) in &fixtures {
        insert_basic_drawable_for_test(&mut baseline_client, *id, name, *pos);
    }
    let baseline = capture_client(&mut baseline_client);
    let mut same_roster = GameClient::new().unwrap();
    for (id, name, pos) in &fixtures {
        insert_basic_drawable_for_test(&mut same_roster, *id, name, *pos);
    }
    assert_eq!(capture_client(&mut same_roster), baseline);

    let mut reverse_roster = GameClient::new().unwrap();
    for (id, name, pos) in fixtures.iter().rev() {
        insert_basic_drawable_for_test(&mut reverse_roster, *id, name, *pos);
    }
    let reverse_bytes = capture_client(&mut reverse_roster);
    assert_ne!(reverse_bytes, baseline);
    let ids: Vec<_> = reverse_roster
        .collect_saveable_drawables_excluding_owned(&[])
        .unwrap()
        .into_iter()
        .map(|(id, _)| id.0)
        .collect();
    assert_eq!(
        ids,
        fixtures.iter().map(|(id, _, _)| *id).collect::<Vec<_>>()
    );
}

#[test]
fn test_collect_saveable_drawables_follows_roster_and_skips_nonsave() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    insert_basic_drawable_for_test(&mut client, 7, "Seven", Vector3::new(0.0, 0.0, 0.0));
    insert_basic_drawable_for_test(&mut client, 2, "Two", Vector3::new(0.0, 0.0, 0.0));
    insert_basic_drawable_for_test(&mut client, 5, "Five", Vector3::new(0.0, 0.0, 0.0));

    let mut skipped = BasicDrawable::new(DrawableId(4));
    skipped.set_id(DrawableId(4));
    skipped.set_template_name(Some("SkipMe".to_string()));
    let mut skipped_status = skipped.get_status();
    skipped_status.set(DrawableStatus::NO_SAVE);
    skipped.set_status(skipped_status);
    client
        .drawables
        .admit_native_drawable(DrawableId(4), Box::new(skipped));

    let saveable = client
        .collect_saveable_drawables_excluding_owned(&[])
        .unwrap();
    let ids: Vec<u32> = saveable.iter().map(|(id, _)| id.0).collect();
    let names: Vec<&str> = saveable.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(ids, vec![5, 2, 7]);
    assert_eq!(names, vec!["Five", "Two", "Seven"]);
}

#[test]
fn test_save_uses_object_template_when_drawable_template_missing() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "test_save_uses_object_template_when_drawable_template_missing",
    ) {
        return;
    }
    let mut client = GameClient::new().unwrap();
    let object_id: ObjectID = 990_001;

    let template: Arc<dyn gamelogic::thing_template::ThingTemplate> = Arc::new(
        LogicDefaultThingTemplate::new("FallbackTemplate".to_string()),
    );
    let object = Arc::new(RwLock::new(GameLogicObject::new_raw(
        template,
        object_id,
        ObjectStatusMaskType::none(),
        None,
    )));
    OBJECT_REGISTRY.register_object(object_id, &object);

    let mut drawable = BasicDrawable::new(DrawableId::INVALID);
    drawable.set_object_id(Some(object_id));
    let drawable_id = client.register_drawable(Box::new(drawable)).unwrap();

    let bytes = capture_client(&mut client);
    assert!(!bytes.drawables.is_empty());
    assert_eq!(
        client
            .find_drawable_by_id(drawable_id)
            .and_then(|d| d.get_template_name()),
        Some("FallbackTemplate")
    );
    assert!(
        bytes
            .drawables
            .iter()
            .any(|entry| entry.template_name == "FallbackTemplate")
    );

    OBJECT_REGISTRY.unregister_object(object_id);
}

#[test]
fn test_snapshot_round_trip_mixed_no_save_drawables_matches_cpp_rules() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "test_snapshot_round_trip_mixed_no_save_drawables_matches_cpp_rules",
    ) {
        return;
    }
    ensure_templates_registered(&[
        "FallbackPersistTemplate",
        "SkippedTemplate",
        "PersistedTemplate",
    ]);

    let mut client = GameClient::new().unwrap();
    let object_id: ObjectID = 990_010;

    let template: Arc<dyn gamelogic::thing_template::ThingTemplate> = Arc::new(
        LogicDefaultThingTemplate::new("FallbackPersistTemplate".to_string()),
    );
    let object = Arc::new(RwLock::new(GameLogicObject::new_raw(
        template,
        object_id,
        ObjectStatusMaskType::none(),
        None,
    )));
    OBJECT_REGISTRY.register_object(object_id, &object);

    let mut bound_no_save = BasicDrawable::new(DrawableId::INVALID);
    bound_no_save.set_object_id(Some(object_id));
    let mut bound_status = bound_no_save.get_status();
    bound_status.set(DrawableStatus::NO_SAVE);
    bound_no_save.set_status(bound_status);
    client.register_drawable(Box::new(bound_no_save)).unwrap();

    let mut skipped_no_save = BasicDrawable::new(DrawableId::INVALID);
    skipped_no_save.set_template_name(Some("SkippedTemplate".to_string()));
    let mut skipped_status = skipped_no_save.get_status();
    skipped_status.set(DrawableStatus::NO_SAVE);
    skipped_no_save.set_status(skipped_status);
    client.register_drawable(Box::new(skipped_no_save)).unwrap();

    let mut persisted = BasicDrawable::new(DrawableId::INVALID);
    persisted.set_template_name(Some("PersistedTemplate".to_string()));
    persisted.set_position(Vector3::new(2.0, 3.0, 0.0));
    client.register_drawable(Box::new(persisted)).unwrap();

    let first_save = capture_client(&mut client);
    let mut loaded = restore_client(&first_save);
    let second_save = capture_client(&mut loaded);
    // C++ push_front on Xfer create reverses roster relative to the prior
    // save walk; a further load/save oscillates (same as unbound prepend).
    assert_ne!(first_save, second_save);
    let mut loaded = restore_client(&second_save);

    let loaded_bound_id = loaded
        .get_drawable_for_object(object_id)
        .expect("object-bound drawable should persist even with NO_SAVE");
    assert_eq!(
        loaded
            .find_drawable_by_id(loaded_bound_id)
            .and_then(|d| d.get_template_name()),
        Some("FallbackPersistTemplate")
    );

    assert_eq!(loaded.drawables.drawable_map.len(), 2);
    assert!(
        !loaded
            .drawables
            .drawable_map
            .values()
            .any(|drawable| { drawable.get_template_name() == Some("SkippedTemplate") })
    );

    OBJECT_REGISTRY.unregister_object(object_id);
}

#[test]
fn load_bound_drawable_can_resolve_ambient_template_without_factory_deadlock() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "load_bound_drawable_can_resolve_ambient_template_without_factory_deadlock",
    ) {
        return;
    }
    ensure_templates_registered(&["AmbientBoundTemplate"]);
    let object_id: ObjectID = 990_011;
    let logic_template: Arc<dyn gamelogic::thing_template::ThingTemplate> = Arc::new(
        LogicDefaultThingTemplate::new("AmbientBoundTemplate".to_string()),
    );
    let object = Arc::new(RwLock::new(GameLogicObject::new_raw(
        logic_template,
        object_id,
        ObjectStatusMaskType::none(),
        None,
    )));
    OBJECT_REGISTRY.register_object(object_id, &object);

    let mut client = GameClient::new().unwrap();
    let mut drawable = BasicDrawable::new(DrawableId::INVALID);
    drawable.set_template_name(Some("AmbientBoundTemplate".to_string()));
    drawable.set_object_id(Some(object_id));
    client.register_drawable(Box::new(drawable)).unwrap();

    let bytes = capture_client(&mut client);
    let loaded = restore_client(&bytes);
    assert!(loaded.get_drawable_for_object(object_id).is_some());
    OBJECT_REGISTRY.unregister_object(object_id);
}

#[test]
fn archive_load_reseeds_presentation_bindings_for_module_continuation() {
    // hq-0f6bh: load_post_process must re-seed direct bindings so the next
    // host sync retains_binding instead of reconstructing restored modules.
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "archive_load_reseeds_presentation_bindings_for_module_continuation",
    ) {
        return;
    }
    ensure_templates_registered(&["XferBindingSeedTemplate"]);
    let object_id: ObjectID = 990_042;
    let logic_template: Arc<dyn gamelogic::thing_template::ThingTemplate> = Arc::new(
        LogicDefaultThingTemplate::new("XferBindingSeedTemplate".to_string()),
    );
    let object = Arc::new(RwLock::new(GameLogicObject::new_raw(
        logic_template,
        object_id,
        ObjectStatusMaskType::none(),
        None,
    )));
    OBJECT_REGISTRY.register_object(object_id, &object);

    let mut client = GameClient::new().unwrap();
    let mut drawable = BasicDrawable::new(DrawableId::INVALID);
    drawable.set_template_name(Some("XferBindingSeedTemplate".to_string()));
    drawable.set_object_id(Some(object_id));
    let drawable_id = client.register_drawable(Box::new(drawable)).unwrap();

    let bytes = capture_client(&mut client);
    let loaded = restore_client(&bytes);
    let loaded_id = loaded
        .get_drawable_for_object(object_id)
        .expect("object-bound drawable survives archive restore");
    let binding = loaded
        .drawables
        .presentation_direct_drawable_bindings
        .get(&loaded_id)
        .expect("hq-0f6bh: archive load must re-seed presentation binding");
    assert_eq!(
        binding.binding_key.host_epoch, 0,
        "pending host-epoch adopt"
    );
    assert_eq!(binding.binding_key.object_id, object_id);
    assert_eq!(binding.binding_key.drawable_id, loaded_id);
    assert_eq!(binding.visual_template_name, "XferBindingSeedTemplate");
    assert!(binding.semantic_lifetime);
    let _ = drawable_id;
    OBJECT_REGISTRY.unregister_object(object_id);
}
