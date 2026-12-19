use super::*;

#[test]
fn actual_receiving_templates_keep_override_admission_local() {
    let mut owner = ThingTemplate::new_receiving();
    let mut peer = ThingTemplate::new_receiving();
    owner
        .parse_locomotor_field("SET_NORMAL OwnerGround")
        .unwrap();
    peer.parse_locomotor_field("SET_NORMAL PeerGround").unwrap();
    owner
        .parse_locomotor_field_with_overrides("SET_NORMAL OwnerOverride", true)
        .unwrap();
    // The next parse is a distinct admission, including on the same thread.
    assert!(
        peer.parse_locomotor_field("SET_NORMAL PeerUnexpectedOverride")
            .is_err()
    );
    assert!(
        owner
            .parse_locomotor_field("SET_NORMAL OwnerUnexpectedOverride")
            .is_err()
    );
    assert_eq!(
        owner.locomotor_set_names("SET_NORMAL").unwrap(),
        &["OwnerOverride".to_owned()]
    );
    assert_eq!(
        peer.locomotor_set_names("SET_NORMAL").unwrap(),
        &["PeerGround".to_owned()]
    );
}

#[test]
fn actual_load_parser_passes_its_own_override_mode() {
    use crate::common::ini::INILoadType;
    let mut template = ThingTemplate::new_receiving();
    let fields =
        |name: &str| HashMap::from([("Locomotor".to_owned(), format!("SET_NORMAL {name}"))]);
    template
        .parse_object_fields_for_load(&fields("First"), INILoadType::Overwrite)
        .unwrap();
    template
        .parse_object_fields_for_load(&fields("Override"), INILoadType::CreateOverrides)
        .unwrap();
    assert!(
        template
            .parse_object_fields_for_load(&fields("Rejected"), INILoadType::Overwrite)
            .is_err()
    );
    assert_eq!(
        template.locomotor_set_names("SET_NORMAL").unwrap(),
        &["Override".to_owned()]
    );
}

#[test]
fn apply_stored_locomotors_rejects_missing_ai_module_like_cpp() {
    // hq-fgp6j: C++ AIUpdateModuleData::parseLocomotorSet throws when
    // friend_getAIModuleInfo is NULL. Early parse may capture sets; finalize
    // must not invent a typed AI module to hold them.
    let mut template = ThingTemplate::new_receiving();
    template
        .parse_locomotor_field("SET_NORMAL BasicHumanLocomotor")
        .unwrap();
    assert!(template.friend_get_ai_module_info().is_none());
    let err = template
        .apply_stored_locomotors_to_ai_module()
        .expect_err("missing AIUpdate must fail finalize");
    assert!(
        err.contains("without an AIUpdate block"),
        "C++ diagnostic: {err}"
    );
}

#[test]
fn actual_ai_data_applier_does_not_inherit_a_peers_override_policy() {
    use crate::common::thing::ai_update_data::{AIUpdateModuleData, LocomotorSetType};

    let template_with_ai = || {
        let mut template = ThingTemplate::new_receiving();
        let definition = ModuleDataHandle::new(AIUpdateModuleData::default());
        template.behavior_module_info.add_module_info(
            "AIUpdateInterface".into(),
            "ModuleTag_AI".into(),
            definition.clone(),
            0,
            false,
            false,
        );
        (template, definition)
    };
    let (mut owner, owner_data) = template_with_ai();
    let (mut peer, peer_data) = template_with_ai();
    owner.parse_locomotor_field("SET_NORMAL OwnerGround").unwrap();
    peer.parse_locomotor_field("SET_NORMAL PeerGround").unwrap();
    owner
        .parse_locomotor_field_with_overrides("SET_NORMAL OwnerOverride", true)
        .unwrap();
    assert!(peer.parse_locomotor_field("SET_NORMAL RejectedPeer").is_err());
    assert!(owner.parse_locomotor_field("SET_NORMAL RejectedOwner").is_err());

    let names = |definition: &ModuleDataHandle| {
        definition.read().ai_update_data().unwrap().locomotor_sets()[&LocomotorSetType::Normal]
            .clone()
    };
    assert!(ModuleDataHandle::ptr_eq(
        &owner_data,
        owner.friend_get_ai_module_info().unwrap()
    ));
    assert!(!ModuleDataHandle::ptr_eq(&owner_data, &peer_data));
    assert_eq!(names(&owner_data), vec!["OwnerOverride".to_owned()]);
    assert_eq!(names(&peer_data), vec!["PeerGround".to_owned()]);
}
