//! SpyVisionSpecialPower
//!
//! Port of SpyVisionSpecialPower.h and SpyVisionSpecialPower.cpp
//! Author: Graham Smallwood (C++), Rust Port
//!
//! Reveals enemy unit vision to the player for a duration.
//! The duration can be extended by capturing units (contained count bonus).
//! Delegates to SpyVisionUpdate for the actual shroud/vision manipulation.

use game_engine::common::ini::{INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleDataHandle, NameKeyType};

use crate::common::{ObjectID, UnsignedInt};
use crate::helpers::TheGameLogic;
use crate::modules::{BehaviorModuleInterface, ContainModuleInterface};
use crate::object::special_power_module::SpecialPowerDataParseFromIni;

pub use generals_sim::object::special_power_data::SpyVisionSpecialPowerModuleData;

pub fn parse_spy_vision_special_power_from_ini(
    data: &mut SpyVisionSpecialPowerModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    // The C++ subclass adds its leaf table after SpecialPowerModuleData.
    ini.init_from_ini_with_inherited_fields(
        data,
        |data| &mut data.base,
        crate::object::special_power_module::SPECIAL_POWER_MODULE_FIELDS,
        generals_sim::object::special_power_data::SPY_VISION_SPECIAL_POWER_FIELDS,
    )
}

impl SpecialPowerDataParseFromIni for SpyVisionSpecialPowerModuleData {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_spy_vision_special_power_from_ini(self, ini)
    }
}


/// SpyVisionSpecialPower module.
///
/// Matches C++ SpyVisionSpecialPower which extends SpecialPowerModule.
/// When activated, calculates duration based on contained units and
/// delegates to the SpyVisionUpdate module on the same object.
pub struct SpyVisionSpecialPower {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    owner_object_id: ObjectID,
    base_module: crate::object::special_power_module::SpecialPowerModule,
}

impl SpyVisionSpecialPower {
    pub fn new(
        module_name_key: NameKeyType,
        owner_object_id: ObjectID,
        data: ModuleDataHandle,
    ) -> Self {
        let base_module = super::interface::make_shared_base_module!(owner_object_id, data, SpyVisionSpecialPowerModuleData);
        Self {
            module_name_key,
            owner_object_id,
            base_module,
            data,
        }
    }

    /// Activate the spy vision special power.
    /// Matches C++ SpyVisionSpecialPower::doSpecialPower().
    pub fn do_special_power(&self, _command_options: u32) {
        // Check if disabled
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
            self.owner_object_id,
            |owner_guard| {
                if owner_guard.is_disabled() {
                    return;
                }
            },
        );

        // Calculate duration from module data
        // Matches C++ SpyVisionSpecialPower::doSpecialPower() duration calculation
        let (mut duration, bonus_duration, max_duration) = {
            let guard = self.data.read();
            let data = guard.as_any().downcast_ref::<SpyVisionSpecialPowerModuleData>()
                .expect("spy vision special power data type");
            (data.base_duration_in_frames, data.bonus_duration_per_captured_in_frames, data.max_duration_in_frames)
        };

        // Check if the owner object has a contain module for bonus duration
        if let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) {
            let contain = {
                let owner_read = owner.read().ok();
                owner_read.and_then(|guard| guard.get_contain())
            };

            if let Some(contain_arc) = contain {
                if let Ok(contain_guard) = contain_arc.lock() {
                    // For every captured unit we get a bonus
                    let contain_count = contain_guard.get_contain_count();
                    duration = duration.saturating_add(
                        contain_count
                            .saturating_mul(bonus_duration),
                    );

                    // C++ always caps when contain exists, including MaxDuration==0.
                    if duration > max_duration {
                        duration = max_duration;
                    }
                }
            }

            // Find and activate the SpyVisionUpdate module
            // Matches C++: static const NameKeyType key_SpyVisionUpdate = NAMEKEY("SpyVisionUpdate");
            //             SpyVisionUpdate *update = (SpyVisionUpdate*)source->findUpdateModule(key_SpyVisionUpdate);
            if let Some(spy_update_handle) = {
                let owner_read = owner.read().ok();
                owner_read.and_then(|guard| guard.find_update_module("SpyVisionUpdate"))
            } {
                // Activate spy vision on the update module
                self.activate_spy_vision_update(&spy_update_handle, duration);
            }
        }
    }

    /// Activate spy vision on the SpyVisionUpdate module found on the object.
    fn activate_spy_vision_update(
        &self,
        handle: &crate::object::BehaviorModuleHandle,
        duration: UnsignedInt,
    ) {
        let activated = handle.with_module_downcast::<
            crate::object::update::spy_vision_update::SpyVisionUpdateModule,
            _,
            _,
        >(|module| {
            module.behavior_mut().activate_spy_vision(duration);
        });
        if activated.is_none() {
            log::warn!(
                "SpyVisionSpecialPower found SpyVisionUpdate but the module type did not match"
            );
        }
    }

    fn dispatch_do_special_power(
        &mut self,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        // C++ returns before SpecialPowerModule::doSpecialPower when the object is disabled.
        if let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) {
            if owner
                .read()
                .map(|guard| guard.is_disabled())
                .unwrap_or(false)
            {
                return;
            }
        }
        self.base_module.do_special_power(command_options);
        SpyVisionSpecialPower::do_special_power(self, command_options.bits());
    }

    fn dispatch_do_special_power_at_object(
        &mut self,
        object_id: crate::object::special_power_module::ObjectId,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        // C++ SpyVisionSpecialPower only overrides doSpecialPower.
        self.base_module
            .do_special_power_at_object(object_id, command_options);
    }

    fn dispatch_do_special_power_at_location(
        &mut self,
        location: &crate::common::Coord3D,
        angle: f32,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        // C++ SpyVisionSpecialPower only overrides doSpecialPower.
        self.base_module
            .do_special_power_at_location(location, angle, command_options);
    }

    fn dispatch_reference_thing_template(&self) -> Option<String> {
        None
    }

    fn dispatch_on_special_power_creation(&mut self) {}
}

impl Module for SpyVisionSpecialPower {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.data)
    }

    fn on_object_created(&mut self) {
        self.base_module.initialize_from_owner();
    }
}

impl BehaviorModuleInterface for SpyVisionSpecialPower {
    fn get_module_name(&self) -> &'static str {
        "SpyVisionSpecialPower"
    }
    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::SpecialPowerModuleInterface> {
        Some(self)
    }
    fn get_special_power_module_interface_const(
        &self,
    ) -> Option<&dyn crate::modules::SpecialPowerModuleInterface> {
        Some(self)
    }
}
super::interface::impl_special_power_subclass!(SpyVisionSpecialPower);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spy_vision_default() {
        let data = SpyVisionSpecialPowerModuleData::default();
        assert_eq!(data.base_duration_in_frames, 0);
        assert_eq!(data.bonus_duration_per_captured_in_frames, 0);
        assert_eq!(data.max_duration_in_frames, 0);
    }

    #[test]
    fn test_duration_capping() {
        let base = 1000u32;
        let bonus = 500u32;
        let max = 2500u32;

        // With 3 captured units: 1000 + 3*500 = 2500 -> capped at 2500
        let duration = base.saturating_add(3u32.saturating_mul(bonus));
        let capped = if duration > max { max } else { duration };
        assert_eq!(capped, 2500);

        // With 4 captured units: 1000 + 4*500 = 3000 -> capped at 2500
        let duration = base.saturating_add(4u32.saturating_mul(bonus));
        let capped = if duration > max { max } else { duration };
        assert_eq!(capped, 2500);

        // C++ MaxDuration default 0 collapses contain-bonus duration to 0.
        let duration = base.saturating_add(3u32.saturating_mul(bonus));
        let capped = if duration > 0 { 0 } else { duration };
        assert_eq!(capped, 0);
    }
}
