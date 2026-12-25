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
        for entry in &self.modules {
            entry.with_module(|module| {
                if let Some(sp) = Self::get_special_power_from_module(module) {
                    sp.pause_countdown(pausing);
                }
            });
        }

        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            if let Ok(mut guard) = behavior.access() {
                if let Some(sp) = guard.get_special_power_module_interface() {
                    sp.pause_countdown(pausing);
                }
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
        for entry in &self.modules {
            let applied_module = entry.with_module(|module| {
                module.get_production_rally_point_behavior().map(|kind| {
                    kind.set_production_rally_point(pos);
                })
            });

            if applied_module.is_some() {
                applied = true;
            }
        }

        for behavior in &mut self.behaviors {
            let Ok(mut behavior_guard) = behavior.access() else {
                continue;
            };

            if let Some(kind) = behavior_guard.as_production_rally_kind() {
                kind.set_production_rally_point(pos);
                applied = true;
            }
        }

        if let Some(contain) = &self.contain {
            if let Ok(mut contain_guard) = contain.lock() {
                contain_guard.set_rally_point(*pos);
                applied = true;
            }
        }

        applied
    }

    pub(crate) fn forward_command_to_flight_deck(&self, params: &crate::ai::AiCommandParams) {
        for entry in &self.modules {
            if !entry.has_flight_deck { continue; }
            let forwarded = entry.with_module(|module| {
                module.get_flight_deck_command_behavior().map(|flight| {
                    flight.ai_do_command(
                        params.cmd,
                        Some(params.pos),
                        params.obj.map(|id| id as ObjectID),
                        params.cmd_source,
                    );
                })
            });
            if forwarded.is_some() {
                return;
            }
        }

        for behavior_arc in &self.behaviors {
            if !behavior_arc.may_have_flight_deck() { continue; }
            let mut behavior_arc = behavior_arc.clone();
            let Ok(mut behavior_guard) = behavior_arc.access() else {
                continue;
            };
            if let Some(flight) = behavior_guard
                .as_production_rally_kind()
                .and_then(|rally| rally.as_flight_deck_behavior())
            {
                flight.ai_do_command(
                    params.cmd,
                    Some(params.pos),
                    params.obj.map(|id| id as ObjectID),
                    params.cmd_source,
                );
            }
        }
    }

    /// Execute a command button ability with no target.
    pub fn do_command_button(
        &mut self,
        button_name: &str,
        source: CommandSource,
    ) -> Result<(), String> {
        use crate::ai::{AiCommandParams, AiCommandType};
        use crate::commands::command::CommandType;
        use crate::modules::AIUpdateInterfaceExt;
        use crate::object::special_power_module::SpecialPowerCommandOptions;
        use crate::object::update::special_power_update::SpecialPowerCommandOption;

        if self.is_disabled() {
            return Ok(());
        }

        let Some(control_bar) = crate::control_bar::control_bar_bridge_for(self) else {
            return Ok(());
        };

        let Some(command_button) = control_bar.find_command_button_by_name(button_name) else {
            return Ok(());
        };

        let ai = self.get_ai_update_interface();
        match command_button.get_command_type() {
            CommandType::SpecialPower => {
                if let Some(template) = command_button.get_special_power_template() {
                    let mut options = SpecialPowerCommandOptions::from_bits_truncate(
                        command_button.get_options_bits(),
                    );
                    options.insert(SpecialPowerCommandOption::COMMAND_FIRED_BY_SCRIPT);
                    self.command_button_special_power_no_target(
                        template.get_name(),
                        options,
                        source,
                    );
                    return Ok(());
                }
            }
            CommandType::DoStop => {
                if let Some(ai) = ai {
                    ai.ai_idle(source);
                    return Ok(());
                }
            }
            CommandType::SwitchWeapons => {
                self.lock_switch_weapon_from_command(command_button);
                return Ok(());
            }
            CommandType::FireWeapon => {
                if let Some(ai) = ai {
                    let options = SpecialPowerCommandOptions::from_bits_truncate(
                        command_button.get_options_bits(),
                    );
                    let needs_target = options.intersects(
                        SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                            | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                            | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT
                            | SpecialPowerCommandOption::NEED_TARGET_PRISONER
                            | SpecialPowerCommandOption::NEED_TARGET_POS,
                    );
                    if needs_target {
                        return Ok(());
                    }
                    self.lock_fire_weapon_from_command(command_button);
                    if let Ok(mut guard) = ai.try_lock() {
                        let mut params =
                            AiCommandParams::new(AiCommandType::AttackPosition, source);
                        params.int_value = command_button.get_max_shots_to_fire();
                        self.forward_command_to_flight_deck(&params);
                        let _ = guard.execute_command(&params);
                        return Ok(());
                    }
                }
            }
            CommandType::QueueUpgrade => {
                if let Some(upgrade) = command_button.get_upgrade_template() {
                    if upgrade.get_upgrade_type() == crate::upgrade::UpgradeType::Object {
                        if self.has_upgrade(upgrade) || !self.affected_by_upgrade(upgrade) {
                            return Ok(());
                        }
                    }

                    if self.queue_upgrade_via_production(upgrade) {
                        return Ok(());
                    }
                }
            }
            CommandType::QueueUnitCreate | CommandType::DozerConstruct => {
                if let Some(template) = command_button.get_thing_template() {
                    if self.command_button_dozer_construct_no_target(template) {
                        return Ok(());
                    }
                }
            }
            CommandType::InternetHack => {
                if let Some(ai) = ai {
                    if let Ok(mut guard) = ai.try_lock() {
                        let params = AiCommandParams::new(AiCommandType::HackInternet, source);
                        self.forward_command_to_flight_deck(&params);
                        let _ = guard.execute_command(&params);
                        return Ok(());
                    }
                }
            }
            CommandType::Sell => {
                if let Some(mut assistant) =
                    game_engine::common::system::build_assistant::get_build_assistant()
                {
                    let object = game_engine::common::system::build_assistant::Object {
                        id: self.get_id(),
                        position: game_engine::common::system::build_assistant::Coord3D {
                            x: self.get_position().x,
                            y: self.get_position().y,
                            z: self.get_position().z,
                        },
                        orientation: self.get_orientation(),
                        command_set: None,
                    };
                    assistant.sell_object(&object, crate::helpers::TheGameLogic::get_frame());
                    return Ok(());
                }
            }
            _ => {}
        }

        Ok(())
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
        for behavior_arc in &self.behaviors {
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
        let mut func = Some(func);

        for behavior_arc in &self.behaviors {
            let mut behavior_arc = behavior_arc.clone();
            let Ok(mut behavior_lock) = behavior_arc.access() else {
                continue;
            };
            if let Some(sp_module) = behavior_lock.get_special_power_module_interface() {
                if sp_module.get_power_name() == template_name {
                    let func = func.take().expect("special power callback already used");
                    return Some(func(sp_module));
                }
            }
        }

        for module_handle in self.modules_with_interface(ModuleInterfaceType::SPECIAL_POWER) {
            let mut result = None;
            module_handle.with_module(|module| {
                if let Some(sp_module) = Self::module_special_power_interface(module) {
                    if sp_module.get_power_name() == template_name {
                        let func = func.take().expect("special power callback already used");
                        result = Some(func(sp_module));
                    }
                }
            });
            if result.is_some() {
                return result;
            }
        }

        None
    }

    pub fn with_special_power_module_interface_by_name<F, R>(
        &self,
        template_name: &str,
        mut func: F,
    ) -> Option<R>
    where
        F: FnMut(&dyn SpecialPowerModuleInterface) -> R,
    {
        for behavior_arc in &self.behaviors {
            let mut behavior_arc = behavior_arc.clone();
            let Ok(behavior_lock) = behavior_arc.access() else {
                continue;
            };
            if let Some(sp_module) = behavior_lock.get_special_power_module_interface_const() {
                if sp_module.get_power_name() == template_name {
                    return Some(func(sp_module));
                }
            }
        }

        for module_handle in self.modules_with_interface(ModuleInterfaceType::SPECIAL_POWER) {
            let mut result = None;
            module_handle.with_module(|module| {
                if let Some(sp_module) = Self::module_special_power_interface(module) {
                    if sp_module.get_power_name() == template_name {
                        result = Some(func(sp_module));
                    }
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

    pub fn find_special_power_module_interface(
        &self,
        special_power_type: SpecialPowerType,
    ) -> Option<BehaviorInterfaceHandle> {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if let Some(sp) = guard.get_special_power_module_interface() {
                if let Some(template_any) = sp.get_special_power_template() {
                    if let Some(template) = template_any.downcast_ref::<SpecialPowerTemplate>()
                    {
                        if template.get_special_power_type() == special_power_type
                            || special_power_type == SpecialPowerType::Invalid
                        {
                            drop(guard);
                            return Some(behavior);
                        }
                    }
                }
            }
        }
        None
    }

    pub fn find_any_shortcut_special_power_module_interface(
        &self,
    ) -> Option<BehaviorInterfaceHandle> {
        for behavior in &self.behaviors {
            let mut behavior = behavior.clone();
            let Ok(mut guard) = behavior.access() else {
                continue;
            };
            if let Some(sp) = guard.get_special_power_module_interface() {
                if let Some(template_any) = sp.get_special_power_template() {
                    if let Some(template) = template_any.downcast_ref::<SpecialPowerTemplate>()
                    {
                        if template.is_shortcut_power() {
                            drop(guard);
                            return Some(behavior);
                        }
                    }
                }
            }
        }
        None
    }

    pub fn has_any_special_power(&self) -> bool {
        !self.special_power_bits.is_empty()
    }
}
