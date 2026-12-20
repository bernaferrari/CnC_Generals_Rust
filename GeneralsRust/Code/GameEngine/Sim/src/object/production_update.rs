//! Authored module data for ProductionUpdate.

use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored queue/quantity configuration for `ProductionUpdate`.
#[derive(Clone, Debug)]
pub struct ProductionUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub max_queue_entries: i32,
    pub quantity_modifier: Vec<f32>,
}

impl Default for ProductionUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            max_queue_entries: 5,
            quantity_modifier: vec![1.0],
        }
    }
}

impl ModuleData for ProductionUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}
