//! DamDie - Special death behavior for dam structures
//!
//! Original C++ location: GameLogic/Module/DamDie.h/.cpp
//! Original C++ Author: Colin Day, April 2002
//! Rust conversion: 2025

use super::{DieModule, DieModuleInterface};
use crate::common::{DisabledType, KindOf};
use crate::damage::DamageInfo;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::system::game_logic::get_game_logic;
use std::sync::{Arc, RwLock};

/// Wave 452: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub use generals_sim::object::die_module_data::DamDieModuleData;

impl crate::common::types::ModuleData for DamDieModuleData {}

/// DamDie - Handles destruction of dam structures
///
/// This specialized die module handles the destruction of dam structures.
/// When a dam is destroyed, it:
/// - Releases water (flooding effects)
/// - Triggers water flow physics
/// - Updates water level in affected areas
/// - May spawn water debris/effects
///
/// This is used specifically for the GLA Three Gorges Dam and similar
/// water-controlling structures in the game.
/// (Matches C++ DamDie)
#[derive(Debug)]
pub struct DamDie {
    base: DieModule<DamDieModuleData>,
}

impl DamDie {
    /// Create a new DamDie module
    pub fn new(object: Arc<RwLock<Object>>, module_data: super::ModuleDataHandle) -> Self {
        Self {
            base: DieModule::new(object, module_data),
        }
    }

    /// Get module name
    pub fn get_module_name() -> &'static str {
        "DamDie"
    }

    /// Enable wave guide objects once the dam is destroyed.
    fn enable_waveguides(&self) {
        // Wave 452: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Ok(game_logic) = get_game_logic().lock() else {
            return;
        };

        for &object_id in game_logic.get_all_object_ids() {
            let _ = OBJECT_REGISTRY.with_object_mut(object_id, |obj_guard| {
                if obj_guard.is_kind_of(KindOf::WaveGuide) {
                    obj_guard.clear_disabled(DisabledType::DisabledDefault);
                }
            });
        }
    }
}

impl DieModuleInterface for DamDie {
    /// Called when the dam dies - releases water and triggers flooding
    /// (Matches C++ DamDie::onDie)
    fn on_die(&mut self, object: &mut Object, damage_info: &DamageInfo) {
        // Check if this die module should activate
        if !self.is_die_applicable(
            object,
            damage_info,
            &self.base.module_data.read().base.die_mux_data,
        ) {
            return;
        }

        self.enable_waveguides();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::types::ModuleData;

    #[test]
    fn test_dam_die_module_data_default() {
        let data = DamDieModuleData::default();
        assert_eq!(data.get_module_type(), "DamDieModuleData");
    }

    #[test]
    fn test_dam_die_module_name() {
        assert_eq!(DamDie::get_module_name(), "DamDie");
    }
}
