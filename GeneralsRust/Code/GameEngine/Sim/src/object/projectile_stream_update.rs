//! Authored module data for ProjectileStreamUpdate.

use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// Authored module data for ProjectileStreamUpdate (no custom INI fields).
#[derive(Clone, Debug, Default)]
pub struct ProjectileStreamUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl_module_data!(ProjectileStreamUpdateModuleData);

impl ProjectileStreamUpdateModuleData {
    pub fn parse_from_ini(&mut self, _ini: &mut INI) -> Result<(), INIError> {
        Ok(())
    }
}
