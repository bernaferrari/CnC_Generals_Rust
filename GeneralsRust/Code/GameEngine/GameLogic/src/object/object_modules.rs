//! Split-out inherent `module accessors and install helpers` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::object_impl_imports::*;
use super::*;

/// Adapt the value/ObjectID Common parking seam into the legacy GameLogic
/// parking query. The only template input consumed by the legacy interface is
/// the authored ProducedAtHelipad bit; defection is intentionally separate
/// GameLogic-owned control.
struct CommonParkingPlaceAdapter<'a> {
    behavior: &'a mut dyn game_engine::common::thing::module::ParkingPlaceBehavior,
}

impl crate::object::behavior::behavior_module::ParkingPlaceBehaviorInterface
    for CommonParkingPlaceAdapter<'_>
{


















}

impl ObjectHelpers {
}

impl InstalledStealth {
}

// Containers own their update through the containment interface and must
// never receive a second scheduler proxy, even when they also advertise UPDATE.

impl InstalledModules {
    /// Event-time queries use immutable metadata, preserving authored order
    /// without storing a second set of module lists on every object.
    pub(super) fn with_interface(
        &self,
        interface: ModuleInterfaceType,
    ) -> impl Iterator<Item = &Arc<ModuleEntry>> {
        self.entries
            .iter()
            .filter(move |entry| entry.supports(interface))
    }

    pub(super) fn upgrades(&self) -> impl Iterator<Item = &Arc<ModuleEntry>> {
        self.with_interface(ModuleInterfaceType::UPGRADE)
    }

    pub(super) fn release_after_callbacks(&mut self) {
        self.ai = None;
        self.physics = None;
        self.behaviors.clear();
        self.entries.clear();
        self.body = None;
        self.ready = false;
    }
}

impl Object {
    // Module access
    pub(crate) fn get_body_module(&self) -> Option<Arc<Mutex<dyn BodyModuleInterface>>> {
        self.installed.body.clone()
    }

    pub(crate) fn set_body_module(&mut self, body: Option<Arc<Mutex<dyn BodyModuleInterface>>>) {
        self.installed.body = body;
    }

    pub(crate) fn get_contain(&self) -> Option<Arc<Mutex<dyn ContainModuleInterface>>> {
        self.installed.contain.clone()
    }

    pub(crate) fn is_stealthed(&self) -> bool {
        self.test_status(ObjectStatusTypes::Stealthed)
    }

    pub(crate) fn get_ai_update_interface(&self) -> Option<Arc<Mutex<dyn AIUpdateInterface>>> {
        self.installed.ai.clone()
    }

    pub(crate) fn get_ai(&self) -> Option<Arc<Mutex<dyn AIUpdateInterface>>> {
        self.get_ai_update_interface()
    }

    /// Invoke a callback with the first dock update interface found.
    pub(crate) fn with_dock_update_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(&mut dyn DockUpdateInterface) -> R,
    {
        let mut func = func;
        for entry in &self.installed.entries {
            let result =
                entry.with_module(|module| module.get_dock_update_interface().map(&mut func));

            if result.is_some() {
                return result;
            }
        }
        None
    }

    /// Invoke a callback with the first railed transport dock update interface found.
    pub(crate) fn with_railed_transport_dock_update_interface<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(&mut dyn RailedTransportDockUpdateInterface) -> R,
    {
        let mut func = func;
        for entry in &self.installed.entries {
            let result = entry.with_module(|module| {
                module
                    .get_railed_transport_dock_update_interface()
                    .map(&mut func)
            });

            if result.is_some() {
                return result;
            }
        }
        None
    }

    /// First module entry matching the class name with the UPDATE interface
    /// (C++ Object.cpp:2847 first-match lookup; INTENSE_DEBUG only diagnoses
    /// duplicate classes).
    fn find_update_module_entry(&self, module_name: &str) -> Option<(usize, &Arc<ModuleEntry>)> {
        let name = AsciiString::from(module_name);
        self.installed
            .entries
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.name() == &name && entry.supports(ModuleInterfaceType::UPDATE))
    }

    /// Find an update module by name.
    /// Matches C++ Object::FindUpdateModule but routed through module entries.
    pub(crate) fn find_update_module(&self, module_name: &str) -> Option<BehaviorModuleHandle> {
        self.find_update_module_entry(module_name)
            .map(|(_, entry)| BehaviorModuleHandle::new(Arc::clone(entry)))
    }

    pub(crate) fn get_behavior_modules(&self) -> Vec<BehaviorInterfaceHandle> {
        self.installed.behaviors.clone()
    }

    pub(crate) fn get_physics(&self) -> Option<PhysicsInterfaceHandle> {
        self.installed.physics.clone()
    }

    /// Iterate over modules that advertise a given interface mask.
    #[must_use]
    pub(crate) fn modules_with_interface(
        &self,
        interface: ModuleInterfaceType,
    ) -> Vec<BehaviorModuleHandle> {
        self.installed
            .with_interface(interface)
            .map(|entry| BehaviorModuleHandle::new(Arc::clone(entry)))
            .collect()
    }

    /// Invoke a callback with the parking place behavior module if this object has one.
    /// C++ Reference: Object.cpp - Parking place behavior accessor
    pub(crate) fn with_parking_place_behavior<F, R>(&self, func: F) -> Option<R>
    where
        F: FnMut(
            &mut dyn crate::object::behavior::behavior_module::ParkingPlaceBehaviorInterface,
        ) -> R,
    {
        let mut func = func;
        for behavior in &self.installed.behaviors {
            let mut behavior = behavior.clone();
            if let Ok(mut guard) = behavior.access()
                && let Some(parking) = guard.get_parking_place_behavior_interface() {
                    return Some(func(parking));
                }
        }

        for entry in &self.installed.entries {
            let result = entry.with_module(|module| {
                module.get_parking_place_behavior().map(|behavior| {
                    let mut adapter = CommonParkingPlaceAdapter { behavior };
                    func(&mut adapter)
                })
            });
            if result.is_some() {
                return result;
            }
        }

        None
    }

    // ========================================================================
    // MODULE INTERFACE ACCESSORS (5 methods)
    // C++ Reference: Object.cpp getProjectileUpdateInterface, etc.
    // ========================================================================

    pub(super) fn find_behavior_interface(
        &self,
        mut matches: impl FnMut(&mut dyn BehaviorModuleInterface) -> bool,
    ) -> Option<BehaviorInterfaceHandle> {
        self.installed.behaviors.iter().find_map(|behavior| {
            let mut handle = behavior.clone();
            let found = matches(&mut *handle.access().ok()?);
            found.then_some(handle)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ModuleInterfaceType as Interface, needs_update_registration};

    #[test]
    fn only_non_container_updates_get_scheduler_proxies() {
        let masks = [
            Interface::BODY | Interface::DIE,
            Interface::UPDATE | Interface::COLLIDE,
            Interface::CONTAIN | Interface::UPDATE,
            Interface::UPGRADE | Interface::UPDATE | Interface::DIE,
            Interface::CONTAIN,
        ];
        let scheduled: Vec<_> = masks
            .into_iter()
            .enumerate()
            .filter_map(|(index, mask)| needs_update_registration(mask).then_some(index))
            .collect();
        assert_eq!(scheduled, [1, 3]);
    }
}
