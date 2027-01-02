//! Integrated Collision System
//!
//! Port reference: GameLogic/Object/Update/AIUpdate.cpp (processCollision, blockedBy,
//! calculateMaxBlockedSpeed).
//!
//! This module provides a high-level interface to the complete collision system,
//! integrating partition management, collision detection, and response handling.
//!
//! # Usage Example
//!
//! ```rust,no_run
//! use gamelogic::object::collide::{
//!     CollisionResponseConfig, CollisionSystem, Coord3D, GeometryInfo,
//! };
//!
//! // Initialize collision system
//! let mut collision_system = CollisionSystem::new();
//!
//! // Register objects
//! let tank_geom = GeometryInfo::new_cylinder(2.5, 3.0, false);
//! collision_system
//!     .register_object(1, Coord3D::new(100.0, 100.0, 0.0), tank_geom, None)
//!     .unwrap();
//!
//! let infantry_geom = GeometryInfo::new_sphere(0.5, true);
//! collision_system
//!     .register_object(2, Coord3D::new(105.0, 100.0, 0.0), infantry_geom, None)
//!     .unwrap();
//!
//! // Update each frame
//! collision_system
//!     .update_object_position(1, Coord3D::new(103.0, 100.0, 0.0))
//!     .unwrap();
//! ```

use super::collision_response::{ CollisionResponseHandler};
use super::partition_manager::PartitionManager;
use super::{CollisionError, ObjectId,};
use std::sync::{Arc, RwLock};

/// Main collision system coordinating all collision subsystems
pub(crate) struct CollisionSystem {
    /// C++ `ThePartitionManager`: the world's single manager, shared with
    /// `WorldLogicManagers::partition` (never a private copy).
    partition: Arc<RwLock<PartitionManager>>,
    /// Collision response handler
    response_handler: CollisionResponseHandler,
    /// Statistics
    collision_count: usize,
    frame_number: u64,
}

impl CollisionSystem {
    /// Create a new collision system
    pub(crate) fn new() -> Self {
        Self::with_partition(Arc::new(RwLock::new(PartitionManager::new())))
    }

    /// Build over the world's partition manager.
    pub(crate) fn with_partition(partition: Arc<RwLock<PartitionManager>>) -> Self {
        Self {
            partition,
            response_handler: CollisionResponseHandler::new(),
            collision_count: 0,
            frame_number: 0,
        }
    }

    fn pm_mut(&self) -> std::sync::RwLockWriteGuard<'_, PartitionManager> {
        crate::write_or_recover(&self.partition)
    }

    /// Unregister an object from the collision system
    pub(crate) fn unregister_object(&mut self, id: ObjectId) -> Result<(), CollisionError> {
        self.pm_mut().unregister_object(id)?;
        Ok(())
    }
}

impl Default for CollisionSystem {
    fn default() -> Self {
        Self::new()
    }
}

