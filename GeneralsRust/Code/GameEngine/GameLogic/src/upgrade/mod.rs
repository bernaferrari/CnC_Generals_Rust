//! Upgrade System.

pub mod center;
pub mod instance;
pub mod mask;
pub mod modules;
pub mod player_upgrade_manager;
pub mod template;

pub(crate) use mask::UpgradeMask;
pub use modules::*;
pub(crate) use template::UpgradeTemplate;
