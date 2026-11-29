//! Explored Territory System
//!
//! Tracks which parts of the map have been explored by each player.
//! Unlike fog-of-war (which shows current visibility), explored territory
//! persists - once a player has seen a location, that territory remains
//! visible (though darkened) even after units move away.
//!
//! Faithful to C++ implementation where explored=1 means player has ever seen it,
//! and shroud (visibility)=1 means player can currently see it.
//!
//! The manager implementation now lives in `generals-sim`; this module keeps
//! the original import surface plus the per-instance singleton accessor.

pub use generals_sim::explored_territory::*;

/// Get the per-instance ExploredTerritoryManager singleton.
///
/// Returns a reference to the mutex-protected manager.
/// Thread-safe: Multiple threads can call this and lock the manager safely.
pub fn get_explored_territory_manager() -> std::sync::Arc<std::sync::Mutex<ExploredTerritoryManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .explored_territory,
    )
}
