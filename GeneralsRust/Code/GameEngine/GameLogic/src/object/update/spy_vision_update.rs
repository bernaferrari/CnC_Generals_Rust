use std::any::Any;
use std::sync::{Arc, RwLock};

use crate::common::*;
use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
use crate::player::Player;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleDataHandle, ModuleDataRead, NameKeyType, SpyVisionControlInterface,
};

pub use generals_sim::object::misc_update_data::SpyVisionUpdateModuleData;

#[derive(Debug)]
pub struct SpyVisionController;

impl SpyVisionController {
    pub fn new(_data: ModuleDataHandle, _object_id: ObjectID) -> Self {
        Self
    }

    pub fn activate_spy_vision(&mut self, _duration: UnsignedInt) {}

    pub fn on_capture(
        &mut self,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        _new_owner: Option<&Arc<RwLock<Player>>>,
    ) {
    }

    pub fn set_disabled_until_frame(&mut self, _frame: UnsignedInt) {}

    pub fn update(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

#[derive(Debug)]
pub struct SpyVisionUpdate {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
}

impl SpyVisionUpdate {
    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle, _object_id: ObjectID) -> Self {
        Self {
            module_name_key,
            data,
        }
    }

    pub fn activate_spy_vision(&mut self, _duration: UnsignedInt) {}

    pub(crate) fn bind_update_proxy(&mut self, _proxy: crate::object::UpdateModulePtr) {}

    pub fn upgrade_implementation(&mut self) {}

    pub fn set_disabled_until_frame(&mut self, _frame: UnsignedInt) {}

    pub fn initial_wake_frame(&self) -> UnsignedInt {
        0x3fff_ffff
    }
}

impl Module for SpyVisionUpdate {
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
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

pub struct SpyVisionUpdateModule {
    behavior: SpyVisionUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl SpyVisionUpdateModule {
    pub fn new(
        mut behavior: SpyVisionUpdate,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        behavior.data = module_data.clone();
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut SpyVisionUpdate {
        &mut self.behavior
    }
}

impl Module for SpyVisionUpdateModule {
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

    fn get_spy_vision_control_interface(&mut self) -> Option<&mut dyn SpyVisionControlInterface> {
        Some(self.behavior_mut())
    }

    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

impl UpdateModuleInterface for SpyVisionUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }

    fn update_scheduled(
        &mut self,
        _context: &mut dyn game_engine::common::thing::update_module::UpdateScheduleContext,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(UpdateSleepTime::Forever)
    }

    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(UpdateSleepTime::Forever)
    }
}

impl BehaviorModuleInterface for SpyVisionUpdate {
    fn get_module_name(&self) -> &'static str {
        "SpyVisionUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_spy_vision_update(
        &mut self,
    ) -> Option<&mut dyn crate::object::behavior::behavior_module::SpyVisionUpdate> {
        Some(self)
    }

    fn get_spy_vision_control_interface(&mut self) -> Option<&mut dyn SpyVisionControlInterface> {
        Some(self)
    }
}

impl crate::object::behavior::behavior_module::SpyVisionUpdate for SpyVisionUpdate {
    fn activate_spy_vision(&mut self, _duration: UnsignedInt) {}

    fn set_disabled_until_frame(
        &mut self,
        _frame: UnsignedInt,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

impl SpyVisionControlInterface for SpyVisionUpdate {
    fn set_disabled_until_frame(&mut self, _frame: u32) {}
}
