//! Common types and utilities shared across all GameLogic modules
//!
//! This module provides type definitions that match the C++ Object system
//! to ensure compatibility and correct behavior.
//!
//! Split into focused submodules by type family.
#![allow(non_upper_case_globals)]

use bitflags::bitflags;
pub(crate) use game_engine::common::ascii_string::AsciiString;
use game_engine::common::thing::module::ModuleInterfaceType;
use game_engine::system::geometry::GeometryType as EngineGeometryType;
use std::any::Any;
use std::sync::{ OnceLock};

// Import Object for UpdateContext trait methods (ThingId arrives via the
// `generals_game_domain::primitives` glob in primitives.rs).

include!("primitives.rs");
include!("weapon_upgrade_masks.rs");
include!("model_condition.rs");
include!("ids.rs");
include!("enums.rs");
include!("geometry.rs");
include!("thing_template.rs");
include!("update_context.rs");
include!("leftover.rs");
