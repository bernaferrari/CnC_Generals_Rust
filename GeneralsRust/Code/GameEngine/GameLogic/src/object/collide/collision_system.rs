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

use super::partition_manager::PartitionManager;
use std::sync::{Arc, RwLock};
