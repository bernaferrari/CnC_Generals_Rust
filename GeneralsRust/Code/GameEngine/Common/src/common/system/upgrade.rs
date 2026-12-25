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

// ------------------------------------------------------------------------------------------------
// Snapshotable implementation for CppUpgrade
// C++ Reference: Upgrade.cpp lines 53-82
// ------------------------------------------------------------------------------------------------

