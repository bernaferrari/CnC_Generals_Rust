//! Shared imports for split `impl Object` sibling modules.
//!
//! `use super::*` in children only sees public parent items. This module
//! re-exports the parent crate-imports and private helpers those methods need.


pub(super) use super::{ ModuleEntry, RadarObject, dual_world_registry_unavailable,
};





