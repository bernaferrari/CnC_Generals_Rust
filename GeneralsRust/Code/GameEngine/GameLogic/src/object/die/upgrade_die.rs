//! UpgradeDie - Removes upgrade from producer on death
//!
//! Original C++ location: GameLogic/Module/UpgradeDie.h/.cpp
//! Original C++ Author: Kris Morness, August 2002
//! Rust conversion: 2025

use super::{DieModule, DieModuleInterface};
use crate::damage::DamageInfo;
use crate::helpers::TheGameLogic;
use crate::object::INVALID_ID;
use crate::object::Object;
use crate::upgrade::center::with_upgrade_center;
use std::sync::{Arc, RwLock};

pub use generals_sim::object::die_module_data::UpgradeDieModuleData;

/// UpgradeDie - Frees producer's upgrade on death
///
/// This module removes an upgrade from the producer (typically a building)
/// when the object dies. This is used for units that were created via an
/// upgrade, so that when the unit is destroyed, the upgrade slot becomes
/// available again.
///
/// For example:
/// - A general's power created by an upgrade
/// - A special unit that occupies an upgrade slot
/// - Hero units tied to building upgrades
///
/// (Matches C++ UpgradeDie)
#[derive(Debug)]
pub struct UpgradeDie {
    base: DieModule<UpgradeDieModuleData>,
}

impl UpgradeDie {
    /// Create a new UpgradeDie module
    pub fn new(object: Arc<RwLock<Object>>, module_data: super::ModuleDataHandle) -> Self {
        Self {
            base: DieModule::new(object, module_data),
        }
    }

    /// Get module name
    pub fn get_module_name() -> &'static str {
        "UpgradeDie"
    }

    /// Remove the upgrade from the producer
    fn remove_upgrade(&self, object: &Object) {
        let module_data = self.base.module_data.read();
        let upgrade_name = &module_data.upgrade_name;

        if upgrade_name.is_empty() {
            return;
        }

        let producer_id = object.get_producer_id();
        if producer_id == INVALID_ID {
            return;
        }

        let Some(producer) = TheGameLogic::find_object_by_id(producer_id) else {
            return;
        };

        let upgrade = with_upgrade_center(|center| center.find_upgrade(upgrade_name.as_str()));
        let Some(upgrade) = upgrade else {
            return;
        };

        let Ok(mut producer_guard) = producer.write() else {
            return;
        };
        if producer_guard.has_upgrade(&upgrade) {
            producer_guard.remove_upgrade(&upgrade);
        } else {
            debug_assert!(
                false,
                "Object {} died and tried to free upgrade '{}' in producer {}, but producer lacks it.",
                object.get_template().get_name().as_str(),
                upgrade_name,
                producer_guard.get_template().get_name().as_str()
            );
        }
    }
}

impl DieModuleInterface for UpgradeDie {
    /// Called when the object dies - removes the upgrade
    /// (Matches C++ UpgradeDie::onDie)
    fn on_die(&mut self, object: &mut Object, damage_info: &DamageInfo) {
        // Check if this die module should activate
        if !self.is_die_applicable(
            object,
            damage_info,
            &self.base.module_data.read().base.die_mux_data,
        ) {
            return;
        }

        // Remove the upgrade from the producer
        self.remove_upgrade(object);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::AsciiString;
    use generals_sim::object::die_module_data::UPGRADE_DIE_FIELDS;

    #[test]
    fn test_upgrade_die_module_data_default() {
        let data = UpgradeDieModuleData::default();
        assert!(data.upgrade_name.is_empty());
    }

    #[test]
    fn test_upgrade_die_module_name() {
        assert_eq!(UpgradeDie::get_module_name(), "UpgradeDie");
    }

    #[test]
    fn test_upgrade_die_with_upgrade_name() {
        let mut data = UpgradeDieModuleData::default();
        data.upgrade_name = AsciiString::from("Upgrade_HeroUnit");
        assert_eq!(data.upgrade_name.as_str(), "Upgrade_HeroUnit");
    }

    #[test]
    fn upgrade_die_parses_die_mux_keys() {
        // C++ UpgradeDie.h:30 DieModuleData::buildFieldParse(p)
        assert!(UPGRADE_DIE_FIELDS.iter().any(|f| f.token == "DeathTypes"));
        assert!(
            UPGRADE_DIE_FIELDS
                .iter()
                .any(|f| f.token == "VeterancyLevels")
        );
        assert!(UPGRADE_DIE_FIELDS.iter().any(|f| f.token == "ExemptStatus"));
        assert!(
            UPGRADE_DIE_FIELDS
                .iter()
                .any(|f| f.token == "RequiredStatus")
        );
        assert!(
            UPGRADE_DIE_FIELDS
                .iter()
                .any(|f| f.token == "UpgradeToRemove")
        );
    }
}
