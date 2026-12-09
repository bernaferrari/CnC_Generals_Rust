use super::*;
use crate::common::thing::module::{BaseModuleData, ModuleDataHandle, ModuleDataRead};

#[derive(Debug)]
struct Owner;
impl Thing for Owner {}

struct MarkerModule {
    data: ModuleDataHandle,
    marker: u32,
}

impl Module for MarkerModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.marker
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}


fn create_module(_: Arc<dyn Thing>, data: ModuleDataHandle) -> Box<dyn Module> {
    Box::new(MarkerModule { data, marker: 1 })
}

fn create_other_module(_: Arc<dyn Thing>, data: ModuleDataHandle) -> Box<dyn Module> {
    Box::new(MarkerModule { data, marker: 2 })
}

fn create_data(_: Option<&mut INI>) -> Box<dyn ModuleData> {
    Box::new(BaseModuleData::new())
}

fn rejected_data(ini: Option<&mut INI>) -> Result<Box<dyn ModuleData>, INIError> {
    let ini = ini.unwrap();
    ini.name_to_key("Existing");
    ini.name_to_key("RejectedParserName");
    Err(INIError::UnknownToken)
}

fn accepted_data(_: Option<&mut INI>) -> Result<Box<dyn ModuleData>, INIError> {
    Ok(Box::new(BaseModuleData::new()))
}

#[test]
fn rejected_module_admission_does_not_consume_owner_names_or_register_data() {
    let mut keys = crate::common::name_key_generator::NameKeyNamespace::new();
    assert_eq!(keys.name_to_key("Existing"), 1);
    let mut factory = ModuleFactory::new_receiving(keys);
    factory.register_fallible_data_constructor("Rejected", ModuleType::Behavior, rejected_data);
    factory.register_fallible_data_constructor("Accepted", ModuleType::Behavior, accepted_data);

    assert!(matches!(factory.new_module_data_from_ini_strict(
        None, "Missing", ModuleType::Behavior, "MissingTag",
    ), Err(ReceivingModuleError::Message(_))));
    let mut ini = INI::new();
    assert!(matches!(factory.new_module_data_from_ini(
        Some(&mut ini), "Rejected", ModuleType::Behavior, "RejectedTag",
    ), Err(ReceivingModuleError::Ini(INIError::UnknownToken))));
    assert!(factory.module_data_list.is_empty());
    let keys = factory.runtime_name_keys.as_ref().unwrap();
    assert_eq!(keys.key_for_name("Existing"), Some(1));
    assert_eq!(keys.key_for_name(&format!("{}Missing", ModuleType::Behavior as u8)), None);
    assert_eq!(keys.key_for_name(&format!("{}Rejected", ModuleType::Behavior as u8)), None);
    assert_eq!(keys.key_for_name("RejectedParserName"), None);
    assert_eq!(keys.key_for_name("RejectedTag"), None);

    let data = factory.new_module_data_from_ini_strict(
        None, "Accepted", ModuleType::Behavior, "AcceptedTag",
    ).unwrap();
    let keys = factory.runtime_name_keys.as_ref().unwrap();
    assert_eq!(keys.key_for_name(&format!("{}Accepted", ModuleType::Behavior as u8)), Some(2));
    assert_eq!(data.read().get_module_tag_name_key(), 3);
    assert_eq!(factory.module_data_list.len(), 1);
}

fn descriptor(name: &str, mask: ModuleInterfaceType) -> TemplateModuleDescriptor {
    TemplateModuleDescriptor {
        name: name.into(),
        module_tag: "ModuleTag_Ownership".into(),
        interface_mask: mask,
        inheritable: false,
        overrideable_by_like_kind: false,
        copied_from_default: false,
    }
}

#[test]
fn moving_factory_between_name_key_namespaces_preserves_module_identity() {
    let factory = std::thread::spawn(|| {
        NameKeyGenerator::init();
        for index in 0..100 {
            NameKeyGenerator::name_to_key(&format!("Unrelated{index}"));
        }
        let mut factory = ModuleFactory::new();
        let mut descriptors = TemplateModuleDescriptorSet::default();
        descriptors
            .behavior
            .push(descriptor("OwnershipModule", ModuleInterfaceType::DAMAGE));
        descriptors
            .draw
            .push(descriptor("OwnershipModule", ModuleInterfaceType::DRAW));
        factory.register_descriptor_set(&descriptors);
        factory.add_module_internal(
            Some(create_module),
            Some(create_data),
            ModuleType::Behavior,
            "OwnershipModule",
            ModuleInterfaceType::DAMAGE,
        );
        factory
    })
    .join()
    .unwrap();

    std::thread::spawn(move || {
        NameKeyGenerator::init();
        // This thread's numeric key 1 names a different string from the creating thread.
        NameKeyGenerator::name_to_key("ReceivingThread");
        let mut factory = factory;
        assert_eq!(
            factory.find_module_interface_mask("OwnershipModule", ModuleType::Behavior),
            ModuleInterfaceType::DAMAGE
        );
        assert_eq!(
            factory.find_module_interface_mask("OwnershipModule", ModuleType::Draw),
            ModuleInterfaceType::DRAW
        );
        assert_eq!(
            factory.find_module_interface_mask("OwnershipModule", ModuleType::ClientUpdate),
            ModuleInterfaceType::NONE
        );
        assert_eq!(
            factory.find_module_interface_mask("ownershipmodule", ModuleType::Behavior),
            ModuleInterfaceType::NONE
        );
        assert_eq!(
            factory.find_module_interface_mask("NotRegistered", ModuleType::Behavior),
            ModuleInterfaceType::NONE
        );
        assert_eq!(
            factory
                .descriptor_for(ModuleType::Behavior, "OwnershipModule")
                .unwrap()
                .name
                .as_str(),
            "OwnershipModule"
        );
        let tag_key = NameKeyGenerator::name_to_key("ModuleTag_Ownership");
        let data = factory
            .new_module_data_from_ini(
                None,
                "OwnershipModule",
                ModuleType::Behavior,
                "ModuleTag_Ownership",
            )
            .unwrap();
        assert_eq!(data.read().get_module_tag_name_key(), tag_key);
        let module = factory
            .new_module(
                Arc::new(Owner),
                "OwnershipModule",
                data.clone(),
                ModuleType::Behavior,
            )
            .unwrap();
        assert!(
            std::ptr::eq(&*module.get_module_data(), &*data.read()),
            "factory creation must keep the supplied data instance"
        );
    })
    .join()
    .unwrap();
}

#[test]
fn constructing_factory_does_not_consume_ambient_name_keys() {
    std::thread::spawn(|| {
        NameKeyGenerator::init();
        assert_eq!(NameKeyGenerator::name_to_key("Before"), 1);
        let factory = ModuleFactory::new();
        assert_eq!(NameKeyGenerator::name_to_key("After"), 2);
        assert_eq!(
            factory.find_module_interface_mask("ActiveBody", ModuleType::Behavior),
            ModuleInterfaceType::BODY
        );
        assert_eq!(NameKeyGenerator::name_to_key("AfterLookup"), 3);
    })
    .join()
    .unwrap();
}

fn created_marker(factory: &ModuleFactory) -> u32 {
    factory
        .new_module(
            Arc::new(Owner),
            "OwnedBehavior",
            ModuleDataHandle::new(BaseModuleData::new()),
            ModuleType::Behavior,
        )
        .unwrap()
        .get_module_name_key()
}

#[test]
fn owned_overrides_keep_factory_precedence_and_isolation() {
    std::thread::spawn(|| {
        let mut first = ModuleFactory::new();
        let mut second = ModuleFactory::new();
        first
            .register_override(
                "OwnedBehavior",
                ModuleType::Behavior,
                create_module,
                create_data,
            )
            .unwrap();
        second
            .register_override(
                "OwnedBehavior",
                ModuleType::Behavior,
                create_other_module,
                create_data,
            )
            .unwrap();
        let mut descriptors = TemplateModuleDescriptorSet::default();
        descriptors
            .behavior
            .push(descriptor("OwnedBehavior", ModuleInterfaceType::DAMAGE));
        for factory in [&mut first, &mut second] {
            factory.register_descriptor_set(&descriptors);
            // Explicit overrides retain precedence over a later template constructor.
            factory.add_module_internal(
                Some(create_other_module),
                Some(create_data),
                ModuleType::Behavior,
                "OwnedBehavior",
                ModuleInterfaceType::DAMAGE,
            );
        }
        assert_eq!(created_marker(&first), 1);
        assert_eq!(created_marker(&second), 2);
        // Ambient startup changes cannot select constructors in either owned factory.
        register_module_override(
            "OwnedBehavior",
            ModuleType::Behavior,
            create_other_module,
            create_data,
        )
        .unwrap();
        NameKeyGenerator::init();
        first.init().unwrap();
        first.reset().unwrap();
        assert_eq!(created_marker(&first), 1);
        assert_eq!(created_marker(&second), 2);
        // A late override updates only the supplied factory, preserving its mask/order.
        second
            .register_override(
                "OwnedBehavior",
                ModuleType::Behavior,
                create_module,
                create_data,
            )
            .unwrap();
        assert_eq!(created_marker(&second), 1);
        assert_eq!(
            second.find_module_interface_mask("OwnedBehavior", ModuleType::Behavior),
            ModuleInterfaceType::DAMAGE
        );
        assert_eq!(
            second
                .descriptors_for_type(ModuleType::Behavior)
                .last()
                .unwrap()
                .name
                .as_str(),
            "OwnedBehavior"
        );
        assert!(
            second
                .register_override("", ModuleType::Behavior, create_module, create_data)
                .is_err()
        );
    })
    .join()
    .unwrap();
}

#[test]
fn explicit_owner_initialization_keeps_override_precedence_and_catalog_order() {
    let mut first = ModuleFactory::new();
    let mut second = ModuleFactory::new();
    for (factory, proc) in [
        (&mut first, create_module as NewModuleProc),
        (&mut second, create_other_module as NewModuleProc),
    ] {
        factory
            .register_override("OwnedBehavior", ModuleType::Behavior, proc, create_data)
            .unwrap();
        factory.add_module_internal(
            None,
            None,
            ModuleType::Behavior,
            "OwnedBehavior",
            ModuleInterfaceType::DAMAGE,
        );
        factory.init().unwrap();
        factory
            .register_override_if_absent(
                "OwnedBehavior",
                ModuleType::Behavior,
                create_module,
                create_data,
            )
            .unwrap();
        factory.init().unwrap();
    }
    assert_eq!(created_marker(&first), 1);
    assert_eq!(created_marker(&second), 2);
    assert!(
        ModuleFactory::new()
            .descriptor_for(ModuleType::Behavior, "OwnedBehavior")
            .is_none()
    );
}

// C++ ModuleFactory.cpp:705-707 leaves registered ModuleData untouched during
// loadPostProcess, including when the factory is the data's only owner.
#[derive(Debug, Clone)]
struct PostLoadErrorData {
    tag_key: NameKeyType,
    payload: u32,
}

impl ModuleData for PostLoadErrorData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.tag_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.tag_key
    }
}


fn create_post_load_error_data(_: Option<&mut INI>) -> Box<dyn ModuleData> {
    Box::new(PostLoadErrorData {
        tag_key: 0,
        payload: 17,
    })
}

fn post_load_error_factory() -> ModuleFactory {
    let mut factory = ModuleFactory::new();
    factory.add_module_internal(
        Some(create_module),
        Some(create_post_load_error_data),
        ModuleType::Behavior,
        "PostLoadErrorProbe",
        ModuleInterfaceType::DAMAGE,
    );
    factory
}

fn new_post_load_error_data(factory: &mut ModuleFactory) -> ModuleDataHandle {
    factory
        .new_module_data_from_ini(
            None,
            "PostLoadErrorProbe",
            ModuleType::Behavior,
            "ModuleTag_PostLoadErrorProbe",
        )
        .expect("actual registered create_data_proc constructs the data")
}

#[test]
fn cloning_populated_factory_forks_data_and_preserves_internal_aliases() {
    fn payload(data: &dyn ModuleData) -> u32 {
        data.as_any().downcast_ref::<PostLoadErrorData>().unwrap().payload
    }

    let mut original = post_load_error_factory();
    let first = new_post_load_error_data(&mut original);
    let second = new_post_load_error_data(&mut original);
    original.module_data_list.push(first.clone());
    let cloned = original.clone();

    assert!(ModuleDataHandle::ptr_eq(&first, &original.module_data_list[2]));
    assert!(ModuleDataHandle::ptr_eq(&cloned.module_data_list[0], &cloned.module_data_list[2]));
    assert!(!ModuleDataHandle::ptr_eq(&first, &cloned.module_data_list[0]));
    assert!(!ModuleDataHandle::ptr_eq(&second, &cloned.module_data_list[1]));
    assert!(!ModuleDataHandle::ptr_eq(&cloned.module_data_list[0], &cloned.module_data_list[1]));

    let original_module = original.new_module(
        Arc::new(Owner), "PostLoadErrorProbe", first.clone(), ModuleType::Behavior,
    ).unwrap();
    let cloned_module = cloned.new_module(
        Arc::new(Owner), "PostLoadErrorProbe", cloned.module_data_list[0].clone(), ModuleType::Behavior,
    ).unwrap();

    cloned.module_data_list[0]
        .write()
        .as_any_mut()
        .downcast_mut::<PostLoadErrorData>()
        .unwrap()
        .payload = 31;
    cloned.module_data_list[1]
        .write()
        .as_any_mut()
        .downcast_mut::<PostLoadErrorData>()
        .unwrap()
        .payload = 47;

    assert_eq!(payload(&*original_module.get_module_data()), 17);
    assert_eq!(payload(&*second.read()), 17);
    assert_eq!(payload(&*cloned_module.get_module_data()), 31);
    assert_eq!(payload(&*cloned.module_data_list[1].read()), 47);
    assert!(std::ptr::eq(&*original_module.get_module_data(), &*first.read()));
    assert!(std::ptr::eq(&*cloned_module.get_module_data(), &*cloned.module_data_list[2].read()));
}
