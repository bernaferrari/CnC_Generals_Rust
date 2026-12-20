//! Authored module data for ProjectileStreamUpdate.

use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored module data for ProjectileStreamUpdate (no custom INI fields).
#[derive(Clone, Debug, Default)]
pub struct ProjectileStreamUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl ModuleData for ProjectileStreamUpdateModuleData {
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

impl ProjectileStreamUpdateModuleData {
    pub fn parse_from_ini(&mut self, _ini: &mut INI) -> Result<(), INIError> {
        Ok(())
    }
}
