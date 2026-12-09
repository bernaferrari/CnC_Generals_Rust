//! Actual saved Overlord redirection and installed authored child interface.
use super::*;
use crate::modules::{ContainAdmissionTarget, contain_admission_with_lookup};
use crate::object::contain::{OverlordContain, OverlordContainModuleData};
use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
use std::io::Cursor;
use std::sync::OnceLock;
fn raw(name: &str, id: ObjectID) -> Object {
    static DEFINITIONS: OnceLock<()> = OnceLock::new();
    DEFINITIONS.get_or_init(|| {
        if get_thing_factory().unwrap().is_none() { init_thing_factory().unwrap(); }
        if get_module_factory().unwrap().is_none() { init_module_factory().unwrap(); }
        crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        let mut text = String::from("Object ThirdOwnerHull\n KindOf = VEHICLE\nEnd\nObject ThirdOwnerInfantry\n KindOf = INFANTRY\n TransportSlotCount = 1\nEnd\nObject ThirdOwnerVehicle\n KindOf = VEHICLE\n TransportSlotCount = 1\nEnd\n");
        for (name, slots) in [("ThirdOwnerBunker",2),("ThirdOwnerFull",0)] {
            text.push_str(&format!("Object {name}\n KindOf = VEHICLE\n Behavior = TransportContain Cargo\n Slots = {slots}\n AllowInsideKindOf = INFANTRY\n AllowNeutralInside = Yes\n End\nEnd\n"));
        }
        assert_eq!(get_thing_factory().unwrap().as_mut().unwrap().load_ini_text(&text),5);
    });
    Object::new_raw(
        crate::helpers::TheThingFactory::find_template(name).unwrap(),
        id,
        crate::common::types::ObjectStatusMaskType::NONE,
        None,
    )
}
fn installed(name: &str) -> Arc<RwLock<Object>> {
    let child = Arc::new(RwLock::new(raw(name, 7312)));
    let template = crate::helpers::TheThingFactory::find_template(name).unwrap();
    Object::init_modules_with_harness_catalog_for_test(&child, template.as_ref()).unwrap();
    child.write().unwrap().contained_by_id = 7311;
    child
}
fn redirected(hull: &Arc<RwLock<Object>>) -> OverlordContain {
    let mut definition = OverlordContainModuleData::default();
    definition.base.slot_capacity = 1;
    definition.base.base.allow_inside_kind_of = KindOf::Vehicle.cpp_mask();
    let data = ModuleDataHandle::new(
        crate::contain_module_overrides::ContainModuleDataAdapter::new(definition),
    );
    let mut module = crate::object::contain::bound_to_test_world(OverlordContain::new(Arc::downgrade(hull), data).unwrap());
    let mut saved = module.save_state().unwrap();
    saved.insert("redirection_activated".into(), vec![1]);
    module.load_state(&saved).unwrap();
    module.base.base.contained_object_ids.push(7312);
    module
}
