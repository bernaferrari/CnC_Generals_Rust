//! Stubbed special power behavior modules.
//!
//! Runtime bodies were removed while keeping INI `*ModuleData` re-exports,
//! `SpecialPowerDataParseFromIni` implementations, and zero-sized stubs for callers.

use std::any::Any;
use std::sync::Arc;

use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{Module, ModuleDataHandle, NameKeyType};

use crate::common::{Coord3D, ObjectID};
use crate::modules::{BehaviorModuleInterface, SpecialPowerModuleInterface};
use crate::object::special_power_module::{
    SPECIAL_POWER_MODULE_FIELDS, SpecialPowerDataParseFromIni,
};

pub use generals_sim::object::special_power_data::{
    BaikonurLaunchPowerModuleData, CashBountyPowerModuleData, CashHackSpecialPowerModuleData,
    CashHackUpgrade, CleanupAreaPowerModuleData, DefectorSpecialPowerModuleData,
    DemoralizeSpecialPowerModuleData, FireWeaponPowerModuleData, OCLCreateLocType, OCLUpgrade,
    OclSpecialPowerModuleData, SpecialAbilityModuleData, SpyVisionSpecialPowerModuleData,
};

/// Zero-sized no-op stub for deleted `object::special_powers::*` runtime modules.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopSpecialPowerModule;

impl NoopSpecialPowerModule {
    pub fn new(
        _module_name_key: NameKeyType,
        _owner_object_id: ObjectID,
        _data: ModuleDataHandle,
    ) -> Self {
        Self
    }

    pub fn do_special_power(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn do_special_power_at_location(&self, _loc: &Coord3D, _angle: f32) -> Result<(), String> {
        Ok(())
    }
}

impl Module for NoopSpecialPowerModule {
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

impl BehaviorModuleInterface for NoopSpecialPowerModule {
    fn get_module_name(&self) -> &str {
        "NoopSpecialPowerModule"
    }

    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerModuleInterface> {
        Some(self)
    }

    fn get_special_power_module_interface_const(
        &self,
    ) -> Option<&dyn SpecialPowerModuleInterface> {
        Some(self)
    }
}

impl SpecialPowerModuleInterface for NoopSpecialPowerModule {
    fn activate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn can_activate(&self) -> bool {
        false
    }

    fn get_power_type(&self) -> u32 {
        0
    }

    fn get_ready_frame(&self) -> u32 {
        0
    }

    fn is_ready(&self) -> bool {
        false
    }

    fn get_special_power_template(&self) -> Option<Arc<dyn Any>> {
        None
    }

    fn get_power_name(&self) -> String {
        String::new()
    }

    fn get_percent_ready(&self) -> f32 {
        0.0
    }

    fn pause_countdown(&mut self, _pause: bool) {}

    fn mark_special_power_triggered(&mut self, _location: Option<&Coord3D>) {}
}

pub use NoopSpecialPowerModule as BaikonurLaunchPower;
pub use NoopSpecialPowerModule as CashBountyPower;
pub use NoopSpecialPowerModule as CashHackSpecialPower;
pub use NoopSpecialPowerModule as CleanupAreaPower;
pub use NoopSpecialPowerModule as DefectorSpecialPower;
pub use NoopSpecialPowerModule as DemoralizeSpecialPower;
pub use NoopSpecialPowerModule as FireWeaponPower;
pub use NoopSpecialPowerModule as OclSpecialPower;
pub use NoopSpecialPowerModule as SpecialAbility;
pub use NoopSpecialPowerModule as SpyVisionSpecialPower;

macro_rules! impl_special_power_data_parse {
    ($fn_name:ident, $data_ty:ty, $fields:expr) => {
        pub fn $fn_name(data: &mut $data_ty, ini: &mut INI) -> Result<(), INIError> {
            ini.init_from_ini_with_inherited_fields(
                data,
                |data| &mut data.base,
                SPECIAL_POWER_MODULE_FIELDS,
                $fields,
            )
        }

        impl SpecialPowerDataParseFromIni for $data_ty {
            fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
                $fn_name(self, ini)
            }
        }
    };
}

impl_special_power_data_parse!(
    parse_baikonur_launch_power_from_ini,
    BaikonurLaunchPowerModuleData,
    generals_sim::object::special_power_data::BAIKONUR_LAUNCH_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_cash_bounty_power_from_ini,
    CashBountyPowerModuleData,
    generals_sim::object::special_power_data::CASH_BOUNTY_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_cash_hack_special_power_from_ini,
    CashHackSpecialPowerModuleData,
    generals_sim::object::special_power_data::CASH_HACK_SPECIAL_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_cleanup_area_power_from_ini,
    CleanupAreaPowerModuleData,
    generals_sim::object::special_power_data::CLEANUP_AREA_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_defector_special_power_from_ini,
    DefectorSpecialPowerModuleData,
    generals_sim::object::special_power_data::DEFECTOR_SPECIAL_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_demoralize_special_power_from_ini,
    DemoralizeSpecialPowerModuleData,
    generals_sim::object::special_power_data::DEMORALIZE_SPECIAL_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_fire_weapon_power_from_ini,
    FireWeaponPowerModuleData,
    generals_sim::object::special_power_data::FIRE_WEAPON_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_ocl_special_power_from_ini,
    OclSpecialPowerModuleData,
    generals_sim::object::special_power_data::OCL_SPECIAL_POWER_FIELDS
);
impl_special_power_data_parse!(
    parse_special_ability_from_ini,
    SpecialAbilityModuleData,
    &[]
);
impl_special_power_data_parse!(
    parse_spy_vision_special_power_from_ini,
    SpyVisionSpecialPowerModuleData,
    generals_sim::object::special_power_data::SPY_VISION_SPECIAL_POWER_FIELDS
);

/// Compatibility re-export for `object_creation_list::advanced_nuggets` tests (untouched).
pub mod ocl_special_power {
    pub use super::{OCLCreateLocType, OCLUpgrade, OclSpecialPower, OclSpecialPowerModuleData};
}
