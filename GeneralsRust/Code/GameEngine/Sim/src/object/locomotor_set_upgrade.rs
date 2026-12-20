//! Authored module data for `LocomotorSetUpgrade`.

use game_engine::common::ini::{INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::NameKeyType;

/// Module data describing the locomotor set upgrade.
#[derive(Debug, Clone, Default)]
pub struct LocomotorSetUpgradeModuleData {
    pub module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
}

impl_module_data!(LocomotorSetUpgradeModuleData);

impl LocomotorSetUpgradeModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.upgrade_mux_data.parse_from_ini(ini)
    }
}
