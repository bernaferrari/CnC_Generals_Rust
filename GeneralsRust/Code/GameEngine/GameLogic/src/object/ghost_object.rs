//! GhostObject - lightweight object proxy for partition/visibility tracking.
//!
//! This mirrors the original C++ GhostObject/GhostObjectManager implementation.

use crate::common::{Bool, INVALID_ID, Int, ObjectID};
use std::sync::{Arc, RwLock};

/// Lightweight proxy that mirrors a parent object's partition state.
#[derive(Debug)]
pub(crate) struct GhostObject {
    parent_object_id: ObjectID,
}

impl GhostObject {
    pub(crate) fn new() -> Self {
        Self {
            parent_object_id: INVALID_ID,
        }
    }
}

impl Default for GhostObject {
    fn default() -> Self {
        Self::new()
    }
}

/// Manager for ghost objects (used for partition and visibility tracking).
#[derive(Debug, Default)]
pub(crate) struct GhostObjectManager {
    lock_ghost_objects: Bool,
    save_lock_ghost_objects: Bool,
    local_player: Int,
    ghost_objects: Vec<Arc<RwLock<GhostObject>>>,
}

impl GhostObjectManager {
    pub(crate) fn new() -> Self {
        Self {
            lock_ghost_objects: false,
            save_lock_ghost_objects: false,
            local_player: 0,
            ghost_objects: Vec::new(),
        }
    }
}

