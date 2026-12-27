use std::any::Any;

use crate::prelude::*;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    FireSpreadControlInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
};
use generals_sim::fire_spread::FireSpreadUpdateModuleData;

#[derive(Debug, Clone)]
pub struct FireSpreadUpdate {
    module_data: ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
}

impl FireSpreadUpdate {
    pub fn new(_thing: ThingId, module_data: FireSpreadUpdateModuleData) -> Self {
        Self {
            module_data: ModuleDataHandle::new(module_data),
            next_call_frame_and_phase: UpdateSleepTime::Forever.to_u32(),
        }
    }

    pub fn with_module_data(_thing: ThingId, module_data: ModuleDataHandle) -> Self {
        Self {
            module_data,
            next_call_frame_and_phase: UpdateSleepTime::Forever.to_u32(),
        }
    }

    pub fn update_simple(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }

    pub fn record_scheduled_wake(&mut self, frame: u32, phase: crate::modules::SleepyUpdatePhase) {
        self.next_call_frame_and_phase = (frame.min(0x3fff_ffff) << 2) | phase as u32;
    }
}

impl game_engine::common::thing::update_module::UpdateModuleInterface for FireSpreadUpdate {
    fn update_simple(&mut self) -> game_engine::common::thing::update_module::UpdateSleepTime {
        UpdateSleepTime::Forever
    }

    fn update_scheduled(
        &mut self,
        _context: &mut dyn game_engine::common::thing::update_module::UpdateScheduleContext,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(UpdateSleepTime::Forever)
    }
}

pub struct FireSpreadUpdateModule {
    behavior: FireSpreadUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl FireSpreadUpdateModule {
    pub fn new(
        mut behavior: FireSpreadUpdate,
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

    pub fn behavior_mut(&mut self) -> &mut FireSpreadUpdate {
        &mut self.behavior
    }
}

impl Module for FireSpreadUpdateModule {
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

    fn get_fire_spread_control_interface(&mut self) -> Option<&mut dyn FireSpreadControlInterface> {
        Some(self)
    }

    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(&mut self.behavior)
    }

    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.behavior.next_call_frame_and_phase >> 2)
    }

    fn record_scheduled_wake(&mut self, frame: u32, phase: crate::modules::SleepyUpdatePhase) {
        self.behavior.record_scheduled_wake(frame, phase);
    }
}

impl FireSpreadControlInterface for FireSpreadUpdateModule {
    fn wake_delay_if_aflame(&mut self, _is_aflame: bool) -> Option<u32> {
        None
    }

    fn wake_delay_if_aflame_with_random(
        &mut self,
        _is_aflame: bool,
        _random: &mut dyn game_engine::common::common_services::LogicRandom,
    ) -> Result<Option<u32>, String> {
        Ok(None)
    }
}
