//! Per-instance shroud grids, reveal queues and cached object visibility.
//!
//! The domain implementation moved to `generals_sim::shroud`; this module is
//! the GameLogic facade. It re-exports every sim type under the original
//! `system::shroud_manager` path and keeps the pieces that are inherently
//! GameLogic-owned: the active-bundle accessor below, the live world
//! adapters in [`shroud_host_queries`], and the original call signatures as
//! the [`ShroudManagerHostExt`] extension trait.
//!
//! The driving world owns the manager through EngineStores; the engine-lifetime
//! owner is used only while no world bundle is active.

#[path = "shroud_host_queries.rs"]
mod shroud_host_queries;

pub use generals_sim::shroud::*;


