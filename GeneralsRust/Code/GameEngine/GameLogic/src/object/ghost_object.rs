//! GhostObject - lightweight object proxy for partition/visibility tracking.
//!
//! This mirrors the original C++ GhostObject/GhostObjectManager implementation.

use crate::common::{Bool, INVALID_ID, Int, ObjectID};
use crate::helpers::TheGameLogic;
use crate::object::{Object, PartitionData};
use std::sync::{Arc, RwLock};

/// Lightweight proxy that mirrors a parent object's partition state.
#[derive(Debug)]
pub struct GhostObject {
    parent_object_id: ObjectID,
}

impl GhostObject {
    pub fn new() -> Self {
        Self {
            parent_object_id: INVALID_ID,
        }
    }

    pub fn set_parent(&mut self, parent: Option<Arc<RwLock<Object>>>) {
        self.parent_object_id = parent
            .as_ref()
            .and_then(|arc| arc.read().ok().map(|o| o.get_id()))
            .unwrap_or(INVALID_ID);
    }

    pub fn get_parent(&self) -> Option<Arc<RwLock<Object>>> {
        if self.parent_object_id == INVALID_ID {
            return None;
        }
        TheGameLogic::find_object_by_id(self.parent_object_id)
    }

}

impl Default for GhostObject {
    fn default() -> Self {
        Self::new()
    }
}

/// Manager for ghost objects (used for partition and visibility tracking).
#[derive(Debug, Default)]
pub struct GhostObjectManager {
    lock_ghost_objects: Bool,
    save_lock_ghost_objects: Bool,
    local_player: Int,
    ghost_objects: Vec<Arc<RwLock<GhostObject>>>,
}

impl GhostObjectManager {
    pub fn new() -> Self {
        Self {
            lock_ghost_objects: false,
            save_lock_ghost_objects: false,
            local_player: 0,
            ghost_objects: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        // C++ implementation is empty in this codebase.
    }

    pub fn add_ghost_object(
        &mut self,
        object: &Arc<RwLock<Object>>,
        _partition_data: Option<PartitionData>,
    ) -> Option<Arc<RwLock<GhostObject>>> {
        // Respect the lock flag — C++ uses this during map border resizing.
        if self.lock_ghost_objects {
            return None;
        }

        let parent_object_id = object.read().ok()?.get_id();
        let ghost = GhostObject { parent_object_id };

        let arc = Arc::new(RwLock::new(ghost));
        self.ghost_objects.push(arc.clone());
        Some(arc)
    }

    pub fn remove_ghost_object(&mut self, ghost: &Arc<RwLock<GhostObject>>) {
        // Find and remove by pointer identity (Arc::ptr_eq).
        self.ghost_objects.retain(|g| !Arc::ptr_eq(g, ghost));
    }

    pub fn update_orphaned_objects(&mut self, _player_index_list: &[Int]) {
        // Original C++ implementation is empty.
    }

    pub fn release_partition_data(&mut self) {
        // Original C++ implementation is empty.
    }

    pub fn restore_partition_data(&mut self) {
        // Original C++ implementation is empty.
    }

    pub fn set_local_player_index(&mut self, index: Int) {
        self.local_player = index;
    }

    pub fn get_local_player_index(&self) -> Int {
        self.local_player
    }

    pub fn lock_ghost_objects(&mut self, enable: Bool) {
        self.lock_ghost_objects = enable;
    }

    pub fn save_lock_ghost_objects(&mut self, enable: Bool) {
        self.save_lock_ghost_objects = enable;
    }
}

