//! CashBountyPower
//!
//! Port of CashBountyPower.h and CashBountyPower.cpp
//! Author: Steven Johnson (C++), Rust Port
//!
//! Sets the player's cash bounty percentage when the object is created.
//! When enemy units are killed, the controlling player receives a percentage
//! of the killed unit's build cost as cash.

use std::sync::Arc;

use game_engine::common::ini::{INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, NameKeyType};

use crate::common::science::ScienceType;
use crate::common::{ObjectID, Real};
use crate::helpers::TheGameLogic;
use crate::modules::BehaviorModuleInterface;
use crate::object::special_power_module::SpecialPowerDataParseFromIni;

pub use generals_sim::object::special_power_data::CashBountyPowerModuleData;

pub fn parse_cash_bounty_power_from_ini(
    data: &mut CashBountyPowerModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    // The C++ subclass adds its leaf table after SpecialPowerModuleData.
    ini.init_from_ini_with_inherited_fields(
        data,
        |data| &mut data.base,
        crate::object::special_power_module::SPECIAL_POWER_MODULE_FIELDS,
        generals_sim::object::special_power_data::CASH_BOUNTY_POWER_FIELDS,
    )
}

impl SpecialPowerDataParseFromIni for CashBountyPowerModuleData {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_cash_bounty_power_from_ini(self, ini)
    }
}


/// CashBountyPower module.
///
/// Matches C++ CashBountyPower which extends SpecialPowerModule.
/// When the owning object is created, it sets the controlling player's
/// cash bounty to the configured percentage (if the player has the
/// required science).
pub struct CashBountyPower {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    owner_object_id: ObjectID,
    base_module: crate::object::special_power_module::SpecialPowerModule,
}

impl CashBountyPower {
    pub fn new(
        module_name_key: NameKeyType,
        owner_object_id: ObjectID,
        data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let base_module = super::interface::make_shared_base_module!(owner_object_id, data, CashBountyPowerModuleData);
        Self {
            module_name_key,
            owner_object_id,
            base_module,
            data,
        }
    }

    /// Find the bounty value for the current player.
    /// In C++ this checks upgrade pairs, but that feature is #ifdef NOT_IN_USE.
    /// Matches C++ CashBountyPower::findBounty().
    fn find_bounty(&self) -> Real {
        self.data.read().as_any().downcast_ref::<CashBountyPowerModuleData>()
            .expect("CashBountyPower data type").default_bounty
    }

    /// Apply bounty with no science gate (C++ onSpecialPowerCreation).
    fn apply_bounty(&self) {
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return;
        };
        let Ok(owner_guard) = owner.read() else {
            return;
        };
        let bounty = self.find_bounty();
        owner_guard.with_controlling_player_mut(|player_write| {
            if bounty > player_write.get_cash_bounty() {
                player_write.set_cash_bounty(bounty);
            }
        });
    }

    /// Apply the bounty if the player already has the required science.
    /// Matches C++ CashBountyPower::onObjectCreated().
    fn apply_bounty_if_applicable(&self) {
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return;
        };
        let Ok(owner_guard) = owner.read() else {
            return;
        };
        let has_required_science = owner_guard.with_controlling_player(|player_guard| {
            let data = self.data.read();
            let required_science = data.downcast_ref::<CashBountyPowerModuleData>()
                .expect("CashBountyPower data type").base
                .special_power_template
                .as_ref()
                .map(|t| t.get_required_science())
                .unwrap_or(ScienceType::default());
            player_guard.has_science(required_science)
        });
        if has_required_science == Some(true) {
            self.apply_bounty();
        }
    }

    fn dispatch_do_special_power(
        &mut self,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        // C++ CashBountyPower does not override doSpecialPower*.
        self.base_module.do_special_power(command_options);
    }

    fn dispatch_do_special_power_at_object(
        &mut self,
        object_id: crate::object::special_power_module::ObjectId,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        self.base_module
            .do_special_power_at_object(object_id, command_options);
    }

    fn dispatch_do_special_power_at_location(
        &mut self,
        location: &crate::common::Coord3D,
        angle: f32,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        self.base_module
            .do_special_power_at_location(location, angle, command_options);
    }

    fn dispatch_reference_thing_template(&self) -> Option<String> {
        None
    }

    fn dispatch_on_special_power_creation(&mut self) {
        self.apply_bounty();
    }
}

impl Module for CashBountyPower {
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
        self.apply_bounty_if_applicable();
    }
}

impl BehaviorModuleInterface for CashBountyPower {
    fn get_module_name(&self) -> &'static str {
        "CashBountyPower"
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
super::interface::impl_special_power_subclass!(CashBountyPower);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cash_bounty_default() {
        let data = CashBountyPowerModuleData::default();
        assert_eq!(data.default_bounty, 0.0);
    }

    #[test]
    fn test_find_bounty() {
        let mut data = CashBountyPowerModuleData::default();
        data.default_bounty = 0.2;
        let arc_data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let power = CashBountyPower::new(0, 0, arc_data.clone());
        assert!((power.find_bounty() - 0.2).abs() < f32::EPSILON);
        {
            let mut data = arc_data.write();
            let data = (&mut *data as &mut dyn std::any::Any)
                .downcast_mut::<CashBountyPowerModuleData>().unwrap();
            data.default_bounty = 0.4;
        }
        assert!((power.find_bounty() - 0.4).abs() < f32::EPSILON);
    }
}
