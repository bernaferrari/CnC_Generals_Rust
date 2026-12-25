//! Legacy `CaveSystem` port.
//!
//! Tracks tunnel network indices and provides shared contain lists for cave
//! entrances. Mirrors the C++ vector/index semantics so cave indices remain
//! stable across save/load and gameplay logic.

use crate::common::{GameResult, ObjectID};
use crate::tunnel_tracker::TunnelTracker;
use std::sync::{Arc, RwLock};

/// Manages tunnel trackers keyed by "cave index".
#[derive(Debug, Default)]
pub struct CaveSystem {
    trackers: Vec<Option<Arc<RwLock<TunnelTracker>>>>,
}

// C++ `TheCaveSystem` is one subsystem per GameEngine/GameLogic. In Rust the
// physical CaveSystem is a plain field of each driving GameLogic; callers
// receive explicit borrows at construction, script, death/delete, and snapshot
// boundaries. There is deliberately no published-world accessor.

impl CaveSystem {
    /// Construct an empty cave system.
    pub fn new() -> Self {
        Self {
            trackers: Vec::new(),
        }
    }

    /// Initialize the system (no-op for parity).
    pub fn init(&mut self) {}

    /// Reset the system by clearing all trackers.
    pub fn reset(&mut self) {
        self.trackers.clear();
    }

    /// Update tick (no-op for parity).
    pub fn update(&mut self) {}

    /// Determine whether a cave can switch indices.  The legacy implementation
    /// prevents switching if either index has contained units.
    pub fn can_switch_index_to_index(&self, old_index: i32, new_index: i32) -> GameResult<bool> {
        if old_index < 0 || new_index < 0 {
            return Err("Invalid cave index".into());
        }

        if let Some(Some(tracker)) = self.trackers.get(old_index as usize) {
            let guard = tracker.read().map_err(|_| "TunnelTracker lock poisoned")?;
            if guard.get_contain_count()? > 0 {
                return Ok(false);
            }
        }

        if let Some(Some(tracker)) = self.trackers.get(new_index as usize) {
            let guard = tracker.read().map_err(|_| "TunnelTracker lock poisoned")?;
            if guard.get_contain_count()? > 0 {
                return Ok(false);
            }
        }

        Ok(true)
    }

}
