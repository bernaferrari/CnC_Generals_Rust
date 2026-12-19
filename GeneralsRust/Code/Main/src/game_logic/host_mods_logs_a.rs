//! Host log modules (A).
//!
//! `#[path]` keeps the `.rs` files in this directory. Parent types are
//! imported so existing `use super::ObjectId` / `use super::Team` paths in
//! those files keep resolving.

use super::ObjectId;
use super::Team;

#[path = "host_a10_strike_drop_log.rs"]
pub mod host_a10_strike_drop_log;

#[path = "host_damage_log.rs"]
pub mod host_damage_log;
pub use host_damage_log::HostDamageEvent;

#[path = "host_attack_log.rs"]
pub mod host_attack_log;

#[path = "host_construction_log.rs"]
pub mod host_construction_log;

#[path = "host_disable_timers_log.rs"]
pub mod host_disable_timers_log;

#[path = "host_economy_log.rs"]
pub mod host_economy_log;

#[path = "host_auto_deposit_log.rs"]
pub mod host_auto_deposit_log;
