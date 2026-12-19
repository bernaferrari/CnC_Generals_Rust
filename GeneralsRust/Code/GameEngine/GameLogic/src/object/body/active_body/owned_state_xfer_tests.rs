use super::*;
use std::io::Cursor;

fn create_test_active_body() -> ActiveBody {
    let mut module_data = ActiveBodyModuleData::default();
    module_data.max_health = 100.0;
    module_data.initial_health = 100.0;
    module_data.subdual_damage_cap = 50.0;
    module_data.subdual_damage_heal_rate = 30;
    module_data.subdual_damage_heal_amount = 10.0;

    ActiveBody::new(module_data)
}
#[test]
fn admitted_derived_definition_changes_are_visible_to_active_body() {
    let data = super::super::structure_body::StructureBodyModuleData::default();
    let handle = ModuleDataHandle::new(data.clone());
    let mut body = ActiveBody::new_inert_with_owner(data.base, INVALID_ID);
    body.bind_module_data(handle.clone());
    assert!(!body.can_be_subdued());
    {
        let mut data = handle.write();
        (&mut *data as &mut dyn std::any::Any)
            .downcast_mut::<super::super::structure_body::StructureBodyModuleData>()
            .unwrap()
            .base
            .subdual_damage_cap = 25.0;
    }
    assert!(body.can_be_subdued());
}
