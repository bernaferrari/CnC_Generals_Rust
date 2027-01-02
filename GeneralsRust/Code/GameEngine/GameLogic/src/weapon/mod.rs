//! Weapon System
//!
//! This module provides the core weapon system functionality for Command & Conquer Generals Zero Hour,
//! converted from the original C++ implementation to idiomatic Rust.
//!
//! The weapon system includes:
//! - Weapon templates defining weapon properties
//! - Weapon instances with state and ammunition
//! - Damage calculation and bonuses
//! - Projectile management
//! - Target validation and range checking

// Projectile paths, damage, and weapon-set behavior.
pub mod bezier; // Bezier curve system for projectile flight paths

// Runtime rules, instances, and services, re-exported below.
mod masks_enums;
mod store;
mod template;

// One runtime stack: `template`, `weapon_instance`, and `store` provide
// WeaponTemplate, Weapon, and WeaponStore to the production WeaponSet.
// Behavioral contracts are tested through these canonical types.

// Export damage constants from the canonical damage module

pub use masks_enums::*;
pub use store::WeaponStore;
pub use store::initialize_weapon_store;
pub use store::with_weapon_store;
pub use store::with_weapon_store_mut;
pub use template::WeaponTemplate;
