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
