//! SupplyTruckAIUpdate module data + compatibility shim.
//!
//! Ported from GameLogic/Module/SupplyTruckAIUpdate.h.

pub use crate::ai::modules::SupplyTruckAIUpdate;
pub use generals_sim::object::ai_subclass_data::SupplyTruckAIUpdateModuleData;

use std::sync::Arc;

use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

/// Module wrapper for SupplyTruckAIUpdate to align with module system expectations.
#[derive(Debug)]
pub struct SupplyTruckAIUpdateModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
}

impl SupplyTruckAIUpdateModule {
    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
        Self {
            module_name_key,
            data,
        }
    }
}

impl Module for SupplyTruckAIUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}
