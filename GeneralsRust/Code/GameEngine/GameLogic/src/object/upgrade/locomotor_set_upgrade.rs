use crate::common::{ObjectID, UpgradeMaskType};
use crate::modules::UpgradeModuleInterface;
use crate::object::upgrade::upgrade_module::{
    mux_can_upgrade, mux_give_self_upgrade_for_object,
};
use game_engine::common::thing::module::{Module, NameKeyType};

pub use generals_sim::object::locomotor_set_upgrade::LocomotorSetUpgradeModuleData;


/// Upgrade module that changes locomotor (movement type) on the owning object.
pub struct LocomotorSetUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    object_id: ObjectID,
    applied: bool,
}

impl LocomotorSetUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: game_engine::common::thing::module::ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        Self {
            module_name_key,
            data,
            object_id,
            applied: false,
        }
    }
}

impl Module for LocomotorSetUpgrade {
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
        game_engine::common::thing::module::ModuleDataRead::shared(&self.data)
    }
}


impl UpgradeModuleInterface for LocomotorSetUpgrade {
    fn can_upgrade(&mut self, upgrade_mask: UpgradeMaskType) -> bool {
        mux_can_upgrade(&self.data.read().as_any().downcast_ref::<LocomotorSetUpgradeModuleData>().expect("LocomotorSetUpgradeModuleData").upgrade_mux_data, self.applied, upgrade_mask)
    }

    fn apply_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        if self.applied {
            return false;
        }
        { let data = self.data.read().as_any().downcast_ref::<LocomotorSetUpgradeModuleData>().expect("LocomotorSetUpgradeModuleData").upgrade_mux_data.clone(); mux_give_self_upgrade_for_object(&data, self.object_id) };

        // C++ LocomotorSetUpgrade::upgradeImplementation: getObject()->getAIUpdateInterface()
        // Live host objects live on TheGameLogic (registry may be empty).
        let object = crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id);

        let Some(object) = object else {
            log::warn!("LocomotorSetUpgrade: Object {} not found", self.object_id);
            return false;
        };

        if let Ok(object_guard) = object.read() {
            if let Some(ai) = object_guard.get_ai_update_interface() {
                if let Ok(mut ai_guard) = ai.lock() {
                    let _ = ai_guard.set_locomotor_upgrade(true);
                }
            }
        }

        self.applied = true;
        true
    }

    fn remove_upgrade(&mut self, upgrade_mask: UpgradeMaskType) {
        // C++ does not clear the locomotor flag; resetUpgrade only clears executed.
        let _ = crate::object::upgrade::upgrade_module::mux_reset_upgrade(
            &self.data.read().as_any().downcast_ref::<LocomotorSetUpgradeModuleData>().expect("LocomotorSetUpgradeModuleData").upgrade_mux_data,
            &mut self.applied,
            upgrade_mask,
        );
    }
}
