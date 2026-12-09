//! CPP GarrisonContain529–557 through the actual authored factory interface.
use super::*;
use crate::modules::ContainModuleInterface;
use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
use std::io::Cursor;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

const OWNER_ID: u32 = 0x7B3D_0091;
struct Installed {
    owner: Arc<RwLock<Object>>,
    entry: Arc<ModuleEntry>,
    contain: Arc<Mutex<dyn ContainModuleInterface>>,
}
fn definitions() {
    static DEFINITIONS: OnceLock<()> = OnceLock::new();
    DEFINITIONS.get_or_init(|| {
        if get_thing_factory().unwrap().is_none(){init_thing_factory().unwrap();}
        if get_module_factory().unwrap().is_none(){init_module_factory().unwrap();}
        crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        let mut text=String::new();
        for (name,kind,health,max,neutral) in [
            ("GarrisonAdmissionHealthy","INERT",100,2,"Yes"),
            ("GarrisonAdmissionFull","INERT",100,0,"Yes"),
            ("GarrisonAdmissionNegativeMax","INERT",100,-1,"Yes"),
            ("GarrisonAdmissionNoNeutral","INERT",100,2,"No"),
            ("GarrisonAdmissionZeroHealth","INERT",0,2,"Yes"),
            ("GarrisonAdmissionUntilDestroyed","INERT GARRISONABLE_UNTIL_DESTROYED",100,2,"Yes"),
        ] {
            text.push_str(&format!("Object {name}\n KindOf = {kind}\n Body = ActiveBody AuthoredBody\n MaxHealth = 100\n InitialHealth = {health}\n End\n Behavior = GarrisonContain AuthoredGarrison\n ContainMax = {max}\n AllowInsideKindOf = INFANTRY\n AllowNeutralInside = {neutral}\n End\nEnd\n"));
        }
        text.push_str("Object GarrisonAdmissionInfantry\n KindOf = INFANTRY\nEnd\nObject GarrisonAdmissionNoGarrison\n KindOf = INFANTRY NO_GARRISON\nEnd\nObject GarrisonAdmissionWrongKind\n KindOf = VEHICLE\nEnd\n");
        assert_eq!(get_thing_factory().unwrap().as_mut().unwrap().load_ini_text(&text),9);
    });
}
fn raw(name: &str, id: u32) -> Object {
    definitions();
    Object::new_raw(
        crate::helpers::TheThingFactory::find_template(name).unwrap(),
        id,
        ObjectStatusMaskType::NONE,
        None,
    )
}
impl Installed {
    fn new(name: &str) -> Self {
        definitions();
        let template = crate::helpers::TheThingFactory::find_template(name).unwrap();
        let owner = Arc::new(RwLock::new(Object::new_raw(
            template.clone(),
            OWNER_ID,
            ObjectStatusMaskType::NONE,
            None,
        )));
        assert!(owner.read().unwrap().get_contain().is_none());
        Object::init_modules_with_harness_catalog_for_test(&owner, template.as_ref()).unwrap();
        let (entry, contain) = {
            let owner = owner.read().unwrap();
            (
                owner.find_module_by_name("GarrisonContain").unwrap(),
                owner.get_contain().unwrap(),
            )
        };
        Self {
            owner,
            entry,
            contain,
        }
    }
    fn admit(&self, passenger: &Object, capacity: bool) -> bool {
        let owner = self.owner.write().unwrap();
        self.contain
            .lock()
            .unwrap()
            .is_valid_container_for_with_owner(passenger, &owner, capacity)
    }
}

