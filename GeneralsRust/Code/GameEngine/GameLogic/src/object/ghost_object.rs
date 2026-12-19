//! GhostObject - lightweight object proxy for partition/visibility tracking.
//!
//! This mirrors the original C++ GhostObject/GhostObjectManager implementation.

use crate::common::{Bool, Coord3D, INVALID_ID, Int, ObjectID, Real};
use crate::helpers::TheGameLogic;
use crate::object::{Object, PartitionData};
use game_engine::common::system::GeometryType;
use std::sync::{Arc, RwLock};

fn geometry_type_to_u32(geo: GeometryType) -> u32 {
    match geo {
        GeometryType::Box => 0,
        GeometryType::Sphere => 1,
        GeometryType::Cylinder => 2,
    }
}

fn geometry_type_from_u32(value: u32) -> GeometryType {
    match value {
        1 => GeometryType::Sphere,
        2 => GeometryType::Cylinder,
        _ => GeometryType::Box,
    }
}

/// Lightweight proxy that mirrors a parent object's partition state.
#[derive(Debug)]
pub struct GhostObject {
    parent_angle: Real,
    parent_geometry_is_small: Bool,
    parent_geometry_major_radius: Real,
    parent_geometry_minor_radius: Real,
    parent_object_id: ObjectID,
    parent_geometry_type: GeometryType,
    parent_position: Coord3D,
    partition_data: Option<PartitionData>,
}

impl GhostObject {
    pub fn new() -> Self {
        Self {
            parent_angle: 0.0,
            parent_geometry_is_small: false,
            parent_geometry_major_radius: 0.0,
            parent_geometry_minor_radius: 0.0,
            parent_object_id: INVALID_ID,
            parent_geometry_type: GeometryType::Box,
            parent_position: Coord3D::ZERO,
            partition_data: None,
        }
    }

    pub fn set_parent(&mut self, parent: Option<Arc<RwLock<Object>>>) {
        self.parent_object_id = parent
            .as_ref()
            .and_then(|arc| arc.read().ok().map(|o| o.get_id()))
            .unwrap_or(INVALID_ID);
    }

    pub fn set_parent_id(&mut self, parent_id: ObjectID) {
        self.parent_object_id = parent_id;
    }

    pub fn get_parent_id(&self) -> ObjectID {
        self.parent_object_id
    }

    pub fn get_parent(&self) -> Option<Arc<RwLock<Object>>> {
        if self.parent_object_id == INVALID_ID {
            return None;
        }
        TheGameLogic::find_object_by_id(self.parent_object_id)
    }

    pub fn set_partition_data(&mut self, data: Option<PartitionData>) {
        self.partition_data = data;
    }
}


impl Default for GhostObject {
    fn default() -> Self {
        Self::new()
    }
}

/// Manager for ghost objects (used for partition and visibility tracking).
#[derive(Debug, Default)]
#[allow(dead_code)]
pub struct GhostObjectManager {
    lock_ghost_objects: Bool,
    save_lock_ghost_objects: Bool,
    local_player: Int,
    ghost_objects: Vec<Arc<RwLock<GhostObject>>>,
}

impl GhostObjectManager {
    #[allow(dead_code)]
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
        partition_data: Option<PartitionData>,
    ) -> Option<Arc<RwLock<GhostObject>>> {
        // Respect the lock flag — C++ uses this during map border resizing.
        if self.lock_ghost_objects {
            return None;
        }

        let (position, angle, geometry_type, is_small, major_radius, minor_radius) = {
            match object.read() {
                Ok(obj) => {
                    let geom = obj.get_geometry_info();
                    (
                        *obj.get_position(),
                        obj.get_orientation(),
                        geom.get_geometry_type(),
                        geom.get_is_small(),
                        geom.get_major_radius(),
                        geom.get_minor_radius(),
                    )
                }
                Err(_) => return None,
            }
        };

        let ghost = GhostObject {
            parent_object_id: object.read().ok().map(|o| o.get_id()).unwrap_or(INVALID_ID),
            parent_position: position,
            parent_angle: angle,
            parent_geometry_type: geometry_type,
            parent_geometry_is_small: is_small,
            parent_geometry_major_radius: major_radius,
            parent_geometry_minor_radius: minor_radius,
            partition_data,
        };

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


pub fn the_ghost_object_manager() -> game_engine::common::owned_lock::ProjectedRwLock<
    crate::system::engine_stores::GhostObjectStores,
    GhostObjectManager,
> {
    crate::system::engine_stores::active_services().ghost_objects()
}
