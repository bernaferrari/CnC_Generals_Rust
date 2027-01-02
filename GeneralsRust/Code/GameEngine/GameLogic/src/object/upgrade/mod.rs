//! Stubbed object upgrade runtime modules.
//!
//! Runtime bodies were removed while keeping INI `*ModuleData` types,
//! `SpecialPowerDataParseFromIni` parsing, and zero-sized stubs for callers.

use crate::object::special_power_module::SpecialPowerDataParseFromIni;
use game_engine::common::ini::{INI, INIError};

/// Parses `UnpauseSpecialPowerUpgradeModuleData` using `GameLogic`'s canonical
/// `SpecialPowerStore` so `Arc<SpecialPowerTemplate>` pointer identity is preserved.
pub(crate) fn parse_unpause_special_power_upgrade_from_ini(
    data: &mut generals_sim::object::unpause_special_power_upgrade::UnpauseSpecialPowerUpgradeModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    data.parse_from_ini_with_loader(
        ini,
        crate::object::special_power_template::special_power_template_from_ini,
    )
}

impl SpecialPowerDataParseFromIni
    for generals_sim::object::unpause_special_power_upgrade::UnpauseSpecialPowerUpgradeModuleData
{
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_unpause_special_power_upgrade_from_ini(self, ini)
    }
}

// Re-export commonly used types
