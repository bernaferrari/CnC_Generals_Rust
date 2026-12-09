//! C++ Object.cpp:384–462 installs the containment interface from the same
//! authored behavior before invoking any onObjectCreated callback.

use crate::common::{Coord3D, ObjectID, ObjectStatusMaskType, UpgradeMaskType};
use crate::helpers::TheThingFactory;
use crate::modules::ContainModuleInterface;
use crate::object::{ModuleEntry, Object};
use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
use std::io::Cursor;
use std::sync::{Arc, Mutex, RwLock};

const ID: ObjectID = 0x7B3D_0011;
const TRIGGER: &str = "Upgrade_AuthoredContainFiring";

fn child(name: &str) -> bool {
    let name = name.strip_prefix("gamelogic::").unwrap_or(name);
    #[cfg(not(target_arch = "wasm32"))]
    {
        matches!(
            crate::test_process::run_bounded(name, "GENERALS_CONTAIN_INSTALLATION_CHILD"),
            crate::test_process::TestProcess::Child
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = name;
        true
    }
}

struct Installed {
    owner: Arc<RwLock<Object>>,
    entry: Arc<ModuleEntry>,
    contain: Arc<Mutex<dyn ContainModuleInterface>>,
}

impl Installed {
    fn new(name: &str, module: &str, fields: &str) -> Self {
        // Authored fixtures reference defined Upgrade.ini upgrades only.
        for upgrade in [TRIGGER] {
            crate::upgrade::test_upgrade_mask(upgrade);
        }
        if get_thing_factory().unwrap().is_none() {
            init_thing_factory().unwrap();
        }
        if get_module_factory().unwrap().is_none() {
            init_module_factory().unwrap();
        }
        crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        {
            let mut factory = get_thing_factory().unwrap();
            assert_eq!(
                factory.as_mut().unwrap().load_ini_text(&format!(
                    "Object {name}\n KindOf = INERT\n Behavior = {module} OwnedContainer\n {fields}\n End\n Behavior = PassengersFireUpgrade OwnedFiring\n TriggeredBy = {TRIGGER}\n End\nEnd\n"
                )),
                1,
                "actual authored container and upgrade"
            );
        }
        let template = TheThingFactory::find_template(name).unwrap();
        let owner = Arc::new(RwLock::new(Object::new_raw(
            template.clone(),
            ID,
            ObjectStatusMaskType::NONE,
            None,
        )));
        assert!(
            owner.read().unwrap().get_contain().is_none(),
            "constructor is inert"
        );
        assert!(
            crate::object::registry::OBJECT_REGISTRY
                .get_object(ID)
                .is_none()
        );
        Object::init_modules_with_harness_catalog_for_test(&owner, template.as_ref()).unwrap();
        let (entry, contain) = {
            let guard = owner.read().unwrap();
            (
                guard.find_module_by_name(module).unwrap(),
                guard
                    .get_contain()
                    .expect("authored containment attached to driving owner"),
            )
        };
        Self {
            owner,
            entry,
            contain,
        }
    }

    fn fires(&self) -> bool {
        self.contain
            .lock()
            .unwrap()
            .is_passenger_allowed_to_fire(None)
    }

}

#[test]
fn authored_transport_same_id_owners_attach_distinct_runtime_and_upgrade() {
    if !child(concat!(
        module_path!(),
        "::authored_transport_same_id_owners_attach_distinct_runtime_and_upgrade"
    )) {
        return;
    }
    let first = Installed::new(
        "ContainInstallFirst",
        "TransportContain",
        "Slots = 4\n PassengersAllowedToFire = No",
    );
    let second = Installed::new(
        "ContainInstallSecond",
        "TransportContain",
        "Slots = 7\n PassengersAllowedToFire = Yes",
    );
    assert!(!Arc::ptr_eq(&first.contain, &second.contain));
    assert_eq!(first.contain.lock().unwrap().get_max_capacity(), 4);
    assert_eq!(second.contain.lock().unwrap().get_max_capacity(), 7);
    assert!(!first.fires());
    assert!(second.fires());
    let trigger =
        UpgradeMaskType::from_bits_retain(crate::upgrade::test_upgrade_mask(TRIGGER).to_bits());
    first.owner.write().unwrap().apply_upgrade_modules(trigger);
    assert!(
        first.fires(),
        "installed authored upgrade reaches the exact authored transport"
    );
    second
        .contain
        .lock()
        .unwrap()
        .set_passenger_allowed_to_fire(false);
    assert!(first.fires());
    assert!(!second.fires());
    drop(first);
    assert_eq!(second.contain.lock().unwrap().get_max_capacity(), 7);
    assert!(
        crate::object::registry::OBJECT_REGISTRY
            .get_object(ID)
            .is_none()
    );
}

#[test]
fn authored_open_contain_callback_preserves_exact_installed_handle() {
    if !child(concat!(
        module_path!(),
        "::authored_open_contain_callback_preserves_exact_installed_handle"
    )) {
        return;
    }
    let first = Installed::new(
        "OpenContainInstallFirst",
        "OpenContain",
        "ContainMax = 2\n PassengersAllowedToFire = No",
    );
    let second = Installed::new(
        "OpenContainInstallSecond",
        "OpenContain",
        "ContainMax = 9\n PassengersAllowedToFire = Yes",
    );
    first.entry.with_module(|module| module.on_object_created());
    assert!(Arc::ptr_eq(
        &first.contain,
        &first.owner.read().unwrap().get_contain().unwrap()
    ));
    assert!(Arc::ptr_eq(
        &second.contain,
        &second.owner.read().unwrap().get_contain().unwrap()
    ));
    assert_eq!(first.contain.lock().unwrap().get_max_capacity(), 2);
    assert_eq!(second.contain.lock().unwrap().get_max_capacity(), 9);
    assert!(!first.fires());
    assert!(second.fires());
}





