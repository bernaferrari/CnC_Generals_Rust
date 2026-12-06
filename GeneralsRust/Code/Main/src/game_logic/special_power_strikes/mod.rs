//! Queued special-power strikes and their persistent damage fields.
//!
//! The registry tracks impact timing, damage, and follow-up effects. The
//! receiving world owns object creation, shroud, audio, and presentation.
//!
//! Ownership: the serde'd strike/field data, registry, classifications, and
//! plain-data planners live in `generals_sim::special_power_strikes` and are
//! re-exported here unchanged. Terrain-driven beam driving, waypoint coupling,
//! presentation dispatch shims, and INI-ingestion boundaries stay Main-owned
//! in `host_orchestration`.

use crate::command_system::SpecialPowerType;
use crate::game_logic::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod host_orchestration;

pub use generals_sim::special_power_strikes::*;
pub use host_orchestration::*;

#[cfg(test)]
mod tests_core;
#[cfg(test)]
mod tests_effects;
#[cfg(test)]
mod tests_field_updates;

#[cfg(test)]
mod particle_target_position_tests;

/// Test-facing shared imports: the clock helpers and strike types now live in
/// `generals_sim::special_power_strikes` and arrive here through the glob
/// re-export; this module keeps the legacy `super::types` import path working
/// for the in-tree test modules.
#[cfg(test)]
pub(crate) mod types {
    pub(crate) use super::*;
    #[allow(unused_imports)]
    pub(crate) use crate::game_logic::{ObjectId, Team};
    #[allow(unused_imports)]
    pub(crate) use glam::Vec3;
    #[allow(unused_imports)]
    pub(crate) use serde::{Deserialize, Serialize};
    #[allow(unused_imports)]
    pub(crate) use std::collections::HashMap;
}
