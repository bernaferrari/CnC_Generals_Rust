use std::any::Any;

use crate::common::{AsciiString, BodyDamageType, ObjectID};
use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    BoneFxControlInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
};

pub use generals_sim::object::bone_fx::{BONE_FX_UPDATE_FIELDS, BoneFXUpdateModuleData};

#[derive(Debug, Clone)]
pub struct BoneFXUpdate {
    module_data: ModuleDataHandle,
}

impl BoneFXUpdate {
    pub fn new(_object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
        Self { module_data }
    }

    pub fn change_body_damage_state(
        &mut self,
        _old_state: BodyDamageType,
        _new_state: BodyDamageType,
    ) {
    }
}

impl UpdateModuleInterface for BoneFXUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

impl BehaviorModuleInterface for BoneFXUpdate {
    fn get_module_name(&self) -> &'static str {
        "BoneFXUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_bone_fx_control_interface(&mut self) -> Option<&mut dyn BoneFxControlInterface> {
        Some(self)
    }
}

impl BoneFxControlInterface for BoneFXUpdate {
    fn change_body_damage_state(&mut self, _old_state: u32, _new_state: u32) {}

    fn stop_all_bone_fx(&mut self) {}
}

pub struct BoneFXUpdateModule {
    behavior: BoneFXUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl BoneFXUpdateModule {
    pub fn new(
        mut behavior: BoneFXUpdate,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        behavior.module_data = module_data.clone();
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut BoneFXUpdate {
        &mut self.behavior
    }
}

impl Module for BoneFXUpdateModule {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_bone_fx_control_interface(&mut self) -> Option<&mut dyn BoneFxControlInterface> {
        Some(self)
    }

    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

impl BoneFxControlInterface for BoneFXUpdateModule {
    fn change_body_damage_state(&mut self, _old_state: u32, _new_state: u32) {}

    fn stop_all_bone_fx(&mut self) {}
}
