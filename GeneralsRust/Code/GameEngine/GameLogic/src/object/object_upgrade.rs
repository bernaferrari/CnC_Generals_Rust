//! Split-out inherent `upgrades, production, construction` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::*;

impl Object {
    /// Friend access to a typed module by NameKeyType.
    /// Mirrors C++ `Object::findModule(key)` followed by a static_cast to the
    /// requested type. Searches behaviors first (matching C++ order), then the
    /// module entries list.
    ///
    /// Uses a closure because the underlying module is behind a `Mutex<Box<dyn Module>>`
    /// and a direct reference cannot outlive the guard.
    ///
    /// # Type Parameters
    /// * `T` - The concrete module type to retrieve
    ///
    /// # Example
    /// ```ignore
    /// // C++: auto* topple = (ToppleUpdate*)findModule(key_ToppleUpdate);
    /// obj.with_friend_module::<ToppleUpdateModule, _, _>(key_ToppleUpdate, |t| {
    ///     t.apply_toppling_force(...);
    /// });
    /// ```
    pub(crate) fn with_friend_module<T: 'static, F, R>(&self, key: NameKeyType, func: F) -> Option<R>
    where
        F: FnOnce(&mut T) -> R,
    {
        let mut func = Some(func);

        for behavior_arc in &self.installed.behaviors {
            let mut behavior_arc = behavior_arc.clone();
            let Ok(mut guard) = behavior_arc.access() else {
                continue;
            };
            if guard.get_module_name_key() == key
                && let Some(f) = func.take() {
                    return (&mut *guard as &mut dyn std::any::Any)
                        .downcast_mut::<T>()
                        .map(f);
                }
        }

        for entry in &self.installed.entries {
            let result = entry.with_module(|module| {
                if module.get_module_name_key() == key
                    && let Some(f) = func.take() {
                        return (module as &mut dyn std::any::Any)
                            .downcast_mut::<T>()
                            .map(f);
                    }
                None
            });
            if result.is_some() {
                return result;
            }
        }

        None
    }

    /// Friend access to a typed module by name string.
    /// Convenience wrapper that resolves the NameKeyType internally.
    pub(crate) fn with_friend_module_by_name<T: 'static, F, R>(
        &self,
        module_name: &str,
        func: F,
    ) -> Option<R>
    where
        F: FnOnce(&mut T) -> R,
    {
        let key = crate::common::name_key_generate(module_name);
        self.with_friend_module(key, func)
    }

    pub(super) fn dispatch_disabled_behavior_callbacks(&mut self, becoming_disabled: bool) {
        for behavior in &mut self.installed.behaviors {
            if let Ok(mut guard) = behavior.access() {
                guard.on_disabled_edge(becoming_disabled);
            }
        }
    }

    pub(super) fn on_disabled_edge(&mut self, becoming_disabled: bool) {
        self.dispatch_disabled_behavior_callbacks(becoming_disabled);
        self.cancel_dozer_task_on_disabled_edge(becoming_disabled);

        let Some(player) = self.get_controlling_player() else {
            return;
        };

        let mut radar_disable_proof: Option<bool> = None;
        let mut power_bonus_applied = false;
        for entry in self.installed.upgrades() {
            entry.with_module(|module| {
                if let Some(radar) = module
                    .as_any()
                    .downcast_ref::<crate::object::upgrade::radar_upgrade::RadarUpgrade>()
                {
                    if radar.is_applied() {
                        radar_disable_proof = Some(radar.is_disable_proof());
                    }
                } else if let Some(power_plant) = module
                    .as_any()
                    .downcast_ref::<crate::object::upgrade::power_plant_upgrade::PowerPlantUpgrade>()
                    && power_plant.is_applied() {
                        power_bonus_applied = true;
                    }
            });
        }

        if let Some(disable_proof) = radar_disable_proof
            && let Ok(mut player_guard) = player.write() {
                if becoming_disabled {
                    player_guard.remove_radar(disable_proof);
                } else {
                    player_guard.add_radar(disable_proof);
                }
            }

        let mut power_to_adjust = self.get_template().get_energy_production();
        if power_to_adjust > 0 {
            let energy_bonus = self.get_template().get_energy_bonus();
            if energy_bonus != 0 {
                if power_bonus_applied {
                    power_to_adjust += energy_bonus;
                }
                for entry in &self.installed.entries {
                    let is_overcharge_active = entry.with_module(|module| {
                        module
                            .get_overcharge_behavior_interface()
                            .is_some_and(|overcharge| overcharge.is_overcharge_active())
                    });
                    if is_overcharge_active {
                        power_to_adjust += energy_bonus;
                        break;
                    }
                }
                for behavior in &mut self.installed.behaviors {
                    if let Ok(guard) = behavior.access()
                        && let Some(overcharge) = guard
                            .as_any()
                            .downcast_ref::<crate::object::behavior::overcharge_behavior::OverchargeBehavior>()
                        {
                            if overcharge.is_overcharge_active() {
                                power_to_adjust += energy_bonus;
                            }
                            break;
                        }
                }
            }
            if let Ok(mut player_guard) = player.write() {
                player_guard.adjust_power(power_to_adjust, !becoming_disabled);
            }
        }
    }

    // Upgrade management

    /// C++ `Object::getConstructionPercent()` — raw `Real`, unclamped.
    /// Completed buildings store `CONSTRUCTION_COMPLETE` (`-1`); selling can go to `-50`.
    pub(crate) fn get_construction_percent(&self) -> Real {
        self.construction.percent
    }

    /// True while construction percent is `>= 0`. Completed is `-1`; selling is negative.
    pub(crate) fn is_under_construction(&self) -> bool {
        self.construction.percent >= 0.0
    }
}
