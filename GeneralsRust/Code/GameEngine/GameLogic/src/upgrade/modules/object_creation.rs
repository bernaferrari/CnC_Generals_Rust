//! Object Creation Upgrade Module
//!
//! Spawns objects from an ObjectCreationList when upgrade is researched.
//! Matches C++ ObjectCreationUpgrade from ObjectCreationUpgrade.h/.cpp
//!
//! Original C++ Author: Matthew D. Campbell, April 2002

use crate::upgrade::modules::upgrade_mux::UpgradeMuxRuntime;
use super::super::UpgradeMask;
use super::upgrade_mux::{UpgradeModuleInterface, UpgradeMux};
use crate::common::UpgradeMaskType;
use crate::common::*;
use crate::modules::UpgradeModuleInterface as RuntimeUpgradeModuleInterface;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object_creation_list::live_creation_context;
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataView, NameKeyType};

pub use generals_sim::object::upgrade_module_data::ObjectCreationUpgradeModuleData;

/// Wave 452: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}


/// Object creation upgrade module
/// Matches C++ ObjectCreationUpgrade from ObjectCreationUpgrade.cpp
pub struct ObjectCreationUpgrade {
    module_name_key: NameKeyType,
    data: ModuleDataView<ObjectCreationUpgradeModuleData>,
    object_id: ObjectID,
    mux: UpgradeMux,
}

impl ObjectCreationUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        let mux = UpgradeMux::new_shared(ModuleDataView::new(data.clone(), |data| {
            &data.as_any().downcast_ref::<ObjectCreationUpgradeModuleData>()
                .expect("ObjectCreationUpgrade module data").authored.upgrade_mux_data
        }));
        let data = ModuleDataView::new(data, |data| {
            data.as_any().downcast_ref::<ObjectCreationUpgradeModuleData>()
                .expect("ObjectCreationUpgrade module data")
        });

        Self {
            module_name_key,
            data,
            object_id,
            mux,
        }
    }

    /// Apply the object creation upgrade
    /// Matches C++ ObjectCreationUpgrade::upgradeImplementation (ObjectCreationUpgrade.cpp:68-75)
    ///
    /// When upgrade is granted, this spawns all objects defined in the OCL.
    /// The C++ implementation calls:
    /// ```cpp
    /// ObjectCreationList::create((getObjectCreationUpgradeModuleData()->m_ocl), getObject(), NULL);
    /// ```
    fn upgrade_implementation(&mut self, object: &mut Object) {
        // Spawn everything in the OCL
        // Matches C++ ObjectCreationUpgrade.cpp lines 68-75
        let ocl_name = self.data.read().ocl.clone();
        if let Some(ocl_name) = ocl_name.as_deref() {
            if let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(ocl_name) {
                let ctx = live_creation_context();
                let _ = ocl.create_with_objects(&ctx, object, None, 0);
            } else {
                log::warn!("ObjectCreationUpgrade: unresolved OCL '{}'", ocl_name);
            }
        }
    }
}

impl UpgradeModuleInterface for ObjectCreationUpgrade {
    fn is_already_upgraded(&self) -> bool {
        self.mux.is_already_upgraded()
    }

    fn attempt_upgrade(&mut self, key_mask: UpgradeMask, object: &mut Object) -> bool {
        if self.mux.would_upgrade(key_mask) {
            let mux_data = self.data.read().authored.upgrade_mux_data.clone();
            mux_data.perform_upgrade_fx(object);
            mux_data.process_upgrade_removal(object);
            self.upgrade_implementation(object);
            self.mux.set_upgrade_executed(true);
            true
        } else {
            false
        }
    }

    fn would_upgrade(&self, key_mask: UpgradeMask) -> bool {
        self.mux.would_upgrade(key_mask)
    }

    fn reset_upgrade(&mut self, key_mask: UpgradeMask) -> bool {
        self.mux.reset_upgrade(key_mask)
    }

    fn test_upgrade_conditions(&self, key_mask: UpgradeMask) -> bool {
        self.mux.test_upgrade_conditions(key_mask)
    }

    fn force_refresh_upgrade(&mut self, object: &mut Object) {
        if self.is_already_upgraded() {
            self.upgrade_implementation(object);
        }
    }
}

impl RuntimeUpgradeModuleInterface for ObjectCreationUpgrade {
    fn can_upgrade(&mut self, upgrade_mask: UpgradeMaskType) -> bool {
        if upgrade_mask.is_empty() {
            return false;
        }
        let key_mask = UpgradeMask::from_bits_retain(upgrade_mask.bits());
        self.mux.would_upgrade(key_mask)
    }

    fn apply_upgrade(&mut self, upgrade_mask: UpgradeMaskType) -> bool {
        // Wave 452: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        let key_mask = UpgradeMask::from_bits_retain(upgrade_mask.bits());
        if !self.mux.would_upgrade(key_mask) {
            return false;
        }

        let data = self.data.read();
        let mux_data = data.authored.upgrade_mux_data.clone();
        let ocl_name = data.ocl.clone();
        drop(data);
        let ocl = ocl_name.as_deref().and_then(|name| {
            let resolved = TheObjectCreationListStore::find_object_creation_list(name);
            if resolved.is_none() {
                log::warn!("ObjectCreationUpgrade: unresolved OCL '{}'", name);
            }
            resolved
        });
        let applied = OBJECT_REGISTRY.with_object_mut(self.object_id, |object_guard| {
            mux_data.perform_upgrade_fx(object_guard);
            mux_data.process_upgrade_removal(object_guard);
            // Spawn everything in the OCL
            // Matches C++ ObjectCreationUpgrade.cpp lines 68-75
            if let Some(ocl) = ocl.as_ref() {
                let ctx = live_creation_context();
                let _ = ocl.create_with_objects(&ctx, object_guard, None, 0);
            }
        });
        // C++ still marks upgrade as executed even if object is missing.
        self.mux.set_upgrade_executed(true);
        true
    }

    fn remove_upgrade(&mut self, upgrade_mask: UpgradeMaskType) {
        // C++ resetUpgrade: clear executed so RemovesUpgrades can re-arm.
        // Does not revert spawned OCL objects.
        let mask = crate::upgrade::UpgradeMask::from_bits_retain(upgrade_mask.bits());
        let _ = self.reset_upgrade(mask);
    }
}

impl Module for ObjectCreationUpgrade {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(self.data.handle())
    }
}
