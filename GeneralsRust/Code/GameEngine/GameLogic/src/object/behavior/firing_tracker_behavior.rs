//! FiringTracker behavior module - Rust conversion of C++ FiringTracker (UpdateModule).

use std::any::Any;
use std::sync::Arc;

use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::rts::AsciiString;
use game_engine::common::thing::module::{Module, ModuleData};

use crate::common::{DisabledMaskType, INVALID_ID, NameKeyType, ObjectID};
use crate::helpers::FiringTracker;
use crate::modules::{
    BehaviorModuleInterface, SleepyUpdatePhase, UpdateModuleInterface, UpdateSleepTime,
};

#[derive(Debug, Clone, Default)]
pub struct FiringTrackerBehaviorModuleData {
    module_tag_name_key: NameKeyType,
}

crate::impl_legacy_module_data_with_key_field!(
    FiringTrackerBehaviorModuleData,
    module_tag_name_key
);


#[derive(Debug)]
pub struct FiringTrackerBehavior {
    tracker: FiringTracker,
    next_call_frame_and_phase: u32,
}

impl FiringTrackerBehavior {
    pub fn new(object_id: ObjectID) -> Self {
        Self {
            tracker: FiringTracker::new(object_id),
            next_call_frame_and_phase: (0x3fff_ffff << 2) | SleepyUpdatePhase::Final as u32,
        }
    }

    pub fn shot_fired_with_owner(
        &mut self,
        owner: &mut crate::object::Object,
        weapon: &crate::weapon::Weapon,
        victim_id: ObjectID,
    ) {
        self.tracker
            .shot_fired_with_owner(owner, weapon, victim_id);
    }

    pub fn shot_fired(&mut self, weapon: &crate::weapon::Weapon, victim_id: ObjectID) {
        self.tracker.shot_fired(weapon, victim_id);
    }

    pub(crate) fn shot_fired_at(
        &mut self,
        owner: &mut crate::object::Object,
        weapon: &crate::weapon::Weapon,
        victim_id: ObjectID,
        now: u32,
    ) -> u32 {
        self.tracker.shot_fired_at(owner, weapon, victim_id, now)
    }

    pub fn last_shot_frame(&self) -> u32 {
        self.tracker.get_last_shot_frame()
    }

    pub fn get_num_consecutive_shots_at_victim(&self, victim_id: ObjectID) -> i32 {
        self.tracker.get_num_consecutive_shots_at_victim(victim_id)
    }
}

impl UpdateModuleInterface for FiringTrackerBehavior {
    fn update_simple(&mut self) -> UpdateSleepTime {
        self.tracker.update()
    }

    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        DisabledMaskType::all()
    }

    fn get_update_phase(&self) -> SleepyUpdatePhase {
        SleepyUpdatePhase::Final
    }

    fn record_scheduled_wake(&mut self, frame: u32, phase: SleepyUpdatePhase) {
        self.next_call_frame_and_phase = (frame.min(0x3fff_ffff) << 2) | phase as u32;
    }
}

impl BehaviorModuleInterface for FiringTrackerBehavior {
    fn get_module_name(&self) -> &'static str {
        "FiringTracker"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn behavior_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.next_call_frame_and_phase >> 2)
    }
}


pub struct FiringTrackerBehaviorModule {
    behavior: FiringTrackerBehavior,
    module_name_key: NameKeyType,
    module_data: Arc<FiringTrackerBehaviorModuleData>,
}

impl FiringTrackerBehaviorModule {
    pub fn initial_wake_frame(&self) -> u32 {
        self.behavior.next_call_frame_and_phase >> 2
    }

    pub fn new(
        behavior: FiringTrackerBehavior,
        module_name: &AsciiString,
        module_data: Arc<FiringTrackerBehaviorModuleData>,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior(&self) -> &FiringTrackerBehavior {
        &self.behavior
    }

    pub fn behavior_mut(&mut self) -> &mut FiringTrackerBehavior {
        &mut self.behavior
    }
}


impl Module for FiringTrackerBehaviorModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
            game_engine::common::thing::module::ModuleDataRead::borrowed(self.module_data.as_ref())
        }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }

    /// Record the canonical scheduler deadline in the serialized base state.
    fn record_scheduled_wake(&mut self, frame: u32, phase: SleepyUpdatePhase) {
        self.behavior.record_scheduled_wake(frame, phase);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

}
