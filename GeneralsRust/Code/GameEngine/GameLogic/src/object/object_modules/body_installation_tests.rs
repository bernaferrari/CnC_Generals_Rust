//! Actual Common INI -> template adapter -> authored ModuleFactory -> Object
//! installation. C++ Object.cpp:388-403 caches m_body before callbacks:458-462.
//! The temporary callback fixture receives its exact owner explicitly; it does
//! not register a fake Unit, a fake body, or an Object in an ambient registry.

use crate::common::{ObjectID, ObjectStatusMaskType};
use crate::helpers::{TheGameLogic, TheThingFactory};
use crate::object::body::body_module::{BodyModuleInterface, MaxHealthChangeType};
use crate::object::body::inactive_body::InactiveBody;
use crate::object::{ModuleEntry, Object};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    BaseModuleData, Module, ModuleData, ModuleDataHandle, ModuleDataRead, ModuleInterfaceType, ModuleType, Thing,
};
use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
use game_engine::common::thing::thing_factory::{ensure_thing_factory_exists, get_thing_factory};
use std::any::Any;
use std::io::Cursor;
use std::sync::{Arc, Mutex, RwLock};

const ID: ObjectID = 0x7B3D_0031;
const PROBE: &str = "AuthoredBodyCacheProbe";
const ACTIVE_KINDS: [&str; 6] = [
    "ActiveBody",
    "StructureBody",
    "HighlanderBody",
    "ImmortalBody",
    "HiveStructureBody",
    "UndeadBody",
];

fn child(name: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        matches!(
            crate::test_process::run_bounded(
                name.strip_prefix("gamelogic::").unwrap_or(name),
                "GENERALS_BODY_INSTALLATION_CHILD",
            ),
            crate::test_process::TestProcess::Child
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = name;
        true
    }
}

// The factory signature has no borrowed owner callback context. This test-only
// module data carries an explicit, consumed callback loan; no retained owner
// cycle or ambient current-owner selection remains after onObjectCreated.
struct CacheProbeData {
    base: BaseModuleData,
    owner: Mutex<Option<Arc<RwLock<Object>>>>,
}
impl Clone for CacheProbeData {
    fn clone(&self) -> Self {
        Self {
            base: self.base.clone(),
            owner: Mutex::new(self.owner.lock().unwrap().clone()),
        }
    }
}

impl std::fmt::Debug for CacheProbeData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CacheProbeData").finish_non_exhaustive()
    }
}

impl ModuleData for CacheProbeData {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: u32) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> u32 {
        self.base.get_module_tag_name_key()
    }
}


struct CacheProbe {
    data: ModuleDataHandle,
    created_with: (usize, f32, bool),
    observed: Option<(usize, f32)>,
}

impl Module for CacheProbe {
    fn get_module_name_key(&self) -> u32 {
        NameKeyGenerator::name_to_key(PROBE)
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
    fn on_object_created(&mut self) {
        let guard = self.data.read();
        let data = guard.as_any().downcast_ref::<CacheProbeData>().unwrap();
        let owner = data
            .owner
            .lock()
            .unwrap()
            .take()
            .expect("explicit callback owner");
        let owner = owner
            .try_write()
            .expect("Object loan released before callbacks");
        assert!(!owner.modules_ready, "C++ callbacks precede modulesReady");
        assert_eq!(owner.modules.len(), 2, "all authored modules exist");
        assert!(owner.smc_helper.is_some(), "SMC helper precedes callbacks");
        // Object.cpp:307-335 omits special-damage helpers for InactiveBody.
        let active_helpers = !owner
            .modules
            .iter()
            .any(|entry| entry.name().as_str() == "InactiveBody");
        assert_eq!(owner.status_damage_helper.is_some(), active_helpers);
        assert_eq!(owner.subdual_damage_helper.is_some(), active_helpers);
        let body = owner
            .get_body_module()
            .expect("m_body is cached before callback");
        let pointer = Arc::as_ptr(&body) as *const () as usize;
        let health = body.lock().unwrap().get_health();
        assert_eq!(
            self.created_with,
            (pointer, health, owner.is_effectively_dead()),
            "same cached body exists before next constructor and before callbacks"
        );
        self.observed = Some((pointer, health));
    }
}


fn probe_factory(_: Arc<dyn Thing>, data: ModuleDataHandle) -> Box<dyn Module> {
    // This is the actual next authored factory constructor. C++ caches the
    // body's interface before calling us, not only before onObjectCreated.
    let guard = data.read();
    let owner = guard
        .as_any()
        .downcast_ref::<CacheProbeData>()
        .unwrap()
        .owner
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .clone();
    drop(guard);
    let owner = owner
        .try_read()
        .expect("body installation released exact owner");
    let body = owner
        .get_body()
        .expect("m_body cached before next authored factory");
    let created_with = (
        Arc::as_ptr(&body) as *const () as usize,
        body.lock().unwrap().get_health(),
        owner.is_effectively_dead(),
    );
    Box::new(CacheProbe {
        data,
        created_with,
        observed: None,
    })
}
fn probe_data_factory(_: Option<&mut game_engine::common::ini::INI>) -> Box<dyn ModuleData> {
    Box::new(CacheProbeData {
        base: BaseModuleData::new(),
        owner: Mutex::new(None),
    })
}

fn template(
    name: &str,
    module: &str,
    max: f32,
    initial: f32,
    probe: bool,
) -> Arc<dyn crate::common::ThingTemplate> {
    assert!(ensure_thing_factory_exists(), "real empty ThingFactory");
    if get_module_factory().unwrap().is_none() {
        init_module_factory().unwrap();
    }
    crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
    if probe {
        get_module_factory()
            .unwrap()
            .as_mut()
            .unwrap()
            .add_module_internal(
                Some(probe_factory),
                Some(probe_data_factory),
                ModuleType::Behavior,
                PROBE,
                ModuleInterfaceType::NONE,
            );
    }
    let kind = if matches!(module, "StructureBody" | "HiveStructureBody") {
        "STRUCTURE"
    } else {
        "INERT"
    };
    let fields = if module == "InactiveBody" {
        String::new()
    } else {
        format!(
            "MaxHealth = {max}\n InitialHealth = {initial}\n SubdualDamageCap = 50\n SubdualDamageHealRate = 1000\n SubdualDamageHealAmount = 7"
        )
    };
    let callback = if probe {
        format!("Behavior = {PROBE} OwnedBodyProbe\n End\n")
    } else {
        String::new()
    };
    assert_eq!(get_thing_factory().unwrap().as_mut().unwrap().load_ini_text(&format!(
        "Object {name}\n KindOf = {kind}\n Body = {module} OwnedBody\n {fields}\n End\n {callback}End\n"
    )), 1, "real Common INI authored body");
    TheThingFactory::find_template(name).unwrap()
}

struct Installed {
    owner: Arc<RwLock<Object>>,
    entry: Arc<ModuleEntry>,
    body: Arc<Mutex<dyn BodyModuleInterface>>,
}
impl Installed {
    fn new(name: &str, module: &str, max: f32, initial: f32) -> Self {
        let template = template(name, module, max, initial, true);
        let owner = Arc::new(RwLock::new(Object::new_raw(
            template.clone(),
            ID,
            ObjectStatusMaskType::NONE,
            None,
        )));
        assert!(
            owner.read().unwrap().get_body().is_none(),
            "raw constructor is inert"
        );
        assert!(!owner.read().unwrap().is_effectively_dead());
        let data = template
            .get_behavior_module_info()
            .iter()
            .find(|entry| entry.name.as_str() == PROBE)
            .unwrap();
        *data
            .data
            .read()
            .as_any()
            .downcast_ref::<CacheProbeData>()
            .unwrap()
            .owner
            .lock()
            .unwrap() = Some(owner.clone());
        let mut catalog = Object::harness_module_catalog_for_test();
        catalog.add_module_internal(
            Some(probe_factory),
            Some(probe_data_factory),
            ModuleType::Behavior,
            PROBE,
            ModuleInterfaceType::NONE,
        );
        Object::init_modules_with_catalog_for_test(&owner, template.as_ref(), &catalog).unwrap();
        let (entry, body) = {
            let object = owner.read().unwrap();
            (
                object.find_module_by_name(module).unwrap(),
                object.get_body().expect("exact authored owner cache"),
            )
        };
        let observed = owner
            .read()
            .unwrap()
            .find_module_by_name(PROBE)
            .unwrap()
            .with_module(|module| {
                module
                    .as_any()
                    .downcast_ref::<CacheProbe>()
                    .unwrap()
                    .observed
                    .unwrap()
            });
        assert_eq!(observed.0, Arc::as_ptr(&body) as *const () as usize);
        assert_eq!(
            observed.1,
            if module == "InactiveBody" {
                0.0
            } else {
                initial
            }
        );
        Self { owner, entry, body }
    }
}

#[test]
fn authored_body_kinds_same_id_install_distinct_state_before_callbacks() {
    if !child(concat!(
        module_path!(),
        "::authored_body_kinds_same_id_install_distinct_state_before_callbacks"
    )) {
        return;
    }
    for module in ACTIVE_KINDS.into_iter().chain(["InactiveBody"]) {
        let first = Installed::new(&format!("BodyFirst{module}"), module, 400.0, 300.0);
        let second = Installed::new(&format!("BodySecond{module}"), module, 800.0, 600.0);
        assert!(!Arc::ptr_eq(&first.body, &second.body));
        if module == "InactiveBody" {
            assert!(first.owner.read().unwrap().is_effectively_dead());
            assert!(second.owner.read().unwrap().is_effectively_dead());
            assert_eq!(first.body.lock().unwrap().get_health(), 0.0);
        } else {
            assert_eq!(first.body.lock().unwrap().get_health(), 300.0);
            assert_eq!(first.body.lock().unwrap().get_max_health(), 400.0);
            assert_eq!(second.body.lock().unwrap().get_health(), 600.0);
            assert_eq!(second.body.lock().unwrap().get_max_health(), 800.0);
            first.body.lock().unwrap().apply_damage_scalar(2.0).unwrap();
            assert_eq!(first.body.lock().unwrap().get_damage_scalar(), 2.0);
            assert_eq!(second.body.lock().unwrap().get_damage_scalar(), 1.0);
        }
        assert!(
            crate::object::registry::OBJECT_REGISTRY
                .get_object(ID)
                .is_none()
        );
        assert!(TheGameLogic::find_object_by_id(ID).is_none());
        let retained = first.body.clone();
        drop(first);
        assert!(!Arc::ptr_eq(&retained, &second.body));
    }
}



#[test]
fn inactive_construction_is_inert_and_installation_mutates_exact_same_id_owner() {
    if !child(concat!(
        module_path!(),
        "::inactive_construction_is_inert_and_installation_mutates_exact_same_id_owner"
    )) {
        return;
    }
    let _authored = template("BodyPublishedAlive", "ActiveBody", 400.0, 300.0, false);
    let mut factory = crate::object::object_factory::ObjectFactory::new();
    let id = factory
        .create_object(
            "BodyPublishedAlive",
            crate::common::Coord3D::default(),
            None,
            crate::object::object_factory::ObjectCreationFlags::NO_DRAWABLE
                | crate::object::object_factory::ObjectCreationFlags::NO_AI,
        )
        .unwrap();
    let published = factory.get_object(id).unwrap().get_base_object().unwrap();
    assert!(!published.read().unwrap().is_effectively_dead());
    let _uninstalled = InactiveBody::new_with_owner(Default::default(), id);
    assert!(
        !published.read().unwrap().is_effectively_dead(),
        "body constructor cannot mutate a previously published same-ID Object"
    );
    let authored = template("BodyUnadmittedInactive", "InactiveBody", 0.0, 0.0, false);
    let owner = Arc::new(RwLock::new(Object::new_raw(
        authored.clone(),
        id,
        ObjectStatusMaskType::NONE,
        None,
    )));
    Object::init_modules_with_harness_catalog_for_test(&owner, authored.as_ref()).unwrap();
    assert!(owner.read().unwrap().is_effectively_dead());
    assert!(
        !published.read().unwrap().is_effectively_dead(),
        "installation selects its exact owner"
    );
    assert_eq!(
        published
            .read()
            .unwrap()
            .get_body()
            .unwrap()
            .lock()
            .unwrap()
            .get_health(),
        300.0
    );
    assert!(!Arc::ptr_eq(
        &published.read().unwrap().get_body().unwrap(),
        &owner.read().unwrap().get_body().unwrap()
    ));
}


