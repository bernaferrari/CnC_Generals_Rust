//! Split-out inherent `special powers and command buttons` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::*;

impl Object {
    /// Pause or unpause all special power countdowns for this object.
    /// C++ Reference: Object.cpp lines 2389-2399
    ///
    /// When `pausing` is true, increments the pause count for all special powers.
    /// When `pausing` is false, decrements the pause count (unpausing).
    pub(super) fn pause_all_special_powers(&self, pausing: bool) {
        for entry in &self.installed.entries {
            entry.with_module(|module| {
                if let Some(sp) = Self::get_special_power_from_module(module) {
                    sp.pause_countdown(pausing);
                }
            });
        }

        for behavior in &self.installed.behaviors {
            let mut behavior = behavior.clone();
            if let Ok(mut guard) = behavior.access()
                && let Some(sp) = guard.get_special_power_module_interface() {
                    sp.pause_countdown(pausing);
                }
        }
    }

    pub(super) fn get_special_power_from_module(
        module: &mut dyn Module,
    ) -> Option<&mut dyn SpecialPowerModuleInterface> {
        crate::object::special_power_interface_cast::module_special_power_interface(module)
    }

    /// Check if a special power is marked as available on this object.
    pub(crate) fn has_special_power(&self, power_type: SpecialPowerType) -> bool {
        self.special_power_bits.test_power(power_type)
    }

    pub(super) fn module_special_power_interface(
        module: &mut dyn Module,
    ) -> Option<&mut dyn SpecialPowerModuleInterface> {
        crate::object::special_power_interface_cast::module_special_power_interface(module)
    }

    pub(crate) fn with_special_power_module_interface_by_name<F, R>(
        &self,
        template_name: &str,
        mut func: F,
    ) -> Option<R>
    where
        F: FnMut(&dyn SpecialPowerModuleInterface) -> R,
    {
        for behavior_arc in &self.installed.behaviors {
            let mut behavior_arc = behavior_arc.clone();
            let Ok(behavior_lock) = behavior_arc.access() else {
                continue;
            };
            if let Some(sp_module) = behavior_lock.get_special_power_module_interface_const()
                && sp_module.get_power_name() == template_name {
                    return Some(func(sp_module));
                }
        }

        for module_handle in self.modules_with_interface(ModuleInterfaceType::SPECIAL_POWER) {
            let mut result = None;
            module_handle.with_module(|module| {
                if let Some(sp_module) = Self::module_special_power_interface(module)
                    && sp_module.get_power_name() == template_name {
                        result = Some(func(sp_module));
                    }
            });
            if result.is_some() {
                return result;
            }
        }

        None
    }

    // ========================================================================
    // SPECIAL POWER DISPATCH (3 methods)
    // C++ Reference: Object.cpp doSpecialPower, doSpecialPowerAtObject, doSpecialPowerAtLocation
    // ========================================================================

    // ========================================================================
    // SPECIAL POWER LOOKUP (5 methods)
    // C++ Reference: Object.cpp findSpecialPowerModuleInterface, etc.
    // ========================================================================

    fn find_power_matching(
        &self,
        matches: impl Fn(&SpecialPowerTemplate) -> bool,
    ) -> Option<BehaviorInterfaceHandle> {
        self.find_behavior_interface(|behavior| {
            behavior.get_special_power_module_interface()
                .and_then(|power| power.get_special_power_template())
                .is_some_and(|template| template.downcast_ref::<SpecialPowerTemplate>().is_some_and(&matches))
        })
    }

    pub(crate) fn find_special_power_module_interface(
        &self,
        special_power_type: SpecialPowerType,
    ) -> Option<BehaviorInterfaceHandle> {
        self.find_power_matching(|template| {
            special_power_type == SpecialPowerType::Invalid
                || template.get_special_power_type() == special_power_type
        })
    }

    pub(crate) fn has_any_special_power(&self) -> bool {
        !self.special_power_bits.is_empty()
    }
}
