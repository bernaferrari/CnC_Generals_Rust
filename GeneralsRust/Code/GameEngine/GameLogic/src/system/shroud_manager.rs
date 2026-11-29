//! Per-instance shroud grids, reveal queues and cached object visibility.
//!
//! The domain implementation moved to `generals_sim::shroud`; this module is
//! the GameLogic facade. It re-exports every sim type under the original
//! `system::shroud_manager` path and keeps the pieces that are inherently
//! GameLogic-owned: the active-bundle accessor below, the live world/stealth
//! adapters in [`shroud_host_queries`], and the original call signatures as
//! the [`ShroudManagerHostExt`] extension trait.
//!
//! The driving world owns the manager through EngineStores; the engine-lifetime
//! owner is used only while no world bundle is active.

#[path = "shroud_host_queries.rs"]
mod shroud_host_queries;

pub use generals_sim::shroud::*;
pub use shroud_host_queries::{
    ShroudHostQueries, ShroudHostStealthQueries, ShroudManagerHostExt,
};

use std::sync::{Arc, Mutex};

/// The active ShroudManager (C++ `ThePartitionManager` shroud state): the
/// installed world bundle's manager, or the engine-lifetime manager when no
/// GameLogic world is active. World bundles start with a fresh manager;
/// mutable map counters and reveal queues are never inherited from the engine.
pub fn get_shroud_manager() -> Arc<Mutex<ShroudManager>> {
    crate::system::engine_stores::shroud_manager()
}

#[cfg(test)]
#[path = "shroud_host_tests.rs"]
mod tests;
