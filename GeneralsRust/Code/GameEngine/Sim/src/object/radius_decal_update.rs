//! Authored module data for RadiusDecalUpdate.

use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// INI-configurable data for RadiusDecalUpdate (no active fields in C++ parity).
#[derive(Clone, Debug, Default)]
pub struct RadiusDecalUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl ModuleData for RadiusDecalUpdateModuleData {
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
