//! Common types and utilities shared across all GameLogic modules
//!
//! This module provides type definitions that match the C++ Object system
//! to ensure compatibility and correct behavior.
//!
//! Split into focused submodules by type family.
#![allow(non_upper_case_globals)]

use bitflags::bitflags;
pub(crate) use game_engine::common::ascii_string::AsciiString;
use game_engine::common::bit_flags::ArmorSetBitFlags;
use game_engine::common::thing::module::ModuleInterfaceType;
use game_engine::system::geometry::GeometryType as EngineGeometryType;
use game_engine::thing::thing_template::{
    ArmorTemplateSet, WeaponTemplateSet as EngineWeaponTemplateSet,
};
use glam::Mat4;
use std::any::Any;
use std::sync::{Arc, OnceLock};

// Import Object for UpdateContext trait methods (ThingId arrives via the
// `generals_game_domain::primitives` glob in primitives.rs).

include!("primitives.rs");
include!("status_masks.rs");
include!("weapon_upgrade_masks.rs");
include!("model_condition.rs");
include!("ids.rs");
include!("enums.rs");
include!("kindof.rs");
include!("geometry.rs");
include!("thing_template.rs");
include!("kind_indices.rs");
include!("update_context.rs");
include!("leftover.rs");
