// ModelConditionUpgrade - Sets model condition flags for visual changes
use crate::upgrade::modules::upgrade_mux::UpgradeMuxRuntime;
use super::super::UpgradeMask;
use super::upgrade_mux::{UpgradeModuleInterface, UpgradeMux};
use crate::common::*;
use game_engine::common::thing::module::{Module, ModuleData, NameKeyType};

pub use generals_sim::object::upgrade_module_data::ModelConditionUpgradeModuleData;
pub(crate) use generals_sim::object::upgrade_module_data::parse_model_condition_flag;


pub struct ModelConditionUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataView<ModelConditionUpgradeModuleData>,
    object_id: ObjectID,
    mux: UpgradeMux,
}

impl ModelConditionUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: game_engine::common::thing::module::ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        let mux = UpgradeMux::new_shared(game_engine::common::thing::module::ModuleDataView::new(data.clone(), |data| &data.as_any().downcast_ref::<ModelConditionUpgradeModuleData>().expect("ModelConditionUpgradeModuleData").upgrade_mux_data));
        Self {
            module_name_key,
            data: game_engine::common::thing::module::ModuleDataView::new(data, |data| data.as_any().downcast_ref::<ModelConditionUpgradeModuleData>().expect("ModelConditionUpgradeModuleData")),
            object_id,
            mux,
        }
    }

    fn upgrade_implementation(&mut self, object: &mut Object) {
        let condition_flag = self.data.read().condition_flag;
        if condition_flag != ModelConditionFlags::Invalid {
            object.set_model_condition_state(condition_flag);
            log::info!(
                "ModelConditionUpgrade: Setting condition flag {:?} for object {}",
                condition_flag,
                self.object_id
            );
        }
    }
}

impl UpgradeModuleInterface for ModelConditionUpgrade {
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

impl Module for ModelConditionUpgrade {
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
