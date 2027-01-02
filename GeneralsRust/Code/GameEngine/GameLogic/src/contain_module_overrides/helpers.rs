//! Shared factory helpers/wrappers for module-override registration.
//! Split from `contain_module_overrides.rs`. Observable factory behavior is unchanged.

use super::*;

#[derive(Debug)]
pub(crate) struct ActiveBehaviorModule<T: BehaviorModuleInterface + 'static> {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
    behavior: T,
}

impl<T: BehaviorModuleInterface + 'static> ActiveBehaviorModule<T> {

    pub(crate) fn behavior(&self) -> &T {
        &self.behavior
    }

    pub(crate) fn behavior_mut(&mut self) -> &mut T {
        &mut self.behavior
    }
}

impl<T: BehaviorModuleInterface + 'static> Module for ActiveBehaviorModule<T> {
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_deletion_lifetime_interface(&mut self) -> Option<&mut dyn DeletionLifetimeInterface> {
        self.behavior.get_deletion_lifetime_interface()
    }

    /// Sleepy-update dispatch delegates to the inner behavior's explicit
    /// opt-in, so only the wrapper instantiations that the previous type-test
    /// table listed take part (C++: only classes deriving `UpdateModule`
    /// answer the `DynamicInterfaceCast(UPDATE)` query).
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        self.behavior.get_sleepy_update_interface()
    }

    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        // Preserve the inner class's explicit opt-in for phase and disabled
        // metadata, just as the update dispatcher does. Physics is phase 1.
        self.behavior.get_sleepy_update_interface()
    }

    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        self.behavior.behavior_initial_wake_frame()
    }

    fn record_scheduled_wake(
        &mut self,
        frame: u32,
        phase: game_engine::common::thing::update_module::SleepyUpdatePhase,
    ) {
        if let Some(update) = self.behavior.get_sleepy_update_interface() {
            update.record_scheduled_wake(frame, phase);
        }
    }
}



