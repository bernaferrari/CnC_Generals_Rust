// StatusBitsUpgrade - Sets object status bits
use crate::upgrade::modules::upgrade_mux::UpgradeMuxRuntime;
use super::super::UpgradeMask;
use super::upgrade_mux::{UpgradeModuleInterface, UpgradeMux};
use crate::common::*;
use game_engine::common::thing::module::{Module, ModuleData, NameKeyType};

pub use generals_sim::object::upgrade_module_data::StatusBitsUpgradeModuleData;

pub struct StatusBitsUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataView<StatusBitsUpgradeModuleData>,
    mux: UpgradeMux,
}

impl StatusBitsUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: game_engine::common::thing::module::ModuleDataHandle,
        _object_id: ObjectID,
    ) -> Self {
        let mux = UpgradeMux::new_shared(game_engine::common::thing::module::ModuleDataView::new(data.clone(), |data| &data.as_any().downcast_ref::<StatusBitsUpgradeModuleData>().expect("StatusBitsUpgradeModuleData").upgrade_mux_data));
        Self {
            module_name_key,
            data: game_engine::common::thing::module::ModuleDataView::new(data, |data| data.as_any().downcast_ref::<StatusBitsUpgradeModuleData>().expect("StatusBitsUpgradeModuleData")),
            mux,
        }
    }

    fn upgrade_implementation(&mut self, object: &mut Object) {
        let (status_to_set, status_to_clear) = {
            let data = self.data.read();
            (data.status_to_set, data.status_to_clear)
        };
        if status_to_set.any() {
            object.set_status(status_to_set, true);
        }
        if status_to_clear.any() {
            object.set_status(status_to_clear, false);
        }
    }
}

impl UpgradeModuleInterface for StatusBitsUpgrade {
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
    fn force_refresh_upgrade(&mut self, _object: &mut Object) {}
}

impl Module for StatusBitsUpgrade {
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

