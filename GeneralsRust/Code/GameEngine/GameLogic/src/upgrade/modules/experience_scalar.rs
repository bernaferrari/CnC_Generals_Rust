// ExperienceScalarUpgrade - Adds a scalar multiplier to object's experience gain
//
// This upgrade module increases the rate at which a unit gains experience.
// When triggered, it adds the configured scalar value to the object's
// experience tracker scalar.
//
// Matches C++ implementation from:
// - GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Upgrade/ExperienceScalarUpgrade.cpp
// - Author: Kris Morness, September 2002

use crate::upgrade::modules::upgrade_mux::UpgradeMuxRuntime;
use super::super::UpgradeMask;
use super::upgrade_mux::{UpgradeModuleInterface, UpgradeMux};
use crate::common::*;
use game_engine::common::thing::module::{Module, ModuleData, NameKeyType};

pub use generals_sim::object::upgrade_module_data::ExperienceScalarUpgradeModuleData;

/// ExperienceScalarUpgrade module
/// Matches C++ ExperienceScalarUpgrade class
pub struct ExperienceScalarUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataView<ExperienceScalarUpgradeModuleData>,
    object_id: ObjectID,
    mux: UpgradeMux,
}

impl ExperienceScalarUpgrade {
    /// Create a new ExperienceScalarUpgrade
    /// Matches C++ ExperienceScalarUpgrade::ExperienceScalarUpgrade
    pub fn new(
        module_name_key: NameKeyType,
        data: game_engine::common::thing::module::ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        let mux = UpgradeMux::new_shared(game_engine::common::thing::module::ModuleDataView::new(data.clone(), |data| &data.as_any().downcast_ref::<ExperienceScalarUpgradeModuleData>().expect("ExperienceScalarUpgradeModuleData").upgrade_mux_data));
        Self {
            module_name_key,
            data: game_engine::common::thing::module::ModuleDataView::new(data, |data| data.as_any().downcast_ref::<ExperienceScalarUpgradeModuleData>().expect("ExperienceScalarUpgradeModuleData")),
            object_id,
            mux,
        }
    }


    /// Apply the experience scalar upgrade to the object
    /// Matches C++ ExperienceScalarUpgrade::upgradeImplementation
    fn upgrade_implementation(&mut self, object: &mut Object) {
        let scalar = self.data.read().add_xp_scalar;

        // Get the experience tracker from the object and add the scalar
        let applied = object.with_experience_tracker_mut(|guard| {
            let current_scalar = guard.get_experience_scalar();
            let new_scalar = current_scalar + scalar;
            guard.set_experience_scalar(new_scalar);
            log::info!(
                "ExperienceScalarUpgrade: Added XP scalar {} (now {}) for object {}",
                scalar,
                new_scalar,
                self.object_id
            );
        });
        if applied.is_none() {
            log::warn!(
                "ExperienceScalarUpgrade: Object {} has no experience tracker",
                self.object_id
            );
        }
    }
}

impl UpgradeModuleInterface for ExperienceScalarUpgrade {
    fn is_already_upgraded(&self) -> bool {
        self.mux.is_already_upgraded()
    }

    fn attempt_upgrade(&mut self, key_mask: UpgradeMask, object: &mut Object) -> bool {
        if self.mux.would_upgrade(key_mask) {
            self.mux.data_snapshot().perform_upgrade_fx(object);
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

impl Module for ExperienceScalarUpgrade {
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
        self.data.handle().read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(self.data.handle())
    }
}

