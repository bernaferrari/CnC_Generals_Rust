//! ModuleFactory.cpp:610-665 returns the actual constructed module. A failed
//! Rust constructor must not become a successful empty replacement behavior.
use super::*;
use crate::common::ThingTemplate;
use crate::object::behavior::flammable_update::FlammableUpdate;
use generals_sim::fire_spread::FlammableUpdateModuleData;
use game_engine::common::thing::module::{BaseModuleData, ModuleInterfaceType};
use game_engine::common::thing::module_factory::ModuleFactory;

const FAILURE: &str = "authored constructor initialization control";
const NAME: &str = "InitializationFailureControl";
fn rejecting_constructor(
    _owner: Arc<RwLock<crate::object::Object>>,
    _data: ModuleDataHandle,
) -> Result<FlammableUpdate, Box<dyn std::error::Error + Send + Sync>> {
    Err(FAILURE.into())
}
fn rejecting_factory(thing: Arc<dyn ModuleThing>, data: ModuleDataHandle) -> Box<dyn Module> {
    active_behavior_module::<FlammableUpdate, FlammableUpdateModuleData>(
        thing,
        data,
        NAME,
        rejecting_constructor,
    )
}
fn catalog() -> ModuleFactory {
    let mut factory = ModuleFactory::new();
    factory.add_module_internal(
        Some(rejecting_factory),
        None,
        ModuleType::Behavior,
        NAME,
        ModuleInterfaceType::UPDATE,
    );
    factory
}
fn supplied_owner(id: u32) -> (Arc<RwLock<crate::object::Object>>, Arc<dyn ModuleThing>) {
    let owner = Arc::new(RwLock::new(crate::object::Object::new_test(id, 100.0)));
    let thing: Arc<dyn ModuleThing> = Arc::new(crate::object::ObjectThingHandle::new(&owner));
    (owner, thing)
}

#[test]
fn actual_factory_preserves_constructor_error_without_installing_replacement() {
    let (owner, thing) = supplied_owner(0xFACA_0001);
    let data = ModuleDataHandle::new(FlammableUpdateModuleData::default());
    let before = owner.read().unwrap().behavior_modules().len();
    let error = catalog()
        .new_module(thing, NAME, data, ModuleType::Behavior)
        .err()
        .expect("actual constructor failure must fail factory construction");
    assert!(error.contains(FAILURE), "{error}");
    assert!(error.contains(NAME), "{error}");
    assert_eq!(owner.read().unwrap().behavior_modules().len(), before);
}

#[test]
fn actual_factory_rejects_wrong_data_without_panicking_or_constructing() {
    let (owner, thing) = supplied_owner(0xFACA_0002);
    let data = ModuleDataHandle::new(BaseModuleData::new());
    let before = owner.read().unwrap().behavior_modules().len();
    let error = catalog()
        .new_module(thing, NAME, data, ModuleType::Behavior)
        .err()
        .expect("wrong data must fail the real factory");
    assert!(error.contains("expected module data"), "{error}");
    assert!(
        !error.contains(FAILURE),
        "constructor cannot run before data validation"
    );
    assert_eq!(owner.read().unwrap().behavior_modules().len(), before);
}

#[test]
fn body_factory_exposes_the_original_mutable_definition() {
    let (_owner, thing) = supplied_owner(0xFACA_0005);
    let data = ModuleDataHandle::new(crate::object::body::body_module::BodyModuleData::default());
    let module = body::inactive_body_module_factory(thing, data.clone());
    let tag = NameKeyGenerator::name_to_key("UpdatedBodyTag");
    data.write().set_module_tag_name_key(tag);
    assert_eq!(module.get_module_tag_name_key(), tag);
    assert_eq!(module.get_module_data().get_module_tag_name_key(), tag);
}

#[test]
fn cave_factory_uses_the_supplied_owner_when_a_foreign_world_is_active() {
    use crate::contain_module_overrides::contain::{
        ContainModuleDataAdapter, cave_contain_module_factory,
    };
    use crate::object::contain::CaveContainModuleData;
    use crate::system::engine_stores::{EngineStores, with_active_stores};

    let receiving = Arc::new(EngineStores::new_for_world());
    let foreign = Arc::new(EngineStores::new_for_world());
    let mut scheduler = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(&receiving));
    let foreign_logic = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(&foreign));
    with_active_stores(&foreign, || {
        let owner = Arc::new(RwLock::new(crate::object::Object::new_test(0xFACA_0003, 100.0)));
        let thing: Arc<dyn ModuleThing> = Arc::new(
            crate::object::ObjectThingHandle::with_world(&owner, Some(crate::object::ObjectWorld::of(receiving.services()))),
        );
        let mut data = CaveContainModuleData::default();
        data.cave_index_data = 4;
        let data = ModuleDataHandle::new(ContainModuleDataAdapter::new(data));
        let mut module = cave_contain_module_factory(thing, data.clone());
        let tag = NameKeyGenerator::name_to_key("UpdatedCaveTag");
        data.write().set_module_tag_name_key(tag);
        assert_eq!(module.get_module_tag_name_key(), tag);
        assert_eq!(module.get_module_data().get_module_tag_name_key(), tag);
        let contain = crate::contain_module_overrides::contain_handle_for_module(module.as_ref()).unwrap();
        contain.lock().unwrap()
            .on_owner_created_with_cave(scheduler.cave_system_mut())
            .unwrap()
            .unwrap();
        assert_eq!(scheduler.cave_system().registered_indices(), vec![4]);
        assert!(foreign_logic.cave_system().registered_indices().is_empty());

        // Exercise the same owner propagation through actual native object
        // assembly, not only through the module constructor.
        let cave_mask = ModuleInterfaceType(ModuleInterfaceType::CONTAIN.0 | ModuleInterfaceType::CREATE.0);
        let mut catalog = ModuleFactory::new();
        catalog.add_module_internal(
            Some(cave_contain_module_factory), None, ModuleType::Behavior,
            "CaveContain", cave_mask,
        );
        let mut native_data = CaveContainModuleData::default();
        native_data.cave_index_data = 5;
        let template: Arc<dyn ThingTemplate> = Arc::new(FailingTemplate {
            base: crate::common::DefaultThingTemplate::new("OwnedCaveFactory".into()),
            modules: vec![crate::common::TemplateModuleInfo {
                name: "CaveContain".into(),
                module_tag: "OwnedCave".into(),
                data: ModuleDataHandle::new(ContainModuleDataAdapter::new(native_data)),
                interface_mask: cave_mask,
            }],
        });
        let bodies = Arc::new(crate::object::body::active_body::BodyDefinitionCatalog::new(
            Some(&game_engine::common::global_data::GlobalData::default()),
            std::collections::HashMap::new(), std::collections::HashMap::new(),
        ).unwrap());
        let mut objects = crate::object::object_factory::ObjectFactory::new();
        let id = objects.prepare_object_owned(
            &mut scheduler, template, Coord3D::ZERO, None,
            crate::object::object_factory::ObjectCreationFlags::NO_AI,
            &mut |_name: &str| Ok(None), bodies, &catalog,
            Some(false),
        ).expect("owned cave assembly");
        let object = objects.get_object(id).unwrap().get_base_object().unwrap();
        object.write().unwrap().on_build_complete();
        let tracker = scheduler.cave_system().get_tunnel_tracker_for_cave_index(5).unwrap();
        assert_eq!(tracker.read().unwrap().get_tunnel_count(), 1);
        assert_eq!(scheduler.cave_system().registered_indices(), vec![4, 5]);
        assert!(foreign_logic.cave_system().registered_indices().is_empty());
    });
}

#[test]
fn cave_index_script_without_a_driving_logic_fails_closed_with_foreign_world_active() {
    use crate::object::contain::{CaveContain, CaveContainModuleData};
    use crate::scripting::core::{Parameter, ParameterType, ScriptAction, ScriptActionType};
    use crate::scripting::engine::ScriptEngine;
    use crate::scripting::executor::ScriptActionDispatcher;
    use generals_sim::scripting::context::ScriptContext;
    use crate::system::engine_stores::{EngineStores, with_active_stores};
    use std::cell::RefCell;

    let receiving = Arc::new(EngineStores::new_for_world());
    let foreign = Arc::new(EngineStores::new_for_world());
    let mut receiving_logic = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(&receiving));
    let mut foreign_logic = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(&foreign));
    let id = 0xFACA_0004;
    let mut owners = Vec::new();
    for (world, logic) in [(&receiving, &mut receiving_logic), (&foreign, &mut foreign_logic)] {
        let owner = Arc::new(RwLock::new(crate::object::Object::new_test(id, 100.0)));
        let data = ModuleDataHandle::new(ContainModuleDataAdapter::new(CaveContainModuleData::default()));
        let mut cave = CaveContain::new(Arc::downgrade(&owner), data, crate::object::ObjectWorld::of(world.services())).unwrap();
        cave.on_build_complete_in(logic.cave_system_mut()).unwrap();
        owner.write().unwrap().set_contain(Some(Arc::new(Mutex::new(cave))));
        world.services().object_registry().register_object(id, &owner);
        world.services().scripts().named_objects().register_named_object("Cave".into(), id).unwrap();
        owners.push(owner);
    }
    let receiving_old = receiving_logic.cave_system().get_tunnel_tracker_for_cave_index(0).unwrap();
    receiving_old.write().unwrap().add_to_contain_list(123).unwrap();
    let foreign_old = foreign_logic.cave_system().get_tunnel_tracker_for_cave_index(0).unwrap();
    foreign_old.write().unwrap().add_to_contain_list(123).unwrap();

    // The explicit driving-Logic boundary still switches the receiving cave.
    receiving_old.write().unwrap().remove_from_contain(123, false).unwrap();
    {
        let owner = owners[0].read().unwrap();
        let contain = owner.get_contain().unwrap();
        contain.lock().unwrap()
            .try_to_set_cave_index(2, receiving_logic.cave_system_mut())
            .unwrap();
    }
    assert_eq!(receiving_logic.cave_system().registered_indices(), vec![0, 2]);
    assert_eq!(foreign_logic.cave_system().registered_indices(), vec![0]);

    // Legacy ownerless dispatch has no GameLogic cave to borrow. Even with a
    // foreign world published it must not mutate either world's trackers.
    receiving_old.write().unwrap().add_to_contain_list(123).unwrap();
    let engine = ScriptEngine::new_with_services(receiving.services()).unwrap();
    let state = RefCell::new(ScriptContext::at_frame(0));
    let mut action = ScriptAction::new(ScriptActionType::SetCaveIndex);
    action.add_parameter(Parameter::with_string(ParameterType::Unit, "Cave".into())).unwrap();
    action.add_parameter(Parameter::with_int(ParameterType::Int, 3)).unwrap();
    with_active_stores(&foreign, || {
        let mut dispatcher = ScriptActionDispatcher::new(&engine, &state);
        dispatcher.execute_action(&action).unwrap();
    });
    assert_eq!(receiving_logic.cave_system().registered_indices(), vec![0, 2]);
    assert_eq!(receiving_old.read().unwrap().get_contain_count().unwrap(), 1);
    assert_eq!(foreign_logic.cave_system().registered_indices(), vec![0]);
    assert_eq!(foreign_old.read().unwrap().get_tunnel_count(), 1);
    drop(owners);
}

struct FailingTemplate {
    base: crate::common::DefaultThingTemplate,
    modules: Vec<crate::common::TemplateModuleInfo>,
}
impl std::fmt::Debug for FailingTemplate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FailingTemplate")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}
impl crate::common::ThingTemplate for FailingTemplate {
    fn get_name(&self) -> &AsciiString {
        self.base.get_name()
    }
    fn get_template_geometry_info(&self) -> crate::common::GeometryInfo {
        self.base.get_template_geometry_info()
    }
    fn calc_vision_range(&self) -> f32 {
        self.base.calc_vision_range()
    }
    fn calc_shroud_clearing_range(&self) -> f32 {
        self.base.calc_shroud_clearing_range()
    }
    fn is_kind_of(&self, kind: crate::common::KindOf) -> bool {
        self.base.is_kind_of(kind)
    }
    fn get_behavior_module_info(&self) -> &[crate::common::TemplateModuleInfo] {
        &self.modules
    }
}

#[test]
fn failed_native_factory_assembly_does_not_admit_object_or_schedule() {
    use crate::common::ThingTemplate;
    use crate::object::body::active_body::BodyDefinitionCatalog;
    use crate::object::object_factory::{ObjectCreationFlags, ObjectFactory};
    use std::collections::HashMap;
    let template: Arc<dyn ThingTemplate> = Arc::new(FailingTemplate {
        base: crate::common::DefaultThingTemplate::new("FailedFactoryOwner".into()),
        modules: vec![crate::common::TemplateModuleInfo {
            name: NAME.into(),
            module_tag: "InvalidConstructor".into(),
            data: ModuleDataHandle::new(FlammableUpdateModuleData::default()),
            interface_mask: ModuleInterfaceType::UPDATE,
        }],
    });
    let bodies = Arc::new(
        BodyDefinitionCatalog::new(
            Some(&game_engine::common::global_data::GlobalData::default()),
            HashMap::new(),
            HashMap::new(),
        )
        .unwrap(),
    );
    let mut factory = ObjectFactory::new();
    let mut scheduler = crate::system::game_logic::GameLogic::new();
    let mut lookup = |_name: &str| Ok(None);
    let error = factory
        .prepare_object_owned(
            &mut scheduler,
            template,
            Coord3D::ZERO,
            None,
            ObjectCreationFlags::NO_AI,
            &mut lookup,
            bodies,
            &catalog(),
            Some(false),
        )
        .err()
        .expect("failed module must abort unpublished object assembly");
    assert!(error.to_string().contains(FAILURE), "{error}");
    assert_eq!(factory.get_statistics().total_objects, 0);
    assert_eq!(factory.get_statistics().total_created, 0);
    assert!(factory.get_object(1).is_none());
    assert!(scheduler.get_all_object_ids().is_empty());
    assert_eq!(scheduler.iter_all_objects().count(), 0);
    assert_eq!(scheduler.sleepy_update_count(), 0);
}

#[test]
fn cave_factory_fails_without_a_receiving_world_instead_of_using_the_published_one() {
    use crate::contain_module_overrides::contain::{
        ContainModuleDataAdapter, cave_contain_module_factory,
    };
    use crate::object::contain::CaveContainModuleData;
    use crate::system::engine_stores::{EngineStores, with_active_stores};

    let published = Arc::new(EngineStores::new_for_world());
    let published_logic = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(&published));
    with_active_stores(&published, || {
        let (_owner, thing) = supplied_owner(0xFACA_0006);
        let mut data = CaveContainModuleData::default();
        data.cave_index_data = 6;
        let data = ModuleDataHandle::new(ContainModuleDataAdapter::new(data));
        let mut catalog = ModuleFactory::new();
        catalog.add_module_internal(
            Some(cave_contain_module_factory),
            None,
            ModuleType::Behavior,
            "CaveContain",
            ModuleInterfaceType(ModuleInterfaceType::CONTAIN.0 | ModuleInterfaceType::CREATE.0),
        );
        let error = catalog
            .new_module(thing, "CaveContain", data, ModuleType::Behavior)
            .err()
            .expect("a cave without its world's CaveSystem must fail construction");
        assert!(error.contains("receiving world's CaveSystem"), "{error}");
    });
    assert!(
        published_logic.cave_system().registered_indices().is_empty(),
        "C++ TheCaveSystem of another world is never borrowed"
    );
}
