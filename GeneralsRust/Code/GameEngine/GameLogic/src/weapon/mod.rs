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
pub mod damage_system;
pub mod weapon_set;

// Runtime rules, instances, and services, re-exported below.
mod audio_event;
mod continuation;
pub use continuation::WeaponContinuation;
pub(crate) mod helpers;
mod masks_enums;
mod interception;
mod point_defense;
mod store;
mod template;
pub(crate) mod weapon_bonus;
mod weapon_instance;
mod weapon_instance_combat;
mod shell_flight;
mod streams;
pub use streams::ProjectileVisuals;
pub use streams::VisibleProjectileStream;
pub use weapon_instance_combat::VisibleProjectile;
mod weapon_range;

// One runtime stack: `template`, `weapon_instance`, and `store` provide
// WeaponTemplate, Weapon, and WeaponStore to the production WeaponSet.
// Behavioral contracts are tested through these canonical types.

// Export damage constants from the canonical damage module
pub(crate) use weapon_set::*;

pub(crate) use masks_enums::*;
pub(crate) use store::WeaponDelayedDamageInfo;
pub use store::WeaponStore;
pub use store::initialize_weapon_store;
pub use store::with_weapon_store;
pub use store::with_weapon_store_mut;
pub use template::WeaponTemplate;
pub(crate) use weapon_instance::Weapon;

pub(crate) use helpers::map_common_bonus_flags;
