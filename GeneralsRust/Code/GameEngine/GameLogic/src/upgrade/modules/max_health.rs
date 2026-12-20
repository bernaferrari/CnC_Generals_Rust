// MaxHealthUpgrade - Increases unit max health
use crate::upgrade::modules::upgrade_mux::UpgradeMuxRuntime;
use super::super::UpgradeMask;
use super::upgrade_mux::{UpgradeModuleInterface, UpgradeMux};
use crate::common::*;
use game_engine::common::thing::module::{Module, ModuleData, NameKeyType};

pub use generals_sim::object::upgrade_module_data::MaxHealthUpgradeModuleData;


pub struct MaxHealthUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataView<MaxHealthUpgradeModuleData>,
    object_id: ObjectID,
    mux: UpgradeMux,
}

impl MaxHealthUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: game_engine::common::thing::module::ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        let mux = UpgradeMux::new_shared(game_engine::common::thing::module::ModuleDataView::new(data.clone(), |data| &data.as_any().downcast_ref::<MaxHealthUpgradeModuleData>().expect("MaxHealthUpgradeModuleData").upgrade_mux_data));
        Self {
            module_name_key,
            data: game_engine::common::thing::module::ModuleDataView::new(data, |data| data.as_any().downcast_ref::<MaxHealthUpgradeModuleData>().expect("MaxHealthUpgradeModuleData")),
            object_id,
            mux,
        }
    }

    fn upgrade_implementation(&mut self, object: &mut Object) {
        if let Some(body) = object.get_body() {
            if let Ok(mut body_guard) = body.lock() {
                let current_max = body_guard.get_max_health();
                let (health_bonus, change_type) = {
                    let data = self.data.read();
                    (data.health_bonus, data.change_type)
                };
                let new_max = current_max + health_bonus;
                let _ = body_guard.set_max_health(new_max, change_type);
                log::info!(
                    "MaxHealthUpgrade: Increased max health from {} to {} for object {}",
                    current_max,
                    new_max,
                    self.object_id
                );
            }
        }
    }
}

impl UpgradeModuleInterface for MaxHealthUpgrade {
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

impl Module for MaxHealthUpgrade {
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
