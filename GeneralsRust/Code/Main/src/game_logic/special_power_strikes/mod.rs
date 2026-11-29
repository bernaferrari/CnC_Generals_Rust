//! Queued special-power strikes and their persistent damage fields.
//!
//! The registry tracks impact timing, damage, and follow-up effects. The
//! receiving world owns object creation, shroud, audio, and presentation.

use crate::command_system::SpecialPowerType;
use crate::game_logic::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod a10_strike;
mod artillery_barrage;
mod carpet_bomb;
mod cruise_missile;
mod fields;
mod particle_uplink;
mod particle_uplink_updates;
mod radiation;
mod registry;
mod registry_fields;
mod registry_impact;
mod scud_storm;
mod spectre;
mod spectre_science;
mod strike;
mod superweapon_kind;
mod toxin;
mod types;

pub use a10_strike::*;
pub use artillery_barrage::*;
pub use carpet_bomb::*;
pub use cruise_missile::*;
pub use fields::*;
pub use particle_uplink::*;
pub use radiation::*;
pub use registry::*;
pub use registry_fields::*;
pub use registry_impact::*;
pub use scud_storm::*;
pub use spectre::*;
pub use spectre_science::*;
pub use strike::*;
pub use superweapon_kind::*;
pub use toxin::*;
pub(crate) use types::horizontal_distance;
pub use types::{SP_LOGIC_FPS, duration_ms_to_logic_frames, lifetime_update_fixed_frames};

#[cfg(test)]
mod tests_core;
#[cfg(test)]
mod tests_effects;
#[cfg(test)]
mod tests_field_updates;

#[cfg(test)]
mod particle_target_position_tests;
