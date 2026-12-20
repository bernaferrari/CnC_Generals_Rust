//! Upgrade System.

pub mod center;
pub mod effects;
pub mod instance;
pub mod mask;
pub mod modules;
pub mod player_upgrade_manager;
pub mod prerequisites;
pub mod production_integration;
pub mod template;

pub use center::{UpgradeCenter, UpgradeCenterPlayerExt};
pub use effects::{UpgradeEffect, UpgradeEffectRegistry, UpgradeEffectType};
pub use instance::{Upgrade, UpgradeStatus};
pub use mask::{UpgradeMask, upgrade_mask_for_name};
pub use modules::*;
pub use player_upgrade_manager::PlayerUpgradeManager;
pub use prerequisites::{
    Prerequisite, PrerequisiteChecker, PrerequisiteType, TechTree, UpgradePrerequisites,
};
pub use production_integration::{UpgradeProductionItem, UpgradeProductionQueue};
pub use template::{UpgradeTemplate, UpgradeTemplatePlayerExt, UpgradeType};

use crate::common::*;

pub use game_engine::common::system::upgrade::UPGRADE_MAX_COUNT;

/// Allocate/fetch the bitmask for an upgrade name.
pub fn upgrade_mask_for_ascii(name: &str) -> UpgradeMaskType {
    let mask = crate::upgrade::mask::upgrade_mask_for_name(name);
    UpgradeMaskType::from_bits_retain(mask.bits())
}

#[cfg(test)]
pub(crate) fn test_upgrade_mask(name: &str) -> UpgradeMask {
    center::with_upgrade_center_mut(|center| center.new_upgrade(AsciiString::from(name)).get_mask())
}

/// Error types for upgrade system.
#[derive(Debug, Clone, thiserror::Error)]
pub enum UpgradeError {
    #[error("Upgrade not found: {0}")]
    NotFound(String),

    #[error("Upgrade already exists: {0}")]
    AlreadyExists(String),

    #[error("Cannot afford upgrade: {0}")]
    CannotAfford(String),

    #[error("Prerequisites not met: {0}")]
    PrerequisitesNotMet(String),

    #[error("Conflicting upgrade: {0}")]
    ConflictingUpgrade(String),

    #[error("Invalid upgrade type")]
    InvalidType,

    #[error("Maximum upgrades reached")]
    MaxUpgradesReached,
}

pub type UpgradeResult<T> = Result<T, UpgradeError>;

/// Complete an upgrade for a player by name (stub; unused outside this module).
pub fn complete_upgrade(_player_id: u32, _upgrade_name: &str) -> UpgradeResult<()> {
    Ok(())
}
