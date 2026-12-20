//! Stubbed object upgrade runtime modules.
//!
//! Runtime bodies were removed while keeping INI `*ModuleData` types,
//! `SpecialPowerDataParseFromIni` parsing, and zero-sized stubs for callers.

use std::any::Any;
use std::sync::{Arc, RwLock};

use crate::common::{ObjectID, UpgradeMaskType};
use crate::modules::{BehaviorModuleInterface, UpgradeModuleInterface};
use crate::object::special_power_module::SpecialPowerDataParseFromIni;
use crate::player::Player;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataView, NameKeyType};

/// Zero-sized no-op stub for deleted `object::upgrade::*` runtime modules.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopUpgradeModule;

impl NoopUpgradeModule {
    pub fn new(
        _module_name_key: NameKeyType,
        _data: ModuleDataHandle,
        _object_id: ObjectID,
    ) -> Self {
        Self
    }

    pub fn is_applied(&self) -> bool {
        false
    }

    pub fn is_disable_proof(&self) -> bool {
        false
    }

    pub(crate) fn can_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        false
    }

    pub(crate) fn prepare_upgrade<T>(
        &self,
        _upgrade_mask: UpgradeMaskType,
    ) -> Option<ModuleDataView<T>> {
        None
    }

    pub(crate) fn remove_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) {}

    pub(crate) fn finish_upgrade(&mut self) {}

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
    fn can_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        false
    }

    fn apply_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        false
    }

    fn remove_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) {}
}

impl BehaviorModuleInterface for NoopUpgradeModule {
    fn get_module_name(&self) -> &str {
        "NoopUpgradeModule"
    }
}

/// Zero-sized no-op stub for upgrade modules whose `finish_upgrade` accepts `&mut Object`.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopOwnerFinishUpgradeModule;

impl NoopOwnerFinishUpgradeModule {
    pub fn new(
        _module_name_key: NameKeyType,
        _data: ModuleDataHandle,
        _object_id: ObjectID,
    ) -> Self {
        Self
    }

    pub(crate) fn can_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        false
    }

    pub(crate) fn prepare_upgrade<T>(
        &self,
        _upgrade_mask: UpgradeMaskType,
    ) -> Option<ModuleDataView<T>> {
        None
    }

    pub(crate) fn remove_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) {}

    pub(crate) fn finish_upgrade(&mut self, _owner: &mut crate::object::Object) {}

    pub(crate) fn refresh_for_object(&self, _owner: &mut crate::object::Object) {}
}

impl Module for NoopOwnerFinishUpgradeModule {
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

impl UpgradeModuleInterface for NoopOwnerFinishUpgradeModule {
    fn can_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        false
    }

    fn apply_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        false
    }

    fn remove_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) {}
}

impl BehaviorModuleInterface for NoopOwnerFinishUpgradeModule {
    fn get_module_name(&self) -> &str {
        "NoopOwnerFinishUpgradeModule"
    }
}

/// Parses `UnpauseSpecialPowerUpgradeModuleData` using `GameLogic`'s canonical
/// `SpecialPowerStore` so `Arc<SpecialPowerTemplate>` pointer identity is preserved.
pub fn parse_unpause_special_power_upgrade_from_ini(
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
    pub use crate::upgrade::modules::upgrade_mux::UpgradeMuxData;
}

pub mod active_shroud_upgrade {
    pub use super::NoopUpgradeModule as ActiveShroudUpgrade;
}

pub mod armor_upgrade {
    pub use super::NoopUpgradeModule as ArmorUpgrade;
    pub use game_engine::common::system::upgrade::ArmorUpgradeModuleData;

    pub(crate) fn apply_to_object(
        _data: &ArmorUpgradeModuleData,
        _owner: &mut crate::object::Object,
    ) {
    }
}

pub mod command_set_upgrade {
    pub use super::NoopUpgradeModule as CommandSetUpgrade;
}

pub mod cost_modifier_upgrade {
    pub use super::NoopUpgradeModule as CostModifierUpgrade;
    pub use game_engine::common::system::upgrade::CostModifierUpgradeModuleData;

    pub(crate) fn apply_to_object(
        _data: &CostModifierUpgradeModuleData,
        _owner: &mut crate::object::Object,
    ) {
    }
}

pub mod experience_scalar_upgrade {
    pub use super::NoopUpgradeModule as ExperienceScalarUpgrade;
    pub use game_engine::common::system::upgrade::ExperienceScalarUpgradeModuleData;

    pub(crate) fn apply_to_object(
        _data: &ExperienceScalarUpgradeModuleData,
        _owner: &mut crate::object::Object,
    ) {
    }
}

pub mod grant_science_upgrade {
    pub use super::NoopUpgradeModule as GrantScienceUpgrade;
}

pub mod locomotor_set_upgrade {
    pub use super::NoopUpgradeModule as LocomotorSetUpgrade;
    pub use generals_sim::object::locomotor_set_upgrade::LocomotorSetUpgradeModuleData;
}

pub mod max_health_upgrade {
    pub use super::NoopUpgradeModule as MaxHealthUpgrade;
    pub use game_engine::common::system::upgrade::MaxHealthUpgradeModuleData;

    pub(crate) fn apply_to_object(
        _data: &MaxHealthUpgradeModuleData,
        _owner: &mut crate::object::Object,
        _loading_map: Option<bool>,
    ) {
    }
}

pub mod model_condition_upgrade {
    pub use super::NoopUpgradeModule as ModelConditionUpgrade;
}

pub mod object_creation_upgrade {
    pub use crate::upgrade::modules::object_creation::{
        ObjectCreationUpgrade, ObjectCreationUpgradeModuleData,
    };
}

pub mod passengers_fire_upgrade {
    pub use super::NoopOwnerFinishUpgradeModule as PassengersFireUpgrade;
    pub use game_engine::common::system::upgrade::PassengersFireUpgradeModuleData;
}

pub mod power_plant_upgrade {
    pub use super::NoopUpgradeModule as PowerPlantUpgrade;
}

pub mod radar_upgrade {
    pub use super::NoopUpgradeModule as RadarUpgrade;
    pub use game_engine::common::system::upgrade::RadarUpgradeModuleData;
}

pub mod replace_object_upgrade {
    pub use super::NoopUpgradeModule as ReplaceObjectUpgrade;
}

pub mod status_bits_upgrade {
    pub use super::NoopUpgradeModule as StatusBitsUpgrade;
    pub use game_engine::common::system::upgrade::StatusBitsUpgradeModuleData;

    pub(crate) fn apply_to_object(
        _data: &StatusBitsUpgradeModuleData,
        _owner: &mut crate::object::Object,
    ) {
    }
}

pub mod stealth_upgrade {
    pub use super::NoopUpgradeModule as StealthUpgrade;
}

pub mod subobjects_upgrade {
    pub use super::NoopOwnerFinishUpgradeModule as SubObjectsUpgrade;
    pub use game_engine::common::system::upgrade::SubObjectsUpgradeModuleData;
}

pub mod unpause_special_power_upgrade {
    pub use super::NoopUpgradeModule as UnpauseSpecialPowerUpgrade;
    pub use super::parse_unpause_special_power_upgrade_from_ini;
    pub use generals_sim::object::unpause_special_power_upgrade::UnpauseSpecialPowerUpgradeModuleData;
}

pub mod weapon_bonus_upgrade {
    pub use super::NoopUpgradeModule as WeaponBonusUpgrade;
    pub use game_engine::common::system::upgrade::WeaponBonusUpgradeModuleData;

    pub(crate) fn apply_to_object(_owner: &mut crate::object::Object) {}
}

pub mod weapon_set_upgrade {
    pub use super::NoopUpgradeModule as WeaponSetUpgrade;
}

// Re-export commonly used types
pub use active_shroud_upgrade::ActiveShroudUpgrade;
pub use armor_upgrade::ArmorUpgrade;
pub use command_set_upgrade::CommandSetUpgrade;
pub use cost_modifier_upgrade::{CostModifierUpgrade, CostModifierUpgradeModuleData};
pub use experience_scalar_upgrade::ExperienceScalarUpgrade;
pub use grant_science_upgrade::GrantScienceUpgrade;
pub use locomotor_set_upgrade::{LocomotorSetUpgrade, LocomotorSetUpgradeModuleData};
pub use max_health_upgrade::MaxHealthUpgrade;
pub use model_condition_upgrade::ModelConditionUpgrade;
pub use object_creation_upgrade::{ObjectCreationUpgrade, ObjectCreationUpgradeModuleData};
pub use passengers_fire_upgrade::PassengersFireUpgrade;
pub use power_plant_upgrade::PowerPlantUpgrade;
pub use radar_upgrade::RadarUpgrade;
pub use replace_object_upgrade::ReplaceObjectUpgrade;
pub use status_bits_upgrade::StatusBitsUpgrade;
pub use stealth_upgrade::StealthUpgrade;
pub use subobjects_upgrade::{SubObjectsUpgrade, SubObjectsUpgradeModuleData};
pub use unpause_special_power_upgrade::{
    UnpauseSpecialPowerUpgrade, UnpauseSpecialPowerUpgradeModuleData,
};
pub use weapon_bonus_upgrade::WeaponBonusUpgrade;
pub use weapon_set_upgrade::WeaponSetUpgrade;
