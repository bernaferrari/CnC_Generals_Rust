//! Live host weapon/projectile combat, split by original C++ behavior ownership.
//!
//! The fragments are textual members of this module so item visibility, call order,
//! RNG consumption, frame timing, serialization, and the public API remain unchanged.

use super::*;
use crate::game_logic::HostObjectRead;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
mod missile_motion;
pub(crate) use generals_sim::combat::missile_motion::MissileMotion;
pub(in crate::game_logic) use missile_motion::{
    LaunchedMissileMotion, launch as launch_missile_motion,
};

pub use generals_sim::combat::{
    PendingCombatSnapshot, PendingProjectile, ProjectileLaunchContext, ProjectileSpeedUnit,
};
pub(in crate::game_logic) use generals_sim::combat::DelayedDamage as LiveProjectilelessDelayedDamage;

pub use generals_sim::damage::{ArmorType, CombatDamage as DamageType, DamageResult};
include!("projectile.rs");
include!("weapon_fire.rs");
include!("resolution.rs");
include!("queued_area.rs");
include!("pending_snapshot.rs");

mod live_projectile_snapshot;
pub(crate) use live_projectile_snapshot::{
    LiveProjectileArenaSnapshot, ValidatedLiveProjectileArena,
};

#[cfg(test)]
include!("tests.rs");

#[cfg(test)]
mod projectile_clock_owner_tests;

#[cfg(test)]
mod projectile_callback_owner_tests;

#[cfg(test)]
mod projectile_fx_owner_tests;

#[cfg(test)]
mod projectile_garrison_owner_tests;

#[cfg(test)]
mod projectile_ground_owner_tests;
