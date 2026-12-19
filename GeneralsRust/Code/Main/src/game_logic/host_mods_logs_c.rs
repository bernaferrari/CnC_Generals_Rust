//! Host log modules (C).
//!
//! `#[path]` keeps the `.rs` files in this directory. Parent types are
//! imported so existing `use super::ObjectId` paths in those files keep
//! resolving.

use super::ObjectId;

#[path = "host_production_log.rs"]
pub mod host_production_log;

#[path = "host_production_spawn_ready_log.rs"]
pub mod host_production_spawn_ready_log;
