use super::*;
use crate::common::ini::INI;
use crate::common::name_key_generator::NameKeyNamespace;
use crate::common::thing::module::{BaseModuleData, ModuleData, ModuleDataHandle, ModuleInterfaceType, ModuleType};

fn content() -> ReceivingModuleContent {
    fn data(_: Option<&mut INI>) -> Box<dyn ModuleData> {
        Box::new(BaseModuleData::new())
    }
    fn parse(ini: Option<&mut INI>) -> Result<Box<dyn ModuleData>, crate::common::ini::INIError> {
        Ok(data(ini))
    }
    let mut modules = ModuleFactory::new_receiving(NameKeyNamespace::new());
    modules.add_module_internal(
        None,
        Some(data),
        ModuleType::Draw,
        "ReceivingDraw",
        ModuleInterfaceType::DRAW,
    );
    modules.register_fallible_data_constructor("ReceivingDraw", ModuleType::Draw, parse);
    ReceivingModuleContent::new(modules)
}

#[test]
fn receiving_template_resolution_preserves_base_and_effective_identity_per_catalog() {
    let mut base = content();
    base.load_ini_text(
        "Object DefaultThingTemplate\nDraw = ReceivingDraw DefaultTag\nEnd\nEnd\n\
         Object RestoreTarget\nBuildCost = 50\nDraw = ReceivingDraw BaseTag\nEnd\nEnd",
        INILoadType::Overwrite,
    )
    .unwrap();
    let mut world_a = base.clone();
    let mut world_b = base.clone();
    world_a
        .load_ini_text(
            "Object RestoreTarget\nBuildCost = 100\nAddModule\nDraw = ReceivingDraw MapA\nEnd\nEnd\nEnd",
            INILoadType::CreateOverrides,
        )
        .unwrap();
    world_b
        .load_ini_text(
            "Object RestoreTarget\nBuildCost = 200\nAddModule\nDraw = ReceivingDraw MapB\nEnd\nEnd\nEnd",
            INILoadType::CreateOverrides,
        )
        .unwrap();

    let a = world_a.resolve_template("RestoreTarget").unwrap();
    let b = world_b.resolve_template("RestoreTarget").unwrap();
    assert_eq!(a.base_admission().name(), "RestoreTarget");
    assert_eq!(a.effective_admission().name(), "RestoreTarget");
    assert_eq!(a.base_admission().template().get_build_cost(), 50);
    assert_eq!(a.effective_admission().template().get_build_cost(), 100);
    assert_eq!(b.base_admission().template().get_build_cost(), 50);
    assert_eq!(b.effective_admission().template().get_build_cost(), 200);
    assert_ne!(a.base_identity(), b.base_identity());
    assert_ne!(a.effective_identity(), b.effective_identity());
    assert_eq!(a.effective_identity().name(), b.effective_identity().name());

    world_a.reset_map_overrides();
    let reset = world_a.resolve_template("RestoreTarget").unwrap();
    assert_eq!(reset.base_identity(), reset.effective_identity());
}

#[test]
fn ordered_overrides_keep_master_and_completed_children_local_until_reset() {
    let boot = "Object DefaultThingTemplate\nBuildCost = 10\nEnd\n\
                Object Parent\nBuildCost = 50\nEnd";
    let mut a = content();
    let mut b = content();
    a.load_ini_text(boot, INILoadType::Overwrite).unwrap();
    b.load_ini_text(boot, INILoadType::Overwrite).unwrap();
    let master_a = a.resolve_template("Parent").unwrap().base_identity();
    let master_b = b.resolve_template("Parent").unwrap().base_identity();
    assert_ne!(master_a, master_b);
    a.load_ini_text(
        "Object Parent\nBuildCost = 100\nEnd\n\
         Object Parent\nScale = 3\nEnd\n\
         Object DefaultThingTemplate\nBuildCost = 99\nEnd\n\
         Object MapOnly\nEnd\n\
         Object MapOnly\nBuildCost = 30\nEnd\n\
         ObjectReskin Skin Parent\nEnd",
        INILoadType::CreateOverrides,
    )
    .unwrap();
    b.load_ini_text(
        "Object Parent\nBuildCost = 200\nEnd",
        INILoadType::CreateOverrides,
    )
    .unwrap();

    let chain = a.template_override_chain("Parent").unwrap();
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0].template().get_build_cost(), 100);
    assert_eq!(chain[1].template().get_build_cost(), 100);
    assert_eq!(chain[1].template().get_asset_scale(), 3.0);
    assert!(Arc::ptr_eq(&chain[1], &a.admitted_template("Parent").unwrap()));
    let first_child = Arc::downgrade(&chain[0]);
    assert_eq!(a.resolve_template("Parent").unwrap().base_identity(), master_a);
    assert_eq!(b.resolve_template("Parent").unwrap().base_identity(), master_b);
    assert_eq!(b.admitted_template("Parent").unwrap().template().get_build_cost(), 200);
    assert_eq!(a.admitted_template("MapOnly").unwrap().template().get_build_cost(), 30);
    assert_eq!(a.resolve_template("MapOnly").unwrap().base_admission().template().get_build_cost(), 10);
    let skin = a.admitted_template("Skin").unwrap();
    assert_eq!(skin.template().get_build_cost(), 50);
    assert!(Arc::ptr_eq(
        skin.template().get_reskinned_from().unwrap(),
        master_a.admitted_template().template_arc()
    ));

    a.reset_map_overrides();
    assert!(first_child.upgrade().is_none());
    assert!(a.template_override_chain("Parent").unwrap().is_empty());
    assert_eq!(a.resolve_template("Parent").unwrap().effective_identity(), master_a);
    assert!(a.resolve_template("MapOnly").is_none());
    assert!(a.resolve_template("Skin").is_none());
    assert_eq!(b.admitted_template("Parent").unwrap().template().get_build_cost(), 200);
}

fn first_data(plan: &AdmittedReceivingTemplate) -> &ModuleDataHandle {
    plan.template()
        .get_draw_module_info()
        .get_nth_data(0)
        .unwrap()
}

#[test]
fn map_batch_validates_the_effective_solo_catalog_before_preserving_live_handles() {
    let mut owner = content();
    owner
        .load_ini_text(
            "Object Depot\nBuildCost = 100\nDraw = ReceivingDraw BaseTag\nEnd\nEnd",
            INILoadType::Overwrite,
        )
        .unwrap();
    let master = owner.admitted_template("Depot").unwrap();
    let sources = [
        "Object Depot\nBuildCost = 200\nAddModule\nDraw = ReceivingDraw MapTag\nEnd\nEnd\nEnd".into(),
        "Object Depot\nBuildCost = 300\nEnd".into(),
    ];
    let validate = |catalog: &ReceivingModuleContent| {
        let effective = catalog.admitted_template("Depot").unwrap();
        assert_eq!(effective.template().get_build_cost(), 300);
        assert_eq!(effective.template().get_draw_module_info().get_count(), 2);
    };

    let rejected: Result<(), _> = owner.apply_map_overrides(&sources, |draft| {
        validate(draft);
        Err("host rejected the prepared template".into())
    });
    assert!(rejected.is_err());
    assert!(Arc::ptr_eq(&master, &owner.admitted_template("Depot").unwrap()));
    assert_eq!(owner.modules.retained_module_data_count(), 1);

    owner
        .apply_map_overrides(&sources, |draft| {
            validate(draft);
            Ok(())
        })
        .unwrap();
    let effective = owner.admitted_template("Depot").unwrap();
    assert!(ModuleDataHandle::ptr_eq(first_data(&master), first_data(&effective)));
    assert_eq!(owner.modules.retained_module_data_count(), 2);
    owner.reset_map_overrides();
    assert!(Arc::ptr_eq(&master, &owner.admitted_template("Depot").unwrap()));
}

#[test]
fn ordered_receiving_producer_shares_default_parent_data_and_resets_only_map_versions() {
    let mut owner = content();
    assert_eq!(owner.load_ini_text("Object DefaultThingTemplate\nScale = 2.0\nDraw = ReceivingDraw DefaultTag\nEnd\nEnd\nObject Parent\nKindOf = VEHICLE\nEnd\nChildObject Child Parent\nEnd", INILoadType::Overwrite).unwrap(), 3);
    let default = owner.admitted_template("DefaultThingTemplate").unwrap();
    let parent = owner.admitted_template("Parent").unwrap();
    let child = owner.admitted_template("Child").unwrap();
    assert!(ModuleDataHandle::ptr_eq(first_data(&default), first_data(&parent)));
    assert!(ModuleDataHandle::ptr_eq(first_data(&parent), first_data(&child)));
    assert_eq!(
        owner.modules.retained_module_data_count(),
        1,
        "inherited source must not be parsed again"
    );
    let view = owner.compatibility_template_view();
    let viewed = view.find_template("Parent", false).unwrap();
    assert_eq!(viewed.get_asset_scale(), 2.0);
    assert!(ModuleDataHandle::ptr_eq(
        first_data(&parent),
        viewed.get_draw_module_info().get_nth_data(0).unwrap()
    ));
    assert_eq!(
        owner.modules.retained_module_data_count(),
        1,
        "compatibility view must not reparse module data"
    );
    let peer = owner.clone();
    owner.load_ini_text("Object Parent\nAddModule\nDraw = ReceivingDraw MapTag\nEnd\nEnd\nEnd\nObject MapOnly\nKindOf = VEHICLE\nEnd", INILoadType::CreateOverrides).unwrap();
    let overridden = owner.admitted_template("Parent").unwrap();
    assert!(!Arc::ptr_eq(&parent, &overridden));
    assert_eq!(overridden.template().get_draw_module_info().get_count(), 2);
    assert_eq!(parent.template().get_draw_module_info().get_count(), 1);
    assert!(!Arc::ptr_eq(
        &peer.admitted_template("Parent").unwrap(),
        &parent
    ));
    assert!(owner.admitted_template("MapOnly").is_some());
    assert_eq!(owner.modules.retained_module_data_count(), 2);
    owner.reset_map_overrides();
    assert!(Arc::ptr_eq(
        &owner.admitted_template("Parent").unwrap(),
        &parent
    ));
    assert!(owner.admitted_template("MapOnly").is_none());
    assert_eq!(
        owner.modules.retained_module_data_count(),
        2,
        "ModuleFactory reset is an original no-op"
    );
    assert_eq!(peer.modules.retained_module_data_count(), 1);
    assert_eq!(
        owner
            .admitted_templates()
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        ["Child", "Parent", "DefaultThingTemplate"]
    );
}

#[test]
fn cloned_receiving_sessions_fork_data_but_keep_inherited_aliases() {
    let mut original = content();
    original.load_ini_text(
        "Object DefaultThingTemplate\nDraw = ReceivingDraw DefaultTag\nEnd\nEnd\n\
         Object Parent\nEnd\nChildObject Child Parent\nEnd",
        INILoadType::Overwrite,
    ).unwrap();
    let cloned = original.clone();
    let original_parent = original.admitted_template("Parent").unwrap();
    let cloned_parent = cloned.admitted_template("Parent").unwrap();
    let cloned_default = cloned.admitted_template("DefaultThingTemplate").unwrap();
    let cloned_child = cloned.admitted_template("Child").unwrap();
    let original_data = first_data(&original_parent);
    let cloned_data = first_data(&cloned_parent);

    assert!(!ModuleDataHandle::ptr_eq(original_data, cloned_data));
    assert!(ModuleDataHandle::ptr_eq(cloned_data, first_data(&cloned_default)));
    assert!(ModuleDataHandle::ptr_eq(cloned_data, first_data(&cloned_child)));
    let original_tag = original_data.read().get_module_tag_name_key();
    cloned_data.write().set_module_tag_name_key(original_tag + 100);
    assert_eq!(original_data.read().get_module_tag_name_key(), original_tag);
    assert_eq!(first_data(&cloned_child).read().get_module_tag_name_key(), original_tag + 100);
}

#[test]
fn cloned_session_rebinds_reskin_parents_and_sibling_equivalence() {
    let mut original = content();
    original.load_ini_text(
        "Object Parent\nEnd\n\
         ObjectReskin FirstSkin Parent\nEnd\n\
         ObjectReskin SecondSkin Parent\nEnd",
        INILoadType::Overwrite,
    ).unwrap();
    let cloned = original.clone();
    let original_parent = original.admitted_template("Parent").unwrap();
    let cloned_parent = cloned.admitted_template("Parent").unwrap();
    let first = cloned.admitted_template("FirstSkin").unwrap();
    let second = cloned.admitted_template("SecondSkin").unwrap();

    for skin in [&first, &second] {
        let parent = skin.template().get_reskinned_from().unwrap();
        assert!(Arc::ptr_eq(parent, cloned_parent.template_arc()));
        assert!(!Arc::ptr_eq(parent, original_parent.template_arc()));
        assert!(skin.template().is_equivalent_to(cloned_parent.template()));
    }
    assert!(first.template().is_equivalent_to(second.template()));
    assert!(second.template().is_equivalent_to(first.template()));
}

#[test]
fn receiving_transactions_keep_existing_data_identity() {
    let mut owner = content();
    owner.load_ini_text(
        "Object Resident\nDraw = ReceivingDraw ResidentTag\nEnd\nEnd",
        INILoadType::Overwrite,
    ).unwrap();
    let resident = owner.admitted_template("Resident").unwrap();
    let data = first_data(&resident).clone();
    owner.load_ini_text(
        "Object NewObject\nDraw = ReceivingDraw NewTag\nEnd\nEnd",
        INILoadType::Overwrite,
    ).unwrap();
    let after_success = owner.admitted_template("Resident").unwrap();
    assert!(ModuleDataHandle::ptr_eq(&data, first_data(&after_success)));

    assert!(owner.load_ini_text(
        "Object Invalid\nDraw = ReceivingDraw InvalidTag\nEnd\nUnknownField = Yes\nEnd",
        INILoadType::Overwrite,
    ).is_err());
    let after_failure = owner.admitted_template("Resident").unwrap();
    assert!(ModuleDataHandle::ptr_eq(&data, first_data(&after_failure)));
    data.write().set_module_tag_name_key(9876);
    assert_eq!(first_data(&after_failure).read().get_module_tag_name_key(), 9876);
}

#[test]
fn rejected_receiving_file_preserves_live_plans_namespace_and_module_xfer_list() {
    let mut owner = content();
    owner
        .load_ini_text(
            "Object Resident\nDraw = ReceivingDraw ResidentTag\nEnd\nEnd",
            INILoadType::Overwrite,
        )
        .unwrap();
    let resident = owner.admitted_template("Resident").unwrap();
    let mut expected = owner.modules.receiving_name_keys_mut().unwrap().clone();
    let before = owner.modules.retained_module_data_count();
    let error = owner.load_ini_text("Object Prefix\nDraw = ReceivingDraw PrefixTag\nEnd\nEnd\nObject Broken\nUnknownField = Yes\nEnd", INILoadType::Overwrite).unwrap_err();
    assert!(error.to_string().contains("Unknown Object field"), "{error}");
    assert!(owner.admitted_template("Prefix").is_none());
    assert!(owner.admitted_template("Broken").is_none());
    assert!(Arc::ptr_eq(
        &owner.admitted_template("Resident").unwrap(),
        &resident
    ));
    assert_eq!(owner.modules.retained_module_data_count(), before);
    assert_eq!(
        owner
            .modules
            .receiving_name_keys_mut()
            .unwrap()
            .name_to_key("AfterRejected"),
        expected.name_to_key("AfterRejected")
    );
    assert!(
        owner
            .load_ini_text(
                "Object Unterminated\nDraw = ReceivingDraw MissingEnd\nEnd",
                INILoadType::Overwrite
            )
            .is_err()
    );
    assert!(owner.admitted_template("Unterminated").is_none());
}

#[test]
fn named_object_batch_preserves_inheritance_and_rolls_back_a_late_file() {
    let mut owner = content();
    owner
        .load_ini_text(
            "Object Resident\nDraw = ReceivingDraw ResidentTag\nEnd\nEnd",
            INILoadType::Overwrite,
        )
        .unwrap();
    let resident = owner.admitted_template("Resident").unwrap();
    let count = owner.modules.retained_module_data_count();
    let parent = ("Parent.ini", "Object BatchParent\nDraw = ReceivingDraw ParentTag\nEnd\nEnd");
    let broken = ("Broken.ini", "Object Broken\nUnknownField = Yes\nEnd");
    let error = owner
        .load_ini_sources([parent, broken], INILoadType::Overwrite)
        .unwrap_err();
    assert!(error.to_string().contains("Receiving Object source 'Broken.ini'"));
    assert!(owner.admitted_template("BatchParent").is_none());
    assert_eq!(owner.modules.retained_module_data_count(), count);
    assert!(Arc::ptr_eq(&resident, &owner.admitted_template("Resident").unwrap()));

    let child = ("Child.ini", "ChildObject BatchChild BatchParent\nEnd");
    assert_eq!(
        owner.load_ini_sources([parent, child], INILoadType::Overwrite).unwrap(),
        2
    );
    let parent = owner.admitted_template("BatchParent").unwrap();
    let child = owner.admitted_template("BatchChild").unwrap();
    assert!(ModuleDataHandle::ptr_eq(first_data(&parent), first_data(&child)));
    assert!(Arc::ptr_eq(&resident, &owner.admitted_template("Resident").unwrap()));
}

#[test]
fn receiving_scalar_link_key_and_module_tag_share_source_order_without_peer_namespace() {
    let source = "Object ScalarA\nMaxSimultaneousLinkKey = OwnedGroup\nDraw = ReceivingDraw OwnedTag\nEnd\nEnd\nObject ScalarB\nMaxSimultaneousLinkKey = OwnedGroup\nEnd";
    let mut first = content();
    first
        .module_factory_mut()
        .receiving_name_keys_mut()
        .unwrap()
        .name_to_key("FirstPrefix");
    let mut peer = content();
    peer.module_factory_mut()
        .receiving_name_keys_mut()
        .unwrap()
        .name_to_key("PeerPrefixA");
    peer.module_factory_mut()
        .receiving_name_keys_mut()
        .unwrap()
        .name_to_key("PeerPrefixB");
    first.load_ini_text(source, INILoadType::Overwrite).unwrap();
    peer.load_ini_text(source, INILoadType::Overwrite).unwrap();
    let plan = first.admitted_template("ScalarA").unwrap();
    let group = plan.template().get_max_simultaneous_link_key();
    let tag = first_data(&plan).read().get_module_tag_name_key();
    assert!(
        group < tag,
        "scalar key precedes the subsequent module declaration/tag"
    );
    assert_eq!(
        first
            .module_factory_mut()
            .receiving_name_keys_mut()
            .unwrap()
            .key_to_name(group)
            .as_deref(),
        Some("OwnedGroup")
    );
    assert_eq!(
        first
            .module_factory_mut()
            .receiving_name_keys_mut()
            .unwrap()
            .key_to_name(tag)
            .as_deref(),
        Some("OwnedTag")
    );
    assert_eq!(
        first
            .admitted_template("ScalarB")
            .unwrap()
            .template()
            .get_max_simultaneous_link_key(),
        group
    );
    let peer_group = peer
        .admitted_template("ScalarA")
        .unwrap()
        .template()
        .get_max_simultaneous_link_key();
    assert_ne!(group, peer_group);
    assert_eq!(
        peer.module_factory_mut()
            .receiving_name_keys_mut()
            .unwrap()
            .key_to_name(peer_group)
            .as_deref(),
        Some("OwnedGroup")
    );
    let before = first
        .module_factory_mut()
        .receiving_name_keys_mut()
        .unwrap()
        .clone();
    let rejected = first.load_ini_text("Object Prefix\nMaxSimultaneousLinkKey = RejectedGroup\nEnd\nObject Bad\nUnknownField = Yes\nEnd",INILoadType::Overwrite);
    assert!(rejected.is_err());
    let next_expected = {
        let mut keys = before;
        keys.name_to_key("NextAfterRejected")
    };
    assert_eq!(
        first
            .module_factory_mut()
            .receiving_name_keys_mut()
            .unwrap()
            .name_to_key("NextAfterRejected"),
        next_expected
    );
    let mut legacy = ThingTemplate::new();
    let fields = [("MaxSimultaneousLinkKey".into(), "CompatibilityGroup".into())]
        .into_iter()
        .collect();
    legacy.parse_object_fields_from_ini(&fields).unwrap();
    assert_eq!(
        legacy.get_max_simultaneous_link_key(),
        crate::common::name_key_generator::NameKeyGenerator::name_to_key("CompatibilityGroup"),
        "explicit standalone compatibility retains its original namespace route"
    );
}

#[test]
fn receiving_production_facts_resolve_boot_forward_names_but_reject_late_override_names_and_unknown_science()
 {
    use crate::common::rts::science::{ScienceInfo, ScienceNameFacts, ScienceStore};
    let mut science_store = ScienceStore::new();
    science_store.add_science(ScienceInfo::new(701, "SCIENCE_Receiving"));
    let sciences = Arc::new(ScienceNameFacts::from_store(&science_store));
    let factory = ModuleFactory::new_receiving_with_sciences(NameKeyNamespace::new(), sciences);
    let mut owner = ReceivingModuleContent::new(factory);
    owner.load_ini_text("Object Candidate\nPrerequisites\nObject = Later\nScience = SCIENCE_Receiving\nEnd\nEnd",INILoadType::Overwrite).unwrap();
    assert!(
        owner.validate_production_prerequisites().is_err(),
        "boot is not complete yet"
    );
    owner
        .load_ini_text("Object Later\nEnd", INILoadType::Overwrite)
        .unwrap();
    owner.validate_production_prerequisites().unwrap();
    let before = owner.admitted_template("Candidate").unwrap();
    assert_eq!(
        before.production_prerequisites()[1].get_science_prereqs(),
        &[701]
    );
    let error = owner
        .load_ini_text(
            "Object Candidate\nPrerequisites\nObject = FutureMap\nEnd\nEnd\nObject FutureMap\nEnd",
            INILoadType::CreateOverrides,
        )
        .unwrap_err();
    assert!(error.to_string().contains("FutureMap"), "{error}");
    assert!(Arc::ptr_eq(
        &before,
        &owner.admitted_template("Candidate").unwrap()
    ));
    assert!(owner.admitted_template("FutureMap").is_none());
    let error = owner
        .load_ini_text(
            "Object Candidate\nPrerequisites\nScience = SCIENCE_Unknown\nEnd\nEnd",
            INILoadType::CreateOverrides,
        )
        .unwrap_err();
    assert!(
        error.to_string().contains("Unknown receiving science prerequisite"),
        "{error}"
    );
    assert!(Arc::ptr_eq(
        &before,
        &owner.admitted_template("Candidate").unwrap()
    ));
    let mut empty =
        ReceivingModuleContent::new(ModuleFactory::new_receiving(NameKeyNamespace::new()));
    assert!(
        empty
            .load_ini_text(
                "Object Unknown\nPrerequisites\nScience = SCIENCE_Receiving\nEnd\nEnd",
                INILoadType::Overwrite
            )
            .is_err(),
        "no application facts must not silently erase a science requirement"
    );
}

#[test]
fn receiving_editor_sorting_uses_original_first_token_and_rejects_unknown_first_value() {
    use crate::common::thing::thing_template::EditorSortingType;
    let mut owner = content();
    owner
        .load_ini_text(
            "Object RetailProp\nEditorSorting = MISC_MAN_MADE CLEARED_BY_BUILD\nEnd\n",
            INILoadType::Overwrite,
        )
        .expect("genuine CivilianProp first enum plus trailing token");
    let first = owner.admitted_template("RetailProp").unwrap();
    assert_eq!(
        first.template().get_editor_sorting(),
        EditorSortingType::MiscManMade
    );
    for value in [
        "MISC_NATURAL = CLEARED_BY_BUILD",
        "misc_natural\tCLEARED_BY_BUILD",
        "=MISC_NATURAL",
    ] {
        let source = format!("Object RetailProp\nEditorSorting = {value}\nEnd\n");
        owner
            .load_ini_text(&source, INILoadType::CreateOverrides)
            .expect("original standard separators and case-insensitive first token");
        assert_eq!(
            owner
                .admitted_template("RetailProp")
                .unwrap()
                .template()
                .get_editor_sorting(),
            EditorSortingType::MiscNatural
        );
    }
    let retained = owner.admitted_template("RetailProp").unwrap();
    for value in ["UNKNOWN_EDITOR_VALUE MISC_MAN_MADE", "=", ""] {
        let source = format!("Object RetailProp\nEditorSorting = {value}\nEnd\n");
        assert!(
            owner
                .load_ini_text(&source, INILoadType::CreateOverrides)
                .is_err(),
            "unknown or absent first enum must reject: {value}"
        );
        assert!(
            Arc::ptr_eq(&retained, &owner.admitted_template("RetailProp").unwrap()),
            "failed scalar admission leaves accepted owner unchanged"
        );
    }
}

#[test]
fn resolve_names_and_receiving_prerequisites_mark_build_facilities_without_command_center() {
    // C++ ThingTemplate.cpp:610-621, 1248-1272: every `Object = ...` line in
    // `Prerequisites` creates a `ProductionPrerequisite` entry in `m_prereqInfo`,
    // and `resolveNames` marks every template returned by
    // `getAllPossibleBuildFacilityTemplates` on its shared master even without
    // `KindOf = COMMANDCENTER`. Unreferenced structures stay `false`.
    let mut owner = content();
    owner
        .load_ini_text(
            "Object AltBarracksA\nKindOf = STRUCTURE\nEnd\n\
             Object AltBarracksB\nKindOf = STRUCTURE\nEnd\n\
             Object TechCenter\nKindOf = STRUCTURE\nEnd\n\
             Object UnrelatedBunker\nKindOf = STRUCTURE\nEnd\n\
             Object LaterOverrideFacility\nKindOf = STRUCTURE\nEnd\n\
             Object EliteInfantry\n\
               KindOf = INFANTRY\n\
               Prerequisites\n\
                 Object = AltBarracksA AltBarracksB\n\
                 Object = TechCenter\n\
               End\n\
             End\n",
            INILoadType::Overwrite,
        )
        .unwrap();
    owner.validate_production_prerequisites().unwrap();

    assert!(
        owner
            .master_template("AltBarracksA")
            .unwrap()
            .template()
            .is_build_facility()
    );
    assert!(
        owner
            .master_template("AltBarracksB")
            .unwrap()
            .template()
            .is_build_facility()
    );
    assert!(
        owner
            .master_template("TechCenter")
            .unwrap()
            .template()
            .is_build_facility(),
        "each Object line in Prerequisites is its own ProductionPrerequisite entry in C++"
    );
    assert!(
        !owner
            .master_template("UnrelatedBunker")
            .unwrap()
            .template()
            .is_build_facility(),
        "unreferenced structure without COMMANDCENTER is not a build facility"
    );
    assert!(
        !owner
            .master_template("LaterOverrideFacility")
            .unwrap()
            .template()
            .is_build_facility()
    );

    // Override declaration referencing a new facility marks that facility's shared master.
    owner
        .load_ini_text(
            "Object EliteInfantry\n\
               Prerequisites\n\
                 Object = LaterOverrideFacility\n\
               End\n\
             End\n",
            INILoadType::CreateOverrides,
        )
        .unwrap();
    assert!(
        owner
            .master_template("LaterOverrideFacility")
            .unwrap()
            .template()
            .is_build_facility()
    );

    // Compatibility ThingFactory + ThingTemplate::resolve_names marks the first
    // OR group of a ProductionPrerequisite and stops at a non-OR entry.
    let services = Arc::new(crate::common::common_services::CommonServices::new());
    crate::common::common_services::with_common_services(&services, || {
        use crate::common::rts::ProductionPrerequisite;
        use crate::common::thing::thing_factory::{ThingFactory, get_thing_factory};
        let mut factory = ThingFactory::new();
        factory.load_ini_text(
            "Object CompatBarracks\nKindOf = STRUCTURE\nEnd\n\
             Object CompatAltBarracks\nKindOf = STRUCTURE\nEnd\n\
             Object CompatNonOrUnit\nKindOf = STRUCTURE\nEnd\n\
             Object CompatUnit\nKindOf = INFANTRY\nEnd\n",
        );
        let mut unit = (*factory.find_template("CompatUnit", false).unwrap()).clone();
        let mut prereq = ProductionPrerequisite::new();
        prereq.add_unit_prereq("CompatBarracks".to_string(), false);
        prereq.add_unit_prereq("CompatAltBarracks".to_string(), true);
        prereq.add_unit_prereq("CompatNonOrUnit".to_string(), false);
        unit.add_prereq(prereq);
        *get_thing_factory().unwrap() = Some(factory);

        unit.resolve_names();

        let guard = get_thing_factory().unwrap();
        let factory = guard.as_ref().unwrap();
        assert!(
            factory
                .find_template("CompatBarracks", false)
                .unwrap()
                .is_build_facility()
        );
        assert!(
            factory
                .find_template("CompatAltBarracks", false)
                .unwrap()
                .is_build_facility()
        );
        assert!(
            !factory
                .find_template("CompatNonOrUnit", false)
                .unwrap()
                .is_build_facility()
        );
    });
}

#[test]
fn receiving_catalog_versions_are_frozen_while_detached_views_keep_real_override_slots() {
    let mut owner = content();
    owner
        .load_ini_text(
            "Object DefaultThingTemplate\nScale = 2.0\nDraw = ReceivingDraw DefaultTag\nEnd\nEnd\n\
         Object Parent\nBuildCost = 700\nEnd\n\
         ChildObject Child Parent\nEnd\n\
         ObjectReskin Skin Parent\nFenceWidth = 5.0\nEnd\n",
            INILoadType::Overwrite,
        )
        .expect("actual owned default/child/reskin producer");
    let parent = owner.admitted_template("Parent").unwrap();
    let peer = owner.clone();
    for name in ["DefaultThingTemplate", "Parent", "Child", "Skin"] {
        let plan = owner.admitted_template(name).unwrap();
        assert!(plan.template().has_frozen_override_link(), "{name}");
        assert!(plan.template().get_next_override().is_none(), "{name}");
        assert!(
            ModuleDataHandle::ptr_eq(first_data(&plan), first_data(&parent)),
            "{name}"
        );
    }
    assert_eq!(
        owner.admitted_template("Skin").unwrap().reskin_name(),
        Some("Parent")
    );
    let mut view = owner.compatibility_template_view();
    for name in ["DefaultThingTemplate", "Parent", "Child", "Skin"] {
        let template = view.find_template(name, false).unwrap();
        assert!(!template.has_frozen_override_link(), "view {name}");
        assert!(ModuleDataHandle::ptr_eq(
            first_data(&parent),
            template.get_draw_module_info().get_nth_data(0).unwrap()
        ));
    }
    let view_parent = view.find_template("Parent", false).unwrap();
    let view_override = view.new_override(Arc::clone(&view_parent)).unwrap();
    assert!(Arc::ptr_eq(
        &view_parent.get_next_override().unwrap(),
        &view_override
    ));
    assert!(!view_override.has_frozen_override_link());
    assert!(parent.template().get_next_override().is_none());
    assert!(
        peer.admitted_template("Parent")
            .unwrap()
            .template()
            .has_frozen_override_link()
    );
    owner
        .load_ini_text(
            "Object Parent\nBuildCost = 900\nEnd\nObject MapOnly\nEnd\n",
            INILoadType::CreateOverrides,
        )
        .unwrap();
    assert!(
        owner
            .admitted_template("Parent")
            .unwrap()
            .template()
            .has_frozen_override_link()
    );
    assert!(
        owner
            .admitted_template("MapOnly")
            .unwrap()
            .template()
            .has_frozen_override_link()
    );
    assert_eq!(
        owner
            .admitted_template("Parent")
            .unwrap()
            .template()
            .get_build_cost(),
        900
    );
    assert_eq!(parent.template().get_build_cost(), 700);
    owner.reset_map_overrides();
    assert!(Arc::ptr_eq(
        &owner.admitted_template("Parent").unwrap(),
        &parent
    ));
    assert!(owner.admitted_template("MapOnly").is_none());
    assert!(!Arc::ptr_eq(
        &peer.admitted_template("Parent").unwrap(),
        &parent
    ));
    // Detached-view reskin parent rebinding remains the separate hq-uwrah contract.
}

#[test]
fn map_overrides_dispatch_science_action_and_object_blocks_in_strict_file_order() {
    // C++ GameLogic.cpp:2404-2416 + INI.cpp:342-375:
    // map.ini and solo.ini dispatch each top-level block in file order, so an
    // Object override only sees Science / Action blocks declared before it.
    let mut owner = content();
    owner
        .load_ini_text("Object UnitA\nBuildCost = 100\nEnd\n", INILoadType::Overwrite)
        .unwrap();

    // 1. Object referencing a Science declared LATER in the same map.ini must fail
    //    (previously passed because Rust ran all Science overrides before all Objects).
    let object_before_science = vec![
        "Object UnitA\n\
           Prerequisites\n\
             Science = SCIENCE_LateMapScience\n\
           End\n\
         End\n\
         Science SCIENCE_LateMapScience\n\
           SciencePurchasePointCost = 1\n\
           IsGrantable = Yes\n\
         End\n"
            .to_string(),
    ];
    assert!(
        owner
            .apply_map_overrides(&object_before_science, |_| Ok(()))
            .is_err(),
        "Object override must not see Science declared later in the same map.ini"
    );

    // 2. Object in map.ini referencing a Science declared in solo.ini (second source)
    //    must also fail.
    let object_in_map_science_in_solo = vec![
        "Object UnitA\n\
           Prerequisites\n\
             Science = SCIENCE_SoloOnlyScience\n\
           End\n\
         End\n"
            .to_string(),
        "Science SCIENCE_SoloOnlyScience\n\
           SciencePurchasePointCost = 1\n\
           IsGrantable = Yes\n\
         End\n"
            .to_string(),
    ];
    assert!(
        owner
            .apply_map_overrides(&object_in_map_science_in_solo, |_| Ok(()))
            .is_err(),
        "map.ini Object override must not see Science declared later in solo.ini"
    );

    // 3. Science declared BEFORE Object (even after an unrelated nested FXList block)
    //    is immediately visible to both CommandButton and Object overrides, and a
    //    solo.ini Object can reference a map.ini Science.
    let ordered_sources = vec![
        "FXList MapFX\n\
           Sound\n\
             Name = SomeSound\n\
           End\n\
         End\n\
         Science SCIENCE_MapFirst\n\
           SciencePurchasePointCost = 1\n\
           IsGrantable = Yes\n\
         End\n\
         CommandButton CmdMapBtn\n\
           Command = SPECIAL_POWER\n\
           Science = SCIENCE_MapFirst\n\
         End\n\
         CommandSet CmdMapSet\n\
           1 = CmdMapBtn\n\
         End\n\
         Object UnitA\n\
           BuildCost = 250\n\
           Prerequisites\n\
             Science = SCIENCE_MapFirst\n\
           End\n\
         End\n"
            .to_string(),
        "Object UnitA\n\
           BuildCost = 300\n\
           Prerequisites\n\
             Science = SCIENCE_MapFirst\n\
           End\n\
         End\n"
            .to_string(),
    ];
    owner
        .apply_map_overrides(&ordered_sources, |draft| {
            let science = draft
                .science_type("SCIENCE_MapFirst")
                .expect("map.ini Science must be admitted");
            let effective = draft.admitted_template("UnitA").unwrap();
            assert_eq!(effective.template().get_build_cost(), 300);
            assert!(
                effective
                    .production_prerequisites()
                    .iter()
                    .any(|p| p.requires_science(science)),
                "Object override must resolve Science declared earlier in file order"
            );
            assert!(
                draft
                    .action_definitions()
                    .sets
                    .find_command_set("CmdMapSet")
                    .is_some(),
                "CommandSet declared after CommandButton must resolve"
            );
            Ok(())
        })
        .unwrap();
}

