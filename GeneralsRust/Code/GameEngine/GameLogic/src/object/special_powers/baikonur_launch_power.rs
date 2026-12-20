//! BaikonurLaunchPower
//!
//! Port of C++ `Object/SpecialPower/BaikonurLaunchPower.cpp`.

use std::sync::Arc;

use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{Module, NameKeyType};

use crate::common::{Coord3D, ModelConditionFlags, ObjectID};
use crate::helpers::{TheGameLogic, TheThingFactory};
use crate::modules::BehaviorModuleInterface;
use crate::object::special_power_module::{
    SpecialPowerCommandOptions, SpecialPowerDataParseFromIni, SpecialPowerModule,
};

pub use generals_sim::object::special_power_data::BaikonurLaunchPowerModuleData;

pub fn parse_baikonur_launch_power_from_ini(
    data: &mut BaikonurLaunchPowerModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    // The C++ subclass adds its leaf table after SpecialPowerModuleData.
    ini.init_from_ini_with_inherited_fields(
        data,
        |data| &mut data.base,
        crate::object::special_power_module::SPECIAL_POWER_MODULE_FIELDS,
        generals_sim::object::special_power_data::BAIKONUR_LAUNCH_POWER_FIELDS,
    )
}

impl SpecialPowerDataParseFromIni for BaikonurLaunchPowerModuleData {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_baikonur_launch_power_from_ini(self, ini)
    }
}


pub struct BaikonurLaunchPower {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    owner_object_id: ObjectID,
    base_module: SpecialPowerModule,
}

impl BaikonurLaunchPower {
    pub fn new(
        module_name_key: NameKeyType,
        owner_object_id: ObjectID,
        data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        Self {
            module_name_key,
            owner_object_id,
            base_module: super::interface::make_shared_base_module!(owner_object_id, data, BaikonurLaunchPowerModuleData),
            data,
        }
    }

    fn owner_is_disabled(&self) -> bool {
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return false;
        };
        owner
            .read()
            .map(|guard| guard.is_disabled())
            .unwrap_or(false)
    }

    fn open_launch_door(&self) {
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner.write() else {
            return;
        };
        owner_guard.set_model_condition_state(ModelConditionFlags::DOOR_1_OPENING);
    }

    pub fn do_special_power(&mut self, command_options: SpecialPowerCommandOptions) {
        if self.owner_is_disabled() {
            return;
        }

        self.base_module.do_special_power(command_options);
        self.open_launch_door();
    }

    pub fn do_special_power_at_location(
        &mut self,
        loc: &Coord3D,
        angle: f32,
        command_options: SpecialPowerCommandOptions,
    ) -> Result<(), String> {
        if self.owner_is_disabled() {
            return Ok(());
        }

        self.base_module
            .do_special_power_at_location(loc, angle, command_options);
        self.spawn_detonation(loc)
    }

    fn spawn_detonation(&self, loc: &Coord3D) -> Result<(), String> {
        let detonation_object = {
            let guard = self.data.read();
            guard.as_any().downcast_ref::<BaikonurLaunchPowerModuleData>()
                .expect("BaikonurLaunchPower data type").detonation_object.clone()
        };
        let Some(template) = TheThingFactory::find_template(detonation_object.as_str())
        else {
            return Ok(());
        };
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return Ok(());
        };
        let owner_guard = owner
            .read()
            .map_err(|_| "BaikonurLaunchPower owner lock poisoned".to_string())?;
        let Some(team) = owner_guard.get_team() else {
            return Ok(());
        };
        let team_guard = team
            .read()
            .map_err(|_| "BaikonurLaunchPower team lock poisoned".to_string())?;
        let factory = TheThingFactory::get().map_err(|err| err.to_string())?;
        let detonation = factory
            .new_object(template, &team_guard)
            .map_err(|err| err.to_string())?;
        detonation
            .write()
            .map_err(|_| "BaikonurLaunchPower detonation lock poisoned".to_string())?
            .set_position(loc)?;
        Ok(())
    }

    fn dispatch_do_special_power(
        &mut self,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        BaikonurLaunchPower::do_special_power(self, command_options);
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
        location: &Coord3D,
        angle: f32,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        let _ = BaikonurLaunchPower::do_special_power_at_location(
            self,
            location,
            angle,
            command_options,
        );
    }

    fn dispatch_reference_thing_template(&self) -> Option<String> {
        None
    }

    fn dispatch_on_special_power_creation(&mut self) {}
}

impl Module for BaikonurLaunchPower {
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

impl BehaviorModuleInterface for BaikonurLaunchPower {
    fn get_module_name(&self) -> &'static str {
        "BaikonurLaunchPower"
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
super::interface::impl_special_power_subclass!(BaikonurLaunchPower);
