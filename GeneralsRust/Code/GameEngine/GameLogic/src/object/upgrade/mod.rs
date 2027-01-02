//! Stubbed object upgrade runtime modules.
//!
//! Runtime bodies were removed while keeping INI `*ModuleData` types,
//! `SpecialPowerDataParseFromIni` parsing, and zero-sized stubs for callers.

use std::any::Any;
use std::sync::{Arc, RwLock};

use crate::modules::{BehaviorModuleInterface, UpgradeModuleInterface};
use crate::object::special_power_module::SpecialPowerDataParseFromIni;
use crate::player::Player;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{Module, NameKeyType};

/// Zero-sized no-op stub for deleted `object::upgrade::*` runtime modules.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct NoopUpgradeModule;

impl NoopUpgradeModule {

    pub(crate) fn is_applied(&self) -> bool {
        false
    }

    pub(crate) fn is_disable_proof(&self) -> bool {
        false
    }

    pub(crate) fn enabled_applied_radar_proof(&self, _disabled: bool) -> Option<bool> {
        None
    }

    pub(crate) fn set_applied_owned(&mut self, _applied: bool) {}

    pub(crate) fn on_delete(&mut self, _object: &mut crate::object::Object) {}

    pub(crate) fn on_capture(
        &mut self,
        _object: &mut crate::object::Object,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        _new_owner: Option<&Arc<RwLock<Player>>>,
    ) {
    }
}

impl Module for NoopUpgradeModule {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        0
    }
}

impl UpgradeModuleInterface for NoopUpgradeModule {


}

impl BehaviorModuleInterface for NoopUpgradeModule {
}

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

pub mod upgrade_module {
    
}

pub mod active_shroud_upgrade {
    
}

pub mod armor_upgrade {
    
    
}

pub mod command_set_upgrade {
    
}

pub mod cost_modifier_upgrade {
    pub(crate) use super::NoopUpgradeModule as CostModifierUpgrade;
}

pub mod experience_scalar_upgrade {
    
    
}

pub mod grant_science_upgrade {
    
}

pub mod locomotor_set_upgrade {
}

pub mod max_health_upgrade {
    
    
}

pub mod model_condition_upgrade {
    
}

pub mod object_creation_upgrade {
}

pub mod passengers_fire_upgrade {
    
}

pub mod power_plant_upgrade {
    pub(crate) use super::NoopUpgradeModule as PowerPlantUpgrade;
}

pub mod radar_upgrade {
    pub(crate) use super::NoopUpgradeModule as RadarUpgrade;
    
}

pub mod replace_object_upgrade {
    
}

pub mod status_bits_upgrade {
    
    
}

pub mod stealth_upgrade {
    
}

pub mod subobjects_upgrade {
}

pub mod unpause_special_power_upgrade {
    
    
    
}

pub mod weapon_bonus_upgrade {
    
    
}

pub mod weapon_set_upgrade {
    
}

// Re-export commonly used types
