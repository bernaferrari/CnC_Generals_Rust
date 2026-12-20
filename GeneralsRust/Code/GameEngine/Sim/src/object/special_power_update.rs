//! Authored module data for `SpecialPowerUpdateModule`.

use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{SCIENCE_INVALID, ScienceType};

/// Module data for `SpecialPowerUpdateModule`.
#[derive(Debug, Clone)]
pub struct SpecialPowerUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub extra_required_science: ScienceType,
}

impl Default for SpecialPowerUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            extra_required_science: SCIENCE_INVALID,
        }
    }
}

impl ModuleData for SpecialPowerUpdateModuleData {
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
