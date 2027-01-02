//! Direct translation of the legacy damage system.
//!
//! Mirrors the original `Damage.h` / `Damage.cpp` definitions with full
//! behavior parity: types, enums, serialization, and helper functions.

use crate::common::{Bool, Coord3D, ObjectID, ObjectStatusTypes, Real, ThingTemplate};
pub(crate) use crate::common::PlayerMaskType;
pub(crate) use generals_sim::damage::DamageType;
pub(crate) use generals_sim::damage::DeathType;
pub(crate) use generals_sim::damage::is_health_damaging_damage;
use std::sync::Arc;

