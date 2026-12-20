//! Authored module data for `StructureBody`.

use super::active_body::ActiveBodyModuleData;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Configuration data specific to structure bodies.
#[derive(Debug, Clone)]
pub struct StructureBodyModuleData {
    /// Base active body module data.
    pub base: ActiveBodyModuleData,
    // Structure bodies don't add any additional configuration fields
    // in the original implementation, but could be extended here if needed
}

impl Default for StructureBodyModuleData {
    fn default() -> Self {
        Self {
            base: ActiveBodyModuleData::default(),
        }
    }
}

impl From<ActiveBodyModuleData> for StructureBodyModuleData {
    fn from(base: ActiveBodyModuleData) -> Self {
        Self { base }
    }
}

impl StructureBodyModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }
}

impl ModuleData for StructureBodyModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}
