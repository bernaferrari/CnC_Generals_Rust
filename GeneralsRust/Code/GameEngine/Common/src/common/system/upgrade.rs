// FILE: upgrade.rs ////////////////////////////////////////////////////////////
// Game upgrade system
// C++ Reference: /GeneralsMD/Code/GameEngine/Source/Common/System/Upgrade.cpp
// C++ Header:   /GeneralsMD/Code/GameEngine/Include/Common/Upgrade.h
///////////////////////////////////////////////////////////////////////////////

use std::collections::HashMap;

pub mod center;
pub mod mask;
mod module_data;
mod mux;
pub mod template;

pub use center::{
    UpgradeCenter, get_upgrade_center, initialize_upgrade_center, install_upgrade_center,
    process_lifetime_upgrade_center, uninstall_upgrade_center_if_current, upgrade_mask_for_name,
    with_upgrade_center,
};
pub use mask::{UPGRADE_MAX_COUNT, UpgradeMask};
pub use module_data::{
    ActiveShroudUpgradeModuleData, ArmorUpgradeModuleData, CommandSetUpgradeModuleData,
    CostModifierUpgradeModuleData, ExperienceScalarUpgradeModuleData,
    GrantScienceUpgradeModuleData, MaxHealthChangeType, MaxHealthUpgradeModuleData,
    ModelConditionUpgradeModuleData, ObjectCreationUpgradeDefinition,
    PassengersFireUpgradeModuleData, PowerPlantUpgradeModuleData, RadarUpgradeModuleData,
    ReplaceObjectUpgradeModuleData, StatusBitsUpgradeModuleData, StealthUpgradeModuleData,
    SubObjectsUpgradeModuleData, WeaponBonusUpgradeModuleData, WeaponSetUpgradeModuleData,
};
pub use mux::{UpgradeMuxData, UpgradeMuxDefinition};
pub use template::{UpgradeTemplate, UpgradeType};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub struct Upgrade {
    pub id: String,
    pub name: String,
    pub description: String,
    pub cost: u32,
    pub prerequisites: Vec<String>,
    pub unlocks: Vec<String>,
}

pub struct UpgradeSystem {
    upgrades: HashMap<String, Upgrade>,
    purchased_upgrades: Vec<String>,
}

impl UpgradeSystem {
    pub fn new() -> Self {
        Self {
            upgrades: HashMap::new(),
            purchased_upgrades: Vec::new(),
        }
    }

    pub fn register_upgrade(&mut self, upgrade: Upgrade) {
        self.upgrades.insert(upgrade.id.clone(), upgrade);
    }

    pub fn can_purchase(&self, upgrade_id: &str) -> bool {
        if let Some(upgrade) = self.upgrades.get(upgrade_id) {
            upgrade
                .prerequisites
                .iter()
                .all(|prereq| self.purchased_upgrades.contains(prereq))
        } else {
            false
        }
    }

    pub fn purchase_upgrade(&mut self, upgrade_id: &str) -> bool {
        if self.can_purchase(upgrade_id)
            && !self.purchased_upgrades.contains(&upgrade_id.to_string())
        {
            self.purchased_upgrades.push(upgrade_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn has_upgrade(&self, upgrade_id: &str) -> bool {
        self.purchased_upgrades.contains(&upgrade_id.to_string())
    }
}

impl Default for UpgradeSystem {
    fn default() -> Self {
        Self::new()
    }
}

// =====================================================================
// C++ Upgrade class - matches C++ Upgrade from Upgrade.h/Upgrade.cpp
// This is the per-object upgrade instance with status tracking,
// separate from the UpgradeSystem shop above.
// C++ Reference: Upgrade.h lines 83-120, Upgrade.cpp lines 53-82
// =====================================================================

/// Upgrade status type - matches C++ UpgradeStatusType (Upgrade.h lines 25-30)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum UpgradeStatusType {
    Invalid = 0,
    InProduction = 1,
    Complete = 2,
}

impl Default for UpgradeStatusType {
    fn default() -> Self {
        UpgradeStatusType::Invalid
    }
}

/// C++ Upgrade class - per-object upgrade instance
/// C++ Reference: Upgrade.h lines 83-120
/// Mirrors m_template (UpgradeTemplate*), m_status (UpgradeStatusType)
#[derive(Debug, Clone)]
pub struct CppUpgrade {
    pub template_name: String,
    pub status: UpgradeStatusType,
}

impl CppUpgrade {
    pub fn new(template_name: String) -> Self {
        CppUpgrade {
            template_name,
            status: UpgradeStatusType::Invalid,
        }
    }

    pub fn is_complete(&self) -> bool {
        self.status == UpgradeStatusType::Complete
    }

    pub fn is_in_production(&self) -> bool {
        self.status == UpgradeStatusType::InProduction
    }
}

impl Default for CppUpgrade {
    fn default() -> Self {
        CppUpgrade {
            template_name: String::new(),
            status: UpgradeStatusType::Invalid,
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Snapshotable implementation for CppUpgrade
// C++ Reference: Upgrade.cpp lines 53-82
// ------------------------------------------------------------------------------------------------

