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

    pub(crate) fn rekey_restored_birth(
        &mut self,
        provisional: ObjectId,
        saved: ObjectId,
        ghosts: &mut crate::object::W3DGhostObjectManager,
    ) -> Result<(), &'static str> {
        if self.object_configs.contains_key(&saved) {
            return Err("saved identity already has collision settings");
        }
        self.pm_mut()
            .rekey_restored_birth(provisional, saved, ghosts)?;
        if let Some(config) = self.object_configs.remove(&provisional) {
            self.object_configs.insert(saved, config);
        }
        Ok(())
    }

    pub(crate) fn check_restored_birth_identity(&self, saved: ObjectId) -> Result<(), &'static str> {
        if self.object_configs.contains_key(&saved) {
            return Err("saved identity already has collision settings");
        }
        self.pm().check_restored_birth_identity(saved)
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

    pub(crate) fn set_birth_collision_config(
        &mut self,
        id: ObjectId,
        config: CollisionResponseConfig,
    ) {
        self.object_configs.insert(
            id,
            ConfiguredResponse {
                config,
                from_birth: true,
            },
        );
    }

    pub(crate) fn process_collisions_with(
        &mut self,
        callbacks: Option<&CollisionManager>,
        mut physics: Option<&mut super::AuthoredContactPhysics<'_>>,
        find_object: impl Fn(ObjectId) -> Option<Arc<RwLock<Object>>>,
    ) -> Result<usize, CollisionError> {
        self.frame_number += 1;
        self.collision_count = 0;

        // Build list of potentially colliding object pairs
        self.pm_mut().build_contact_list();
        let Some(callbacks) = callbacks else {
            return Ok(0);
        };
        let contacts = self.pm().get_contact_list().to_vec();

        // Test each pair and apply responses
        for (id_a, id_b) in contacts {
            if self.test_and_respond_collision_with(
                id_a,
                id_b,
                callbacks,
                physics.as_deref_mut(),
                &find_object,
            )? {
                self.collision_count += 1;
            }
        }

        Ok(self.collision_count)
    }

    /// Test collision between two objects and apply response if colliding
    #[cfg(test)]
    fn test_and_respond_collision(
        &mut self,
        id_a: ObjectId,
        id_b: ObjectId,
    ) -> Result<bool, CollisionError> {
        let Some(world) = crate::system::engine_stores::try_active_services() else {
            return Ok(false);
        };
        self.test_and_respond_collision_with(
            id_a,
            id_b,
            &world.logic_managers().collision_manager,
            None,
            &|id| world.object_registry().get_object(id),
        )
    }

    fn test_and_respond_collision_with(
        &mut self,
        id_a: ObjectId,
        id_b: ObjectId,
        callbacks: &CollisionManager,
        physics: Option<&mut super::AuthoredContactPhysics<'_>>,
        find_object: &impl Fn(ObjectId) -> Option<Arc<RwLock<Object>>>,
    ) -> Result<bool, CollisionError> {
        let Some((pos_a, geom_a, angle_a)) = self.pm().get_object_pose(id_a) else {
            return Ok(false);
        };
        let Some((pos_b, geom_b, angle_b)) = self.pm().get_object_pose(id_b) else {
            return Ok(false);
        };
        let Some(obj_a) = find_object(id_a) else {
            return Ok(false);
        };
        let Some(obj_b) = find_object(id_b) else {
            return Ok(false);
        };
        // PartitionManager.cpp:2727 only seeds contacts from mobile objects.
        // The Rust broad phase also finds immobile pairs in shared cells.
        let immobile = |object: &Arc<RwLock<Object>>| {
            object.read().ok().and_then(|object| {
                (!object.is_kind_of(KindOf::NoCollide)).then(|| object.is_kind_of(KindOf::Immobile))
            })
        };
        let (Some(immobile_a), Some(immobile_b)) = (immobile(&obj_a), immobile(&obj_b)) else {
            return Ok(false);
        };
        if immobile_a && immobile_b {
            return Ok(false);
        }

        let mut cinfo = CollideLocAndNormal::new(Coord3D::ZERO, Coord3D::ZERO);
        let info_a = CollideInfo::new(pos_a, geom_a, angle_a);
        let info_b = CollideInfo::new(pos_b, geom_b, angle_b);
        // PartitionData::collidesWith includes the below-height. Spheres extend
        // major_radius downward. geomCollidesWithGeom does not.
        let a_top = info_a.position.z + info_a.geom.get_max_height_above_position();
        let a_bot = info_a.position.z - info_a.geom.get_max_height_below_position();
        let b_top = info_b.position.z + info_b.geom.get_max_height_above_position();
        let b_bot = info_b.position.z - info_b.geom.get_max_height_below_position();
        if !(a_top >= b_bot && a_bot <= b_top) {
            return Ok(false);
        }
        if !collide_test_dispatch(
            info_a.geom.get_geom_type(),
            info_b.geom.get_geom_type(),
            &info_a,
            &info_b,
            Some(&mut cinfo),
        ) {
            return Ok(false);
        }

        let no_collide = |object: &Arc<RwLock<Object>>| {
            object
                .read()
                .map(|object| object.test_status(ObjectStatusTypes::NoCollisions))
                .unwrap_or(true)
        };
        if no_collide(&obj_a) || no_collide(&obj_b) {
            return Ok(false);
        }

        let frame = physics.as_ref().map(|physics| physics.frame);
        if Self::should_ignore_ai_collision(&obj_a, frame)
            || Self::should_ignore_ai_collision(&obj_b, frame)
        {
            return Ok(false);
        }

        if Self::should_ignore_physics_collision(&obj_a, id_b)
            || Self::should_ignore_physics_collision(&obj_b, id_a)
        {
            return Ok(false);
        }

        self.handle_ai_collision(&obj_a, &obj_b);

        let a_config = self.object_configs.get(&id_a);
        let b_config = self.object_configs.get(&id_b);
        let mut physics = physics.filter(|_| {
            a_config.is_none_or(|config| config.from_birth)
                && b_config.is_none_or(|config| config.from_birth)
        });
        if let Some(physics) = physics.as_deref_mut() {
            physics.handled_ground_contact = false;
        }
        // C++ processContactList calls the first side then the second if both
        // objects remain alive. wouldLikeToCollideWith is not a callback gate.
        let loc = Coord3D::new(cinfo.loc.x, cinfo.loc.y, cinfo.loc.z);
        let normal = Coord3D::new(cinfo.normal.x, cinfo.normal.y, cinfo.normal.z);
        let _ = callbacks.handle_collision_for_owner(
            id_a,
            &obj_a,
            Some(&obj_b),
            &loc,
            &normal,
            physics.as_deref_mut(),
        );
        let inv_normal = Coord3D::new(-normal.x, -normal.y, -normal.z);
        // C++ PartitionContactList::processContactList suppresses the paired
        // callback if either object was destroyed by the first side.
        let object_a_alive = obj_a
            .read()
            .map(|object| !object.is_destroyed())
            .unwrap_or(false);
        let object_b_alive = obj_b
            .read()
            .map(|object| !object.is_destroyed())
            .unwrap_or(false);
        if object_a_alive && object_b_alive {
            let _ = callbacks.handle_collision_for_owner(
                id_b,
                &obj_b,
                Some(&obj_a),
                &loc,
                &inv_normal,
                physics.as_deref_mut(),
            );
        }
        if physics.is_some_and(|physics| physics.handled_ground_contact) {
            return Ok(true);
        }

        // PhysicsUpdate.cpp:1181–1214 skips separation when either AI ignores
        // the other object. Keep the contact callbacks above: infantry can
        // capture an ignored unmanned vehicle during its Physics callback.
        if Self::ignores_ai_obstacle(&obj_a, id_b) || Self::ignores_ai_obstacle(&obj_b, id_a) {
            return Ok(true);
        }

        if let Some(cfg) = a_config {
            let mut a_handle = obj_a.clone();
            let _ = self.response_handler.apply_response(
                &mut a_handle,
                &obj_b,
                &cinfo,
                Some(&cfg.config),
            );
        }
        if let Some(cfg) = b_config {
            let mut b_handle = obj_b.clone();
            let inv = CollideLocAndNormal {
                loc: cinfo.loc,
                normal: Coord3D::new(-cinfo.normal.x, -cinfo.normal.y, -cinfo.normal.z),
            };
            let _ = self.response_handler.apply_response(
                &mut b_handle,
                &obj_a,
                &inv,
                Some(&cfg.config),
            );
        }

        Ok(true)
    }

    fn ignores_ai_obstacle(owner: &Arc<RwLock<crate::object::Object>>, other: ObjectId) -> bool {
        let Some(ai) = owner.read().ok().and_then(|owner| owner.get_ai()) else {
            return false;
        };
        ai.lock()
            .is_ok_and(|ai| ai.get_ignored_obstacle_id() == other)
    }

    fn should_ignore_physics_collision(
        obj: &Arc<RwLock<crate::object::Object>>,
        other_id: ObjectId,
    ) -> bool {
        let Ok(guard) = obj.read() else {
            return false;
        };
        let Some(physics) = guard.get_physics() else {
            return false;
        };
        let Ok(physics_guard) = physics.access() else {
            return false;
        };
        physics_guard.get_ignore_collisions_with() == other_id
    }

    fn should_ignore_ai_collision(obj: &Arc<RwLock<Object>>, frame: Option<u32>) -> bool {
        let Ok(guard) = obj.read() else {
            return false;
        };
        let Some(ai) = guard.get_ai_update_interface() else {
            return false;
        };
        let Ok(ai_guard) = ai.lock() else {
            return false;
        };
        ai_guard.get_ignore_collisions_until() > frame.unwrap_or_else(TheGameLogic::get_frame)
    }

    /// Apply move-away hints for unit collisions (matches C++ AIUpdateInterface::processCollision).
    fn handle_ai_collision(
        &self,
        obj_a: &Arc<RwLock<crate::object::Object>>,
        obj_b: &Arc<RwLock<crate::object::Object>>,
    ) {
        // C++ reference: GameLogic/Object/Update/AIUpdate.cpp AIUpdateInterface::processCollision.

        fn gather_info(obj: &Arc<RwLock<crate::object::Object>>) -> Option<AiCollisionInfo> {
            let (
                id,
                position,
                direction,
                is_infantry,
                is_vehicle,
                is_dozer,
                using_ability,
                ai,
                velocity,
                formation_id,
                _move_priority,
                group_id,
            ) = {
                let guard = obj.read().ok()?;
                let ai = guard.get_ai_update_interface()?;
                let velocity = guard
                    .get_physics()
                    .and_then(|physics| physics.access().ok().map(|phys| phys.get_velocity()))
                    .unwrap_or(Vec3D::ZERO);
                (
                    guard.get_id(),
                    *guard.get_position(),
                    guard.get_unit_direction_vector_2d(),
                    guard.is_kind_of(KindOf::Infantry),
                    guard.is_kind_of(KindOf::Vehicle),
                    guard.is_kind_of(KindOf::Dozer),
                    guard.test_status(ObjectStatusTypes::IsUsingAbility),
                    ai,
                    velocity,
                    guard.get_formation_id(),
                    LocomotorPriority::Middle,
                    guard.get_group_id(),
                )
            };

            let (
                moving,
                ground,
                busy,
                can_path_through_units,
                waiting_for_path,
                dead,
                path_destination,
                frames_blocked,
                moving_backwards,
                move_priority,
            ) = {
                let guard = ai.lock().ok()?;
                (
                    guard.is_moving(),
                    guard.is_doing_ground_movement(),
                    guard.is_busy(),
                    guard.get_can_path_through_units(),
                    guard.is_waiting_for_path(),
                    guard.is_ai_in_dead_state(),
                    guard.get_path_destination(),
                    guard.get_num_frames_blocked(),
                    {
                        let mut __back = false;
                        guard.with_cur_locomotor(&mut |loco| __back = loco.is_moving_backwards());
                        __back
                    },
                    {
                        let mut priority = LocomotorPriority::Middle;
                        guard.with_cur_locomotor(&mut |loco| {
                            priority = loco.template.move_priority;
                        });
                        priority
                    },
                )
            };

            Some(AiCollisionInfo {
                id,
                position,
                direction,
                is_infantry,
                is_vehicle,
                is_dozer,
                using_ability,
                moving,
                ground,
                busy,
                can_path_through_units,
                waiting_for_path,
                dead,
                path_destination,
                frames_blocked,
                moving_backwards,
                velocity,
                formation_id,
                move_priority,
                group_id,
                ai,
            })
        }

        let (Some(a_info), Some(b_info)) = (gather_info(obj_a), gather_info(obj_b)) else {
            return;
        };

        if !a_info.ground || !b_info.ground {
            return;
        }
        if a_info.dead || b_info.dead {
            return;
        }
        if a_info.can_path_through_units || b_info.can_path_through_units {
            return;
        }

        Self::process_ai_blocked_collision(&a_info, &b_info);
        Self::process_ai_blocked_collision(&b_info, &a_info);

        let dx = a_info.position.x - b_info.position.x;
        let dy = a_info.position.y - b_info.position.y;
        let dist_sqr = dx * dx + dy * dy;
        let overlap_threshold = PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F * 0.25;
        if !a_info.moving && !b_info.moving && dist_sqr < overlap_threshold {
            if !a_info.using_ability && !a_info.busy {
                let should_move = a_info
                    .ai
                    .lock()
                    .ok()
                    .map(|guard| guard.is_idle())
                    .unwrap_or(false);
                if should_move {
                    let mut safe_position = a_info.position;
                    if let Ok(mut guard) = a_info.ai.lock() {
                        let _ = guard.adjust_destination(&mut safe_position);
                    }
                    a_info
                        .ai
                        .ai_move_to_position(&safe_position, false, CommandSourceType::FromAi);
                }
            }
            if !b_info.using_ability && !b_info.busy {
                let should_move = b_info
                    .ai
                    .lock()
                    .ok()
                    .map(|guard| guard.is_idle())
                    .unwrap_or(false);
                if should_move {
                    let mut safe_position = b_info.position;
                    if let Ok(mut guard) = b_info.ai.lock() {
                        let _ = guard.adjust_destination(&mut safe_position);
                    }
                    b_info
                        .ai
                        .ai_move_to_position(&safe_position, false, CommandSourceType::FromAi);
                }
            }
        }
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
        let facing_angle = facing.1.atan2(facing.0);
        let target_angle = to_target.1.atan2(to_target.0);
        Self::normalize_angle(target_angle - facing_angle)
    }

    fn process_ai_blocked_collision(mover: &AiCollisionInfo, other: &AiCollisionInfo) {
        if !mover.moving || !Self::blocked_by(mover, other) {
            return;
        }

        let other_moving_away_from_mover = other
            .ai
            .lock()
            .ok()
            .map(|guard| guard.is_moving_away_from(mover.id))
            .unwrap_or(false);
        let mut should_move_mover_away = false;
        let mut should_move_other_infantry_away = false;
        {
            let Ok(mut guard) = mover.ai.lock() else {
                return;
            };
            if guard.get_current_state_id() == Some(AIStateType::Panic as u32) && mover.is_infantry
            {
                return;
            }
            guard.set_is_blocked(true);
            if other.moving && other.waiting_for_path {
                return;
            }
            if let Some(max_speed) =
                Self::calculate_max_blocked_speed(mover, other, guard.get_cur_max_blocked_speed())
            {
                guard.set_cur_max_blocked_speed(max_speed);
            }
            if !other_moving_away_from_mover && other.is_infantry && !mover.is_infantry {
                if other.using_ability || other.busy {
                    return;
                }
                should_move_other_infantry_away = true;
            } else if !guard.need_to_rotate() && !other.moving {
                guard.set_blocked_and_stuck(true);
            } else if other.moving {
                let other_blocked = Self::blocked_by(other, mover);
                let other_needs_rotation = other
                    .ai
                    .lock()
                    .ok()
                    .map(|other_guard| other_guard.need_to_rotate())
                    .unwrap_or(true);
                should_move_mover_away = other_blocked
                    && !other_needs_rotation
                    && !Self::has_higher_path_priority(mover, other);
            }
        }

        if should_move_other_infantry_away {
            other
                .ai
                .ai_move_away_from_unit(mover.id, CommandSourceType::FromAi);
        } else if should_move_mover_away {
            mover
                .ai
                .ai_move_away_from_unit(other.id, CommandSourceType::FromAi);
        }
    }

    fn has_higher_path_priority(a: &AiCollisionInfo, b: &AiCollisionInfo) -> bool {
        if a.is_dozer && !b.is_dozer {
            return true;
        }
        if !a.is_dozer && b.is_dozer {
            return false;
        }
        if a.is_vehicle && b.is_infantry {
            return true;
        }
        if a.is_infantry && b.is_vehicle {
            return false;
        }
        if a.group_id.is_some() && a.group_id == b.group_id && a.move_priority != b.move_priority {
            return a.move_priority as i32 > b.move_priority as i32;
        }
        if a.formation_id != FormationID::NONE
            && a.formation_id == b.formation_id
            && a.move_priority != b.move_priority
        {
            return a.move_priority as i32 > b.move_priority as i32;
        }

        let dot = a.direction.0 * b.direction.0 + a.direction.1 * b.direction.1;
        if dot <= 0.0 {
            return a.id < b.id;
        }
        let combined = (a.direction.0 + b.direction.0, a.direction.1 + b.direction.1);
        let vector_to_other = (b.position.x - a.position.x, b.position.y - a.position.y);
        let dot_product = combined.0 * vector_to_other.0 + combined.1 * vector_to_other.1;
        if dot_product > 0.0 {
            return false;
        }
        if dot_product < 0.0 {
            return true;
        }
        a.id < b.id
    }

    fn blocked_by(a: &AiCollisionInfo, b: &AiCollisionInfo) -> bool {
        if let Some(goal) = a.path_destination {
            let dx = (goal.x - a.position.x).abs();
            let dy = (goal.y - a.position.y).abs();
            if dx < PATHFIND_CELL_SIZE_F && dy < PATHFIND_CELL_SIZE_F {
                return false;
            }
        }

        if Self::can_crush_or_squish(a.id, b.id) {
            return false;
        }

        if !b.ground {
            return false;
        }

        if a.moving_backwards {
            return false;
        }

        if a.is_infantry && b.is_infantry {
            return false;
        }

        let dx = a.position.x - b.position.x;
        let dy = a.position.y - b.position.y;
        let cur_d_sqr = dx * dx + dy * dy;
        let same_cell = PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F * 0.0001;
        if cur_d_sqr < same_cell {
            return Self::has_higher_path_priority(a, b);
        }

        let dot_dir = a.direction.0 * b.direction.0 + a.direction.1 * b.direction.1;
        if a.frames_blocked > crate::common::LOGICFRAMES_PER_SECOND && dot_dir <= 0.0 {
            return false;
        }

        let vector_to_other = (b.position.x - a.position.x, b.position.y - a.position.y);
        let collision_angle = Self::relative_angle(a.direction, vector_to_other);
        let other_angle =
            Self::relative_angle(b.direction, (-vector_to_other.0, -vector_to_other.1));

        if collision_angle > PI / 2.0 || collision_angle < -PI / 2.0 {
            return false;
        }

        let mut angle_limit = PI / 4.0;
        if !b.moving {
            angle_limit *= 0.75;
        }

        if collision_angle > angle_limit || collision_angle < -angle_limit {
            if dot_dir <= 0.0 {
                return false;
            }
            if b.moving && (other_angle > angle_limit || other_angle < -angle_limit) {
                let adjust_dx = dx + a.direction.0 - b.direction.0;
                let adjust_dy = dy + a.direction.1 - b.direction.1;
                if cur_d_sqr > adjust_dx * adjust_dx + adjust_dy * adjust_dy {
                    if Self::has_higher_path_priority(a, b) {
                        return false;
                    }
                } else {
                    return false;
                }
            } else {
                return false;
            }
        }

        if !b.dead {
            return true;
        }

        false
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

    /// Find all objects within a radius of a position
    pub fn query_objects_in_radius(&self, center: &Coord3D, radius: f32) -> Vec<ObjectId> {
        self.pm().find_objects_in_radius(center, radius, &[])
    }

    /// Find closest N objects to a position
    pub fn query_closest_objects(
        &self,
        center: &Coord3D,
        max_count: usize,
        max_radius: f32,
    ) -> Vec<(ObjectId, f32)> {
        self.pm().find_closest_objects(center, max_count, max_radius, &[])
    }

    /// Check if a specific position would collide with anything
    pub fn test_position(&self, position: &Coord3D, test_radius: f32) -> bool {
        let nearby = self.pm().find_objects_in_radius(position, test_radius, &[]);
        !nearby.is_empty()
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


/// Helper function to get the global collision system
pub fn with_collision_system<F, R>(f: F) -> Result<R, CollisionError>
where
    F: FnOnce(&CollisionSystem) -> R,
{
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().collision)
        .read()
        .map(|system| f(&system))
        .map_err(|e| {
            CollisionError::PartitionManagerError(format!("Failed to lock collision system: {}", e))
        })
}

/// Helper function to modify the global collision system
pub fn with_collision_system_mut<F, R>(f: F) -> Result<R, CollisionError>
where
    F: FnOnce(&mut CollisionSystem) -> R,
{
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().collision)
        .write()
        .map(|mut system| f(&mut system))
        .map_err(|e| {
            CollisionError::PartitionManagerError(format!("Failed to lock collision system: {}", e))
        })
}
