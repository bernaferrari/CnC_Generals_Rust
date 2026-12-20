//! Base data for damage modules (matches C++ DamageModuleData).

use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Base data for all damage modules (matches C++ DamageModuleData).
#[derive(Debug, Clone, Default)]
pub struct DamageModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl ModuleData for DamageModuleData {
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
