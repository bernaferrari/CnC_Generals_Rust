use std::any::Any;

use crate::common::{AsciiString, ObjectID, UnsignedInt};
use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    CommandButtonHuntControlInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
};

pub use generals_sim::object::misc_update_data::CommandButtonHuntUpdateModuleData;

#[derive(Debug)]
pub struct CommandButtonHuntUpdate {
    module_data: ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
}

impl CommandButtonHuntUpdate {
    pub fn new(_object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
        Self {
            module_data,
            next_call_frame_and_phase: UpdateSleepTime::Forever.to_u32(),
        }
    }

    pub fn on_object_created(&mut self) {}

    pub fn set_command_button(&mut self, _button_name: String) {}

    pub fn update(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

impl UpdateModuleInterface for CommandButtonHuntUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

impl BehaviorModuleInterface for CommandButtonHuntUpdate {
    fn get_module_name(&self) -> &'static str {
        "CommandButtonHuntUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

pub struct CommandButtonHuntUpdateModule {
    behavior: CommandButtonHuntUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl CommandButtonHuntUpdateModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        mut behavior: CommandButtonHuntUpdate,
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

    pub fn behavior_mut(&mut self) -> &mut CommandButtonHuntUpdate {
        &mut self.behavior
    }
}

impl Module for CommandButtonHuntUpdateModule {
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

    fn get_command_button_hunt_control_interface(
        &mut self,
    ) -> Option<&mut dyn CommandButtonHuntControlInterface> {
        Some(self)
    }

    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}

impl CommandButtonHuntControlInterface for CommandButtonHuntUpdateModule {
    fn set_command_button(&mut self, _button_name: String) {}
}
