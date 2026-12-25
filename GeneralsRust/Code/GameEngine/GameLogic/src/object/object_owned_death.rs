//! Original onDie latch and actual installed callback admission, without owner discovery.
use super::*;
use crate::object::die::DieModuleWrapper;

impl Object {
    /// Shared original authored visitation, including containment's DIE callback
    /// even when a Rust template supplies only its CONTAIN interface bit.
    pub(crate) fn death_callback_entries(&self) -> Vec<BehaviorModuleHandle> {
        self.behavior_modules()
            .into_iter()
            .filter(|entry| {
                entry.interface_mask().0 & ModuleInterfaceType::DIE.0 != 0
                    || entry.with_module(|module| {
                        crate::contain_module_overrides::contain_handle_for_module(module).is_some()
                    })
            })
            .collect()
    }

}
