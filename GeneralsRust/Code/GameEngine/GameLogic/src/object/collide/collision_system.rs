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

use generals_game_domain::math::PortableMath as _;
use super::collision_geometry::{
    CollideInfo, CollideLocAndNormal, GeometryInfo, collide_test_dispatch,
};
use super::collision_response::{CollisionResponseConfig, CollisionResponseHandler};
use super::partition_manager::PartitionManager;
use super::{CollisionError, CollisionManager, Coord3D, GameObject, ObjectId, ObjectStatusMask};
use crate::ai::CommandSourceType;
use crate::ai::states::AIStateType;
use crate::common::{Coord3D as GameCoord3D, FormationID, KindOf, ObjectStatusTypes, Real, Vec3D};
use crate::helpers::TheGameLogic;
use crate::locomotor::LocomotorPriority;
use crate::modules::AIUpdateInterfaceExt;
use crate::object::{CrushSquishTestType, Object};
use crate::object::registry::OBJECT_REGISTRY;
use crate::path::PATHFIND_CELL_SIZE_F;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{Arc, RwLock};

/// Wave 313: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// Main collision system coordinating all collision subsystems
pub struct CollisionSystem {
    /// C++ `ThePartitionManager`: the world's single manager, shared with
    /// `WorldLogicManagers::partition` (never a private copy).
    partition: Arc<RwLock<PartitionManager>>,
    /// Collision response handler
    response_handler: CollisionResponseHandler,
    /// Per-object collision configuration
    object_configs: HashMap<ObjectId, ConfiguredResponse>,
    /// Statistics
    collision_count: usize,
    frame_number: u64,
}

struct ConfiguredResponse {
    config: CollisionResponseConfig,
    from_birth: bool,
}

#[derive(Clone)]
struct AiCollisionInfo {
    id: ObjectId,
    position: GameCoord3D,
    direction: (f32, f32),
    is_infantry: bool,
    is_vehicle: bool,
    is_dozer: bool,
    using_ability: bool,
    moving: bool,
    ground: bool,
    busy: bool,
    can_path_through_units: bool,
    waiting_for_path: bool,
    dead: bool,
    path_destination: Option<GameCoord3D>,
    frames_blocked: u32,
    moving_backwards: bool,
    velocity: Vec3D,
    formation_id: FormationID,
    move_priority: LocomotorPriority,
    group_id: Option<u32>,
    ai: Arc<std::sync::Mutex<dyn crate::modules::AIUpdateInterface>>,
}

impl CollisionSystem {
    /// Create a new collision system
    pub fn new() -> Self {
        Self::with_partition(Arc::new(RwLock::new(PartitionManager::new())))
    }

    /// Build over the world's partition manager.
    pub fn with_partition(partition: Arc<RwLock<PartitionManager>>) -> Self {
        Self {
            partition,
            response_handler: CollisionResponseHandler::new(),
            object_configs: HashMap::new(),
            collision_count: 0,
            frame_number: 0,
        }
    }

    fn pm(&self) -> std::sync::RwLockReadGuard<'_, PartitionManager> {
        crate::read_or_recover(&self.partition)
    }

    fn pm_mut(&self) -> std::sync::RwLockWriteGuard<'_, PartitionManager> {
        crate::write_or_recover(&self.partition)
    }

    /// Register an object with the collision system
    ///
    /// # Arguments
    /// * `id` - Unique object identifier
    /// * `position` - Initial world position
    /// * `geometry` - Collision geometry
    /// * `config` - Optional collision response configuration
    pub fn register_object(
        &mut self,
        id: ObjectId,
        position: Coord3D,
        geometry: GeometryInfo,
        config: Option<CollisionResponseConfig>,
    ) -> Result<(), CollisionError> {
        self.pm_mut().register_object(id, position, geometry)?;

        if let Some(cfg) = config {
            self.set_collision_config(id, cfg);
        }

        Ok(())
    }

    /// Unregister an object from the collision system
    pub fn unregister_object(&mut self, id: ObjectId) -> Result<(), CollisionError> {
        self.pm_mut().unregister_object(id)?;
        self.object_configs.remove(&id);
        Ok(())
    }

    /// Update an object's position
    pub fn update_object_position(
        &mut self,
        id: ObjectId,
        new_position: Coord3D,
    ) -> Result<(), CollisionError> {
        self.pm_mut().update_object_position(id, new_position)
    }

    pub fn update_object_pose(
        &mut self,
        id: ObjectId,
        new_position: Coord3D,
        angle: f32,
    ) -> Result<(), CollisionError> {
        self.pm_mut().update_object_pose(id, new_position, angle)
    }

    /// Set collision response configuration for an object
    pub fn set_collision_config(&mut self, id: ObjectId, config: CollisionResponseConfig) {
        self.object_configs.insert(
            id,
            ConfiguredResponse {
                config,
                from_birth: false,
            },
        );
    }

    fn normalize_angle(angle: f32) -> f32 {
        let mut result = angle;
        while result > PI {
            result -= 2.0 * PI;
        }
        while result < -PI {
            result += 2.0 * PI;
        }
        result
    }

    fn relative_angle(facing: (f32, f32), to_target: (f32, f32)) -> f32 {
        let facing_angle = facing.1.p_atan2(facing.0);
        let target_angle = to_target.1.p_atan2(to_target.0);
        Self::normalize_angle(target_angle - facing_angle)
    }

    fn calculate_max_blocked_speed(
        a: &AiCollisionInfo,
        b: &AiCollisionInfo,
        cur_max: Real,
    ) -> Option<Real> {
        if cur_max <= 0.0 {
            return None;
        }
        let vector_to_other = {
            let mut vx = b.position.x - a.position.x;
            let mut vy = b.position.y - a.position.y;
            let length = (vx * vx + vy * vy).sqrt();
            if length > 0.0 {
                vx /= length;
                vy /= length;
            }
            (vx, vy)
        };

        let dot_product = vector_to_other.0 * b.direction.0 + vector_to_other.1 * b.direction.1;
        if dot_product < 0.0 {
            return Some(0.0);
        }

        let mut other_speed = b.velocity.length();
        if other_speed <= 0.0 {
            other_speed = b.ai.get_speed() as Real;
        }
        let away_speed = other_speed * dot_product;
        let towards_dot = vector_to_other.0 * a.direction.0 + vector_to_other.1 * a.direction.1;
        if towards_dot <= 0.0 {
            return Some(cur_max);
        }

        let mut max_speed = away_speed / towards_dot;
        if a.formation_id != FormationID::NONE && a.formation_id == b.formation_id {
            max_speed *= 0.55;
        }
        if max_speed > cur_max {
            max_speed = cur_max;
        }
        Some(max_speed)
    }

    fn can_crush_or_squish(a_id: ObjectId, b_id: ObjectId) -> bool {
        // Wave 313: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        OBJECT_REGISTRY
            .with_object(a_id, |a_guard| {
                OBJECT_REGISTRY
                    .with_object(b_id, |b_guard| {
                        a_guard.can_crush_or_squish(b_guard, CrushSquishTestType::TestCrushOrSquish)
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    /// Get collision statistics
    pub fn get_statistics(&self) -> CollisionSystemStatistics {
        let partition_stats = self.pm().get_statistics();

        CollisionSystemStatistics {
            frame_number: self.frame_number,
            total_objects: partition_stats.total_objects,
            total_cells: partition_stats.total_cells,
            collision_pairs_tested: partition_stats.contact_pairs,
            collisions_detected: self.collision_count,
            avg_objects_per_cell: partition_stats.avg_objects_per_cell,
        }
    }

    /// Clear all collision data (useful for map transitions)
    pub fn clear(&mut self) {
        self.pm_mut().clear();
        self.object_configs.clear();
        self.collision_count = 0;
    }

    /// Get the partition manager (for advanced queries)
    pub fn partition_manager(&self) -> std::sync::RwLockReadGuard<'_, PartitionManager> {
        self.pm()
    }

    /// Mutably get the partition manager (cell-change event drain).
    pub fn partition_manager_mut(&self) -> std::sync::RwLockWriteGuard<'_, PartitionManager> {
        self.pm_mut()
    }

    /// Get the response handler (for custom responses)
    pub fn response_handler(&self) -> &CollisionResponseHandler {
        &self.response_handler
    }
}

impl Default for CollisionSystem {
    fn default() -> Self {
        Self::new()
    }
}

/// Collision system statistics
#[derive(Debug, Clone)]
pub struct CollisionSystemStatistics {
    pub frame_number: u64,
    pub total_objects: usize,
    pub total_cells: usize,
    pub collision_pairs_tested: usize,
    pub collisions_detected: usize,
    pub avg_objects_per_cell: f32,
}

