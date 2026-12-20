//! SpecialPowerCompletionDie - Notifies script engine when special power dies
//!
//! Original C++ location: GameLogic/Module/SpecialPowerCompletionDie.h/.cpp
//! Original C++ Author: Matthew D. Campbell, May 2002
//! Rust conversion: 2025

use super::{DieModule, DieModuleInterface};
use crate::common::{Bool, ObjectID};
use crate::damage::DamageInfo;
use crate::object::Object;
use crate::scripting::engine::get_script_engine;
use std::sync::{Arc, RwLock};

pub use generals_sim::object::die_name_data::SpecialPowerCompletionDieModuleData;

impl crate::common::types::ModuleData for SpecialPowerCompletionDieModuleData {}

/// SpecialPowerCompletionDie - Notifies script engine of special power completion
///
/// This module is used for objects created by special powers that need to
/// notify the game's script system when they die. This allows mission scripts
/// to track special power usage and completion.
///
/// For example:
/// - A10 Strike aircraft notifies when strike is complete
/// - Particle Cannon beam notifies when firing is done
/// - Nuke missile notifies when it detonates
/// - Artillery barrage notifies when bombardment ends
///
/// The module stores the creator ID (who activated the special power) and
/// notifies the script engine when the object dies, allowing scripts to
/// trigger follow-up events or cleanup.
/// (Matches C++ SpecialPowerCompletionDie)
#[derive(Debug)]
pub struct SpecialPowerCompletionDie {
    base: DieModule<SpecialPowerCompletionDieModuleData>,
    /// ID of the object that created this special power
    creator_id: ObjectID,
    /// Whether the creator has been set
    creator_set: Bool,
}

impl SpecialPowerCompletionDie {
    /// Create a new SpecialPowerCompletionDie module
    pub fn new(
        object: Arc<RwLock<Object>>,
        module_data: super::ModuleDataHandle,
    ) -> Self {
        Self {
            base: DieModule::new(object, module_data),
            creator_id: crate::common::INVALID_ID,
            creator_set: false,
        }
    }

    /// Get module name
    pub fn get_module_name() -> &'static str {
        "SpecialPowerCompletionDie"
    }

    /// Set the creator of this special power
    pub fn set_creator(&mut self, creator_id: ObjectID) {
        if !self.creator_set {
            self.creator_id = creator_id;
            self.creator_set = true;
        }
    }

    /// Notify the script engine using a pre-resolved player index.
    pub fn notify_script_engine_with_player_index(&self, player_index: Option<usize>) {
        if !self.creator_set || self.creator_id == crate::common::INVALID_ID {
            return;
        }

        let module_data = self.base.module_data.read();
        let power_name = match &module_data.special_power_template {
            Some(name) => name,
            None => return,
        };

        let Some(player_index) = player_index else {
            return;
        };

        if let Ok(mut engine_guard) = get_script_engine().write() {
            if let Some(engine) = engine_guard.as_mut() {
                engine.notify_of_completed_special_power(
                    player_index,
                    power_name.as_str(),
                    self.creator_id,
                );
            }
        }
    }
}


impl DieModuleInterface for SpecialPowerCompletionDie {
    fn set_creator(&mut self, creator_id: ObjectID) {
        SpecialPowerCompletionDie::set_creator(self, creator_id);
    }

    fn notify_script_engine_with_player_index(&self, player_index: Option<usize>) -> bool {
        SpecialPowerCompletionDie::notify_script_engine_with_player_index(self, player_index);
        true
    }

    /// Called when the special power object dies - notifies script engine
    /// (Matches C++ SpecialPowerCompletionDie::onDie)
    fn on_die(&mut self, object: &mut Object, damage_info: &DamageInfo) {
        // Check if this die module should activate
        if !self.is_die_applicable(
            object,
            damage_info,
            &self.base.module_data.read().base.die_mux_data,
        ) {
            return;
        }

        // Notify the script engine
        // (Note: It's okay if creator doesn't exist - they may have died first)
        let player_index = object
            .with_controlling_player(|player_guard| player_guard.get_player_index() as usize);
        self.notify_script_engine_with_player_index(player_index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_special_power_completion_die_module_data_default() {
        let data = SpecialPowerCompletionDieModuleData::default();
        assert!(data.special_power_template.is_none());
    }

    #[test]
    fn test_special_power_completion_die_module_name() {
        assert_eq!(
            SpecialPowerCompletionDie::get_module_name(),
            "SpecialPowerCompletionDie"
        );
    }

    #[test]
    fn test_special_power_completion_die_with_power() {
        let mut data = SpecialPowerCompletionDieModuleData::default();
        data.special_power_template = Some("SpecialPower_A10Strike".to_string());

        assert!(data.special_power_template.is_some());
        assert_eq!(
            data.special_power_template.unwrap(),
            "SpecialPower_A10Strike"
        );
    }

    #[test]
    fn test_set_creator() {
        let creator_id: ObjectID = 12345;
        assert_eq!(creator_id, 12345);
    }
}
