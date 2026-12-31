//! Weapon System
//!
#![allow(unused_variables, unused_mut)]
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
mod projectile_launch_cast;
pub mod weapon_set;

// Runtime rules, instances, and services, re-exported below.
mod audio_event;
mod crc_snapshot;
mod continuation;
pub use continuation::WeaponContinuation;
pub(crate) mod helpers;
mod masks_enums;
mod interception;
mod point_defense;
mod store;
mod template;
pub(crate) mod weapon_bonus;
mod weapon_history;
mod weapon_instance;
mod weapon_instance_combat;
mod shell_flight;
mod streams;
pub use streams::{ProjectileVisuals, VisibleProjectileStream};
pub use weapon_instance_combat::VisibleProjectile;
pub(crate) use weapon_instance_combat::ShotAim;
mod weapon_range;

// One runtime stack: `template`, `weapon_instance`, and `store` provide
// WeaponTemplate, Weapon, and WeaponStore to the production WeaponSet.
// Behavioral contracts are tested through these canonical types.

// Export damage constants from the canonical damage module
pub use crate::damage::HUGE_DAMAGE_AMOUNT;
pub use damage_system::*;
pub use weapon_set::*;

pub use audio_event::*;
pub use helpers::{INVALID_OBJECT_ID, NO_MAX_SHOTS_LIMIT, ObjectId};
pub use masks_enums::*;
pub use store::{
    WeaponDelayedDamageInfo, WeaponStore,
    initialize_weapon_store,
    shutdown_weapon_store, with_weapon_store, with_weapon_store_mut,
};
pub use template::WeaponTemplate;
pub use weapon_instance::Weapon;

pub(crate) use helpers::{dual_world_registry_unavailable, map_common_bonus_flags};
