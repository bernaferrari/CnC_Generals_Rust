//! Split-out inherent `special powers and command buttons` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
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

    /// Set rally point on any compatible exit/production behavior.
    pub fn set_rally_point(&mut self, pos: &Coord3D) -> bool {
        let mut applied = false;
        for entry in &self.installed.entries {
            let applied_module = entry.with_module(|module| {
                module.get_production_rally_point_behavior().map(|kind| {
                    kind.set_production_rally_point(pos);
                })
            });

            if applied_module.is_some() {
                applied = true;
            }
        }

        for behavior in &mut self.installed.behaviors {
            let Ok(mut behavior_guard) = behavior.access() else {
                continue;
            };

            if let Some(kind) = behavior_guard.as_production_rally_kind() {
                kind.set_production_rally_point(pos);
                applied = true;
            }
        }

        if let Some(contain) = &self.installed.contain
            && let Ok(mut contain_guard) = contain.lock() {
                contain_guard.set_rally_point(*pos);
                applied = true;
            }

        applied
    }

    pub fn do_special_power_using_waypoints(
        &self,
        special_power_name: &str,
        waypoint: &crate::object::special_power_module::Waypoint,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) -> Result<(), String> {
        self.do_special_power_using_waypoints_forced(
            special_power_name,
            waypoint,
            command_options,
            false,
        )
    }

    pub fn do_special_power_using_waypoints_forced(
        &self,
        special_power_name: &str,
        waypoint: &crate::object::special_power_module::Waypoint,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
        forced: bool,
    ) -> Result<(), String> {
        if self.is_disabled() {
            return Ok(());
        }

        if !self.can_dispatch_special_power(special_power_name, forced) {
            return Ok(());
        }

        self.with_special_power_module_mut_by_name(special_power_name, |sp_module| {
            sp_module.do_special_power_using_waypoints(waypoint, command_options);
        });
        Ok(())
    }

    /// Check if a special power is marked as available on this object.
    pub fn has_special_power(&self, power_type: SpecialPowerType) -> bool {
        self.special_power_bits.test_power(power_type)
    }

    pub(super) fn module_special_power_interface(
        module: &mut dyn Module,
    ) -> Option<&mut dyn SpecialPowerModuleInterface> {
        crate::object::special_power_interface_cast::module_special_power_interface(module)
    }

    /// Return whether this object owns a special-power module capable of executing `template`.
    /// Matches the module-presence gate in C++ `Object::getSpecialPowerModule`.
    pub fn has_special_power_module_for_power(&self, template: &SpecialPowerTemplate) -> bool {
        for behavior_arc in &self.installed.behaviors {
            let mut behavior_arc = behavior_arc.clone();
            let Ok(behavior_lock) = behavior_arc.access() else {
                continue;
            };
            if behavior_lock
                .get_special_power_module_interface_const()
                .map(|sp_module| sp_module.is_module_for_power(template))
                .unwrap_or(false)
            {
                return true;
            }
        }

        for module_handle in self.modules_with_interface(ModuleInterfaceType::SPECIAL_POWER) {
            let mut matched = false;
            module_handle.with_module(|module| {
                if let Some(sp_module) = Self::module_special_power_interface(module) {
                    matched = sp_module.is_module_for_power(template);
                }
            });
            if matched {
                return true;
            }
        }

        false
    }

    pub fn with_special_power_module_mut_by_name<F, R>(
        &self,
        template_name: &str,
        func: F,
    ) -> Option<R>
    where
        F: FnOnce(&mut dyn SpecialPowerModuleInterface) -> R,
    {
        for behavior_arc in &self.installed.behaviors {
            let mut behavior_arc = behavior_arc.clone();
            let Ok(mut behavior_lock) = behavior_arc.access() else {
                continue;
            };
            if let Some(sp_module) = behavior_lock.get_special_power_module_interface()
                && sp_module.get_power_name() == template_name {
                    return Some(func(sp_module));
                }
        }

        let mut callback = Some(func);
        self.modules_with_interface(ModuleInterfaceType::SPECIAL_POWER)
            .into_iter()
            .find_map(|handle| {
                handle.with_module(|module| {
                    let power = Self::module_special_power_interface(module)?;
                    if power.get_power_name() != template_name {
                        return None;
                    }
                    Some(callback.take()?(power))
                })
            })
    }

    pub fn with_special_power_module_interface_by_name<F, R>(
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

    pub(super) fn can_dispatch_special_power(
        &self,
        special_power_template_name: &str,
        forced: bool,
    ) -> bool {
        if forced {
            return true;
        }

        let Some(store_arc) = crate::object::special_power_template::get_special_power_store()
        else {
            return false;
        };
        let store = store_arc.read();
        let Some(template) = store.find_special_power_template(special_power_template_name) else {
            return false;
        };

        store.can_use_special_power_for_object(self, template)
    }

    pub fn do_special_power(
        &self,
        special_power_template_name: &str,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
        forced: bool,
    ) {
        if self.is_disabled() {
            return;
        }

        if !self.can_dispatch_special_power(special_power_template_name, forced) {
            return;
        }

        self.with_special_power_module_mut_by_name(special_power_template_name, |sp_module| {
            sp_module.do_special_power(command_options);
        });
    }

    pub fn do_special_power_at_object(
        &self,
        special_power_template_name: &str,
        target_obj_id: ObjectID,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
        forced: bool,
    ) {
        if self.is_disabled() {
            return;
        }

        if !self.can_dispatch_special_power(special_power_template_name, forced) {
            return;
        }

        self.with_special_power_module_mut_by_name(special_power_template_name, |sp_module| {
            sp_module.do_special_power_at_object(target_obj_id, command_options);
        });
    }

    pub fn do_special_power_at_location(
        &self,
        special_power_template_name: &str,
        location: &Coord3D,
        angle: f32,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
        forced: bool,
    ) {
        if self.is_disabled() {
            return;
        }

        if !self.can_dispatch_special_power(special_power_template_name, forced) {
            return;
        }

        self.with_special_power_module_mut_by_name(special_power_template_name, |sp_module| {
            sp_module.do_special_power_at_location(location, angle, command_options);
        });
    }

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

    pub fn find_special_power_module_interface(
        &self,
        special_power_type: SpecialPowerType,
    ) -> Option<BehaviorInterfaceHandle> {
        self.find_power_matching(|template| {
            special_power_type == SpecialPowerType::Invalid
                || template.get_special_power_type() == special_power_type
        })
    }

    pub fn find_any_shortcut_special_power_module_interface(
        &self,
    ) -> Option<BehaviorInterfaceHandle> {
        self.find_power_matching(SpecialPowerTemplate::is_shortcut_power)
    }

    pub fn has_any_special_power(&self) -> bool {
        !self.special_power_bits.is_empty()
    }
}
