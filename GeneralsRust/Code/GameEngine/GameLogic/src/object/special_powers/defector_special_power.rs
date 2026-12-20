//! DefectorSpecialPower
//!
//! Port of DefectorSpecialPower.h and DefectorSpecialPower.cpp
//! Author: Mark Lorenzen (C++), Rust Port
//!
//! Allows the player to convert enemy units to their side by targeting them.
//! The targeted unit defects to the caster's team. Uses the SpecialPowerTemplate's
//! detection time for the defector duration.

use std::sync::{Arc, RwLock};

use game_engine::common::ini::{INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, NameKeyType};

use crate::common::ObjectID;
use crate::helpers::TheGameLogic;
use crate::modules::BehaviorModuleInterface;
use crate::object::special_power_module::SpecialPowerDataParseFromIni;
use crate::team::Team;

pub use generals_sim::object::special_power_data::DefectorSpecialPowerModuleData;

pub fn parse_defector_special_power_from_ini(
    data: &mut DefectorSpecialPowerModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    // The C++ subclass adds its leaf table after SpecialPowerModuleData.
    ini.init_from_ini_with_inherited_fields(
        data,
        |data| &mut data.base,
        crate::object::special_power_module::SPECIAL_POWER_MODULE_FIELDS,
        generals_sim::object::special_power_data::DEFECTOR_SPECIAL_POWER_FIELDS,
    )
}

impl SpecialPowerDataParseFromIni for DefectorSpecialPowerModuleData {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_defector_special_power_from_ini(self, ini)
    }
}


/// DefectorSpecialPower module.
///
/// Matches C++ DefectorSpecialPower which extends SpecialPowerModule.
/// When activated on an enemy object, the target defects to the caster's team.
pub struct DefectorSpecialPower {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    owner_object_id: ObjectID,
    base_module: crate::object::special_power_module::SpecialPowerModule,
}

impl DefectorSpecialPower {
    pub fn new(
        module_name_key: NameKeyType,
        owner_object_id: ObjectID,
        data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let base_module = super::interface::make_shared_base_module!(owner_object_id, data, DefectorSpecialPowerModuleData);
        Self {
            module_name_key,
            owner_object_id,
            base_module,
            data,
        }
    }

    /// Execute the defector power on a target object.
    /// Matches C++ DefectorSpecialPower::doSpecialPowerAtObject().
    pub fn do_special_power_at_object(&self, target_object_id: ObjectID) -> Result<(), String> {
        // Check if the owner is disabled
        let owner_disabled = crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner_guard| {
                owner_guard.is_disabled()
            })
            .unwrap_or(false);
        if owner_disabled {
            return Ok(());
        }

        // Sanity checks
        let Some(target) = TheGameLogic::find_object_by_id(target_object_id) else {
            return Ok(());
        };
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return Ok(());
        };

        // Get the detection time from the special power template
        let data = self.data.read();
        let detection_time = data.downcast_ref::<DefectorSpecialPowerModuleData>()
            .expect("DefectorSpecialPower data type").base
            .special_power_template
            .as_ref()
            .map(|t| t.get_detection_time())
            .unwrap_or(0);
        drop(data);

        // Get the caster's default team
        let new_team = {
            let Ok(owner_guard) = owner.read() else {
                return Ok(());
            };
            match owner_guard
                .with_controlling_player(|player_guard| player_guard.get_default_team())
            {
                Some(team) => team,
                None => return Ok(()),
            }
        };

        // Make the target defect to the caster's team
        // Matches C++: objectToMakeDefector->defect(self->getControllingPlayer()->getDefaultTeam(), time)
        if let Some(team) = new_team {
            if let Ok(mut target_guard) = target.write() {
                target_guard.defect(Some(team), detection_time);
            }
        }

        Ok(())
    }

    /// Execute the defector power at a location - returns immediately.
    /// Matches C++ DefectorSpecialPower::doSpecialPowerAtLocation() which only allows targeting objects.
    pub fn do_special_power_at_location(
        &self,
        _location: &crate::common::Coord3D,
    ) -> Result<(), String> {
        // C++: "only allowed at objects" - returns immediately
        Ok(())
    }

    fn dispatch_do_special_power(
        &mut self,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        self.base_module.do_special_power(command_options);
    }

    fn dispatch_do_special_power_at_object(
        &mut self,
        object_id: crate::object::special_power_module::ObjectId,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        self.base_module
            .do_special_power_at_object(object_id, command_options);
        let _ = DefectorSpecialPower::do_special_power_at_object(self, object_id);
    }

    fn dispatch_do_special_power_at_location(
        &mut self,
        location: &crate::common::Coord3D,
        _angle: f32,
        _command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        let _ = DefectorSpecialPower::do_special_power_at_location(self, location);
    }

    fn dispatch_reference_thing_template(&self) -> Option<String> {
        None
    }

    fn dispatch_on_special_power_creation(&mut self) {}
}

impl Module for DefectorSpecialPower {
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

impl BehaviorModuleInterface for DefectorSpecialPower {
    fn get_module_name(&self) -> &'static str {
        "DefectorSpecialPower"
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
super::interface::impl_special_power_subclass!(DefectorSpecialPower);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_defector_default() {
        let data = DefectorSpecialPowerModuleData::default();
        assert_eq!(data.fat_cursor_radius, 0.0);
    }

    #[test]
    fn test_do_special_power_at_location_returns_ok() {
        let data = DefectorSpecialPowerModuleData::default();
        let arc_data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let power = DefectorSpecialPower::new(0, 0, arc_data);
        let loc = crate::common::Coord3D::new(0.0, 0.0, 0.0);
        // Should return Ok (does nothing - only objects allowed)
        assert!(power.do_special_power_at_location(&loc).is_ok());
    }
}
