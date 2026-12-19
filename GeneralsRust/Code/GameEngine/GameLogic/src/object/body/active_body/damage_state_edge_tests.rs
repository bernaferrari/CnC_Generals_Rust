use super::{ActiveBody, BodyDamageType};

#[test]
fn nonpositive_maximum_uses_original_ieee_ratio_branches() {
    // ActiveBody.cpp:83-112 has no nonpositive-maximum special case.
    for (health, maximum, expected) in [
        (0.0, 0.0, BodyDamageType::Rubble),
        (1.0, 0.0, BodyDamageType::Pristine),
        (-1.0, 0.0, BodyDamageType::Rubble),
        (1.0, -1.0, BodyDamageType::Rubble),
        (-0.25, -1.0, BodyDamageType::Damaged),
        (-0.05, -1.0, BodyDamageType::ReallyDamaged),
        (f32::NAN, 100.0, BodyDamageType::Rubble),
    ] {
        assert_eq!(
            ActiveBody::calc_damage_state(health, maximum, false, 0.5, 0.1),
            expected,
            "health={health}, maximum={maximum}"
        );
    }
}

#[test]
fn direct_set_damage_state_rubble_applies_structure_rubble_pose() {
    use super::{ActiveBodyModuleData, BodyDefinitionCatalog, BodyModuleInterface};
    use crate::common::types::ThingTemplate;
    use crate::common::{DefaultThingTemplate, KindOf, ObjectStatusMaskType};
    use crate::object::registry::OBJECT_REGISTRY;
    use crate::object::Object;
    use std::sync::{Arc, RwLock};

    let _lock = crate::test_sync::lock();
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    let world = crate::system::engine_stores::new_world_services();
    game_engine::common::common_services::with_common_services(&common, || {
        crate::system::engine_stores::with_world_services(&world, || {
            OBJECT_REGISTRY.clear();
            let mut tmpl = DefaultThingTemplate::new("TestRubbleStructure".to_string());
            tmpl.add_kind_of(KindOf::Structure);
            let tmpl_arc: Arc<dyn ThingTemplate> = Arc::new(tmpl);

            let owner_id = 91_801;
            let mut obj = Object::new_test_from_template(owner_id, 100.0, Arc::clone(&tmpl_arc));
            obj.set_geometry_info_z(40.0);
            let owner = Arc::new(RwLock::new(obj));
            OBJECT_REGISTRY.register_object(owner_id, &owner);

            let mut data = ActiveBodyModuleData::default();
            data.max_health = 100.0;
            data.initial_health = 100.0;
            let mut body = ActiveBody::new_with_owner(data, owner_id);
            let rules = game_engine::common::global_data::GlobalData::default();
            let catalog = BodyDefinitionCatalog::new(
                Some(&rules),
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            )
            .expect("catalog");
            body.bind_object_template_with_definitions(Arc::clone(&tmpl_arc), Arc::new(catalog))
                .expect("bind definitions");

            assert_eq!(
                owner
                    .read()
                    .expect("owner")
                    .get_geometry_info()
                    .get_max_height_above_position(),
                40.0
            );
            body.set_damage_state(BodyDamageType::Rubble)
                .expect("set_damage_state(Rubble)");

            assert_eq!(body.get_damage_state(), BodyDamageType::Rubble);
            let owner_guard = owner.read().expect("owner after rubble");
            assert!(
                owner_guard
                    .get_geometry_info()
                    .get_max_height_above_position()
                    < 40.0,
                "C++ ActiveBody.cpp:199 collapses structure geometry Z to rubble height"
            );
            assert!(
                owner_guard
                    .get_status_bits()
                    .contains(ObjectStatusMaskType::NO_COLLISIONS),
                "C++ ActiveBody.cpp:209 stamps OBJECT_STATUS_NO_COLLISIONS on structure rubble"
            );
            drop(owner_guard);
            OBJECT_REGISTRY.clear();
            std::mem::forget(owner);
        });
    });
}
