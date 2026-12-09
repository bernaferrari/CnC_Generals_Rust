//! Installed SubObjectsUpgrade ownership and CPP UpgradeMux ordering.
//! SubObjectsUpgrade.cpp:65–115,140–151; UpgradeModule.cpp:140–146,191–201.

use super::*;
use crate::common::{AsciiString, Coord3D, FXListId, FXListManagerInterface, ThingId};
use game_engine::common::ini::INI;
use crate::helpers::TheThingFactory;
use crate::object::draw::{W3DModelDraw, W3DModelDrawModuleData};
use crate::object::drawable::{Drawable, DrawableExt, DrawableModuleHandle, DrawableType};
use crate::object::{ModuleEntry, Object};
use game_engine::common::thing::module::ModuleInterfaceType;
use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
use std::io::Cursor;
use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const ID: ObjectID = 0x7A3B_0001;
const TRIGGER: &str = "Upgrade_OwnedSubObjectsTrigger";
const CONFLICT: &str = "Upgrade_OwnedSubObjectsConflict";
const REMOVED: &str = "Upgrade_OwnedSubObjectsRemoved";

fn mask(name: &str) -> UpgradeMaskType {
    UpgradeMaskType::from_bits_retain(crate::upgrade::test_upgrade_mask(name).to_bits())
}

struct Installed {
    object: Arc<RwLock<Object>>,
    entry: Arc<ModuleEntry>,
    draw: DrawableModuleHandle,
}

impl Installed {
    fn new(name: &str, fields: &str) -> Self {
        // Authored fixtures reference defined Upgrade.ini upgrades only.
        for upgrade in [TRIGGER, CONFLICT, REMOVED] {
            crate::upgrade::test_upgrade_mask(upgrade);
        }
        if get_thing_factory().unwrap().is_none() {
            init_thing_factory().unwrap();
        }
        let needs_module_factory = game_engine::common::thing::module_factory::get_module_factory()
            .unwrap()
            .is_none();
        if needs_module_factory {
            game_engine::common::thing::module_factory::init_module_factory().unwrap();
        }
        crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();
        let loaded = {
            let mut factory = get_thing_factory().unwrap();
            let factory = factory.as_mut().unwrap();
            factory.load_ini_text(&format!(
                "Object {name}\n KindOf = INERT\n Behavior = SubObjectsUpgrade OwnedVisibility\n TriggeredBy = {TRIGGER}\n {fields}\n End\nEnd\n"
            ))
        };
        assert_eq!(loaded, 1);
        let template = TheThingFactory::find_template(name).expect("authored object definition");
        // These independent objects deliberately remain unregistered. The
        // actual authored module factory and Object installation path run,
        // while identical IDs cannot select an ambient owner.
        let object = Arc::new(RwLock::new(Object::new_raw(
            template.clone(),
            ID,
            crate::common::ObjectStatusMaskType::NONE,
            None,
        )));
        Object::init_modules_with_harness_catalog_for_test(&object, template.as_ref()).unwrap();
        let entry = object
            .read()
            .unwrap()
            .find_module_by_name("SubObjectsUpgrade")
            .expect("canonical authored SubObjectsUpgrade entry");
        let data = ModuleDataHandle::new(W3DModelDrawModuleData::new());
        let mut drawable = Drawable::new(ID + 1, ID, name.to_owned(), DrawableType::Static);
        let draw = drawable.add_module(
            ModuleInterfaceType::DRAW,
            AsciiString::from("W3DModelDraw"),
            AsciiString::from("ActualVisibility"),
            data.clone(),
            Box::new(W3DModelDraw::new_with_module_data(data)),
        );
        object
            .write()
            .unwrap()
            .set_drawable(Some(Arc::new(RwLock::new(drawable))));
        Self {
            object,
            entry,
            draw,
        }
    }

    fn applied(&self) -> bool {
        self.entry.with_module(|module| {
            module
                .as_any()
                .downcast_ref::<SubObjectsUpgrade>()
                .unwrap()
                .applied
        })
    }

    fn apply(&self) {
        self.object
            .write()
            .unwrap()
            .apply_upgrade_modules(mask(TRIGGER));
    }



}

#[derive(Debug)]
struct Effects {
    entries: Vec<Arc<ModuleEntry>>,
    calls: AtomicUsize,
}

impl FXListManagerInterface for Effects {
    fn do_fx_for_host_objects(
        &self,
        _: FXListId,
        _: &crate::helpers::HostFxObjectPose,
        _: Option<&crate::helpers::HostFxObjectPose>,
    ) {
        panic!("this upgrade fixture must observe its borrowed Core Object");
    }
    fn do_fx_pos(&self, _: FXListId, _: &Coord3D, _: Option<&glam::Mat4>) {
        panic!("SubObjectsUpgrade must use the actual object FX boundary");
    }

    fn do_fx_obj(&self, _: FXListId, _: ThingId) {
        panic!("SubObjectsUpgrade FX must retain the driving owner borrow");
    }

    fn do_fx_for_object(&self, _: FXListId, object: &Object) {
        assert_eq!(object.get_id(), ID);
        for entry in &self.entries {
            assert!(
                entry.module.try_lock().is_ok(),
                "FX must run outside module guards"
            );
        }
        let actual = object.find_module_by_name("SubObjectsUpgrade").unwrap();
        assert!(self.entries.iter().any(|entry| Arc::ptr_eq(entry, &actual)));
        assert!(
            object
                .get_template()
                .get_name()
                .as_str()
                .starts_with("OwnedSubObjects")
        );
        let removals = actual.with_module(|module| {
            module
                .as_any()
                .downcast_ref::<SubObjectsUpgrade>()
                .unwrap()
                .data
                .read()
                .upgrade_mux_data.definition
                .removal_upgrade_names
                .clone()
        });
        for removal in removals {
            assert!(
                object
                    .completed_upgrades()
                    .intersects(mask(removal.as_str())),
                "CPP FX precedes removal of {removal}"
            );
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
}

fn effects(installed: &[&Installed]) -> Arc<Effects> {
    let recorder = Arc::new(Effects {
        entries: installed
            .iter()
            .map(|fixture| fixture.entry.clone())
            .collect(),
        calls: AtomicUsize::new(0),
    });
    assert!(crate::helpers::register_fx_list_manager(recorder.clone()));
    recorder
}

#[cfg(not(target_arch = "wasm32"))]
fn child(name: &str) -> bool {
    let name = name.strip_prefix("gamelogic::").unwrap_or(name);
    matches!(
        crate::test_process::run_bounded(name, "GENERALS_SUBOBJECTS_OWNED_CHILD",),
        crate::test_process::TestProcess::Child
    )
}

#[cfg(target_arch = "wasm32")]
fn child(_: &str) -> bool {
    true
}






#[test]
fn subobjects_mux_lists_replace_while_show_hide_append() {
    // hq-50fda — TriggeredBy/Conflicts/Removes replace; Show/Hide append (INI.cpp:649-673).
    let mut data = SubObjectsUpgradeModuleData::default();
    INI::new()
        .with_inline_source(
            "TriggeredBy = FirstA
ShowSubObjects = Arm
HideSubObjects = Leg
TriggeredBy = FinalA FinalB
ConflictsWith = FinalConflict
RemovesUpgrades = FinalRemoval
ShowSubObjects = Torso
HideSubObjects = Head
End
",
            |ini| data.parse_from_ini(ini),
        )
        .unwrap();
    let names = |values: &[AsciiString]| {
        values
            .iter()
            .map(|v| v.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&data.upgrade_mux_data.definition.activation_upgrade_names),
        ["FinalA", "FinalB"]
    );
    assert_eq!(
        names(&data.upgrade_mux_data.definition.conflicting_upgrade_names),
        ["FinalConflict"]
    );
    assert_eq!(
        names(&data.upgrade_mux_data.definition.removal_upgrade_names),
        ["FinalRemoval"]
    );
    assert_eq!(names(data.show_sub_object_names()), ["Arm", "Torso"]);
    assert_eq!(names(data.hide_sub_object_names()), ["Leg", "Head"]);
}
