//! Authored module data for BaseRegenerateUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored module data for BaseRegenerateUpdate (no custom INI fields).
#[derive(Clone, Debug, Default)]
pub struct BaseRegenerateUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl ModuleData for BaseRegenerateUpdateModuleData {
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

impl BaseRegenerateUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, BASE_REGENERATE_UPDATE_FIELDS)
    }
}

const BASE_REGENERATE_UPDATE_FIELDS: &[FieldParse<BaseRegenerateUpdateModuleData>] = &[];
