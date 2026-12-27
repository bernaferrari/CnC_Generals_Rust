use std::any::Any;
use std::sync::{Arc, Mutex};

use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

use crate::common::Real;

pub const MAX_WAYPOINTS: usize = 16;
pub const MAX_TURRETS: usize = 2;

pub use game_engine::common::thing::ai_update_data::{
    AI_UPDATE_FIELDS, AIUpdateModuleData, AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
    AUTO_ACQUIRE_IDLE_NO, AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED,
    TurretAIData,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LocoGoalType {
    #[default]
    None = 0,
    PositionOnPath = 1,
    PositionExplicit = 2,
    Angle = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GuardTargetType {
    Location = 0,
    Object = 1,
    Area = 2,
    #[default]
    None_ = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GuardMode {
    #[default]
    Normal = 0,
    GuardNormal = 1,
}

#[derive(Debug)]
pub struct AIUpdateInterfaceModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    runtime_ai: Option<Arc<Mutex<dyn crate::modules::AIUpdateInterface>>>,
    next_call_frame_and_phase: u32,
}

impl AIUpdateInterfaceModule {
    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
        Self {
            module_name_key,
            data,
            runtime_ai: None,
            next_call_frame_and_phase: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn runtime_ai_for_test(
        &self,
    ) -> Option<&Arc<Mutex<dyn crate::modules::AIUpdateInterface>>> {
        self.runtime_ai.as_ref()
    }

    pub fn set_runtime_ai(
        &mut self,
        runtime_ai: Arc<Mutex<dyn crate::modules::AIUpdateInterface>>,
    ) {
        self.runtime_ai = Some(runtime_ai);
    }
}

impl Module for AIUpdateInterfaceModule {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.next_call_frame_and_phase >> 2)
    }

    fn record_scheduled_wake(
        &mut self,
        frame: u32,
        phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
    ) {
        self.next_call_frame_and_phase = (frame.min(0x3fff_ffff) << 2) | phase as u32;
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
