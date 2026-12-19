//! Physics collision, blocking, and rotation checks for `AIUpdateInterface`.
//!
//! Ported from C++ `AIUpdate.cpp` (`processCollision`, `blockedBy`,
//! `calculateMaxBlockedSpeed`, and `needToRotate`).

use super::{AIUpdateInterface, dual_world_registry_unavailable, normalize_relative_angle};
use crate::ai::states::AIStateType;
use crate::common::{Coord3D, FormationID, KindOf, LOGICFRAMES_PER_SECOND, ObjectID, Real, Vec3D};
use crate::helpers::TheGameLogic;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::{CrushSquishTestType, Object};
use crate::path::PATHFIND_CELL_SIZE_F;

#[derive(Clone)]
struct CollisionObjectSnapshot {
    id: ObjectID,
    position: Coord3D,
    direction: (Real, Real),
    velocity: Vec3D,
    has_physics: bool,
    is_infantry: bool,
    is_vehicle: bool,
    is_dozer: bool,
    moving: bool,
    ground: bool,
    dead: bool,
    path_destination: Option<Coord3D>,
    frames_blocked: u32,
    formation_id: FormationID,
}

impl AIUpdateInterface {
    /// C++ AIUpdateInterface::processCollision – returns true if the physics
    /// collide should apply the force.  Determines blocking and stuck state.
    /// Ported from AIUpdate.cpp:1410.
    pub fn process_collision(&mut self, other_id: ObjectID) -> bool {
        if self.ignore_collisions_until > TheGameLogic::get_frame() || self.can_path_through_units {
            return false;
        }

        let Some(other_snapshot) = Self::other_collision_snapshot(other_id) else {
            return false;
        };
        if !self.is_doing_ground_movement() || !other_snapshot.ground {
            return false;
        }

        if self.is_moving {
            if self.blocked_by(other_id) {
                // AIUpdate.cpp:1436-1442 — panic bounces before blocked state.
                if self.owner_is_panicking_infantry() {
                    return true;
                }
                self.is_blocked = true;
                let max_speed = self.calculate_max_blocked_speed(other_id);
                if max_speed < self.cur_max_blocked_speed {
                    self.cur_max_blocked_speed = max_speed;
                }
                if self.blocked_frames == 0 {
                    self.blocked_frames = 1;
                }
                if !self.need_to_rotate() {
                    self.is_blocked_and_stuck = true;
                }
            }
        } else if self.is_ai_dead
            && self.owner_is_infantry()
            && self.other_can_squish_owner(other_id)
        {
            // AIUpdate.cpp:1528-1534 — dead infantry get pushed by crushers.
            return true;
        }

        false
    }

    fn owner_is_infantry(&self) -> bool {
        if dual_world_registry_unavailable() {
            return false;
        }
        OBJECT_REGISTRY
            .with_object(self.owner_object_id, |obj| obj.is_kind_of(KindOf::Infantry))
            .unwrap_or(false)
    }

    fn owner_is_panicking_infantry(&self) -> bool {
        if dual_world_registry_unavailable() {
            return false;
        }
        OBJECT_REGISTRY
            .with_object(self.owner_object_id, |obj| {
                if !obj.is_kind_of(KindOf::Infantry) {
                    return false;
                }
                obj.get_ai().and_then(|ai| {
                    ai.try_lock()
                        .ok()
                        .and_then(|guard| guard.get_current_state_id())
                }) == Some(AIStateType::Panic as u32)
            })
            .unwrap_or(false)
    }

    fn other_can_squish_owner(&self, other_id: ObjectID) -> bool {
        if dual_world_registry_unavailable() {
            return false;
        }
        OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner| {
                OBJECT_REGISTRY
                    .with_object(other_id, |other| {
                        other.can_crush_or_squish(owner, CrushSquishTestType::TestSquishOnly)
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    fn relative_angle(direction: (Real, Real), vector_to_target: (Real, Real)) -> Real {
        let facing_angle = direction.1.atan2(direction.0);
        let target_angle = vector_to_target.1.atan2(vector_to_target.0);
        normalize_relative_angle(target_angle - facing_angle)
    }

    fn physics_velocity(obj: &Object) -> (Vec3D, bool) {
        obj.get_physics()
            .and_then(|physics| physics.access().ok().map(|physics| physics.get_velocity()))
            .map(|velocity| (velocity, true))
            .unwrap_or((Vec3D::ZERO, false))
    }

    fn self_collision_snapshot(&self) -> Option<CollisionObjectSnapshot> {
        // Wave 282: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        OBJECT_REGISTRY.with_object(self.owner_object_id, |obj| {
            let (velocity, has_physics) = Self::physics_velocity(obj);
            CollisionObjectSnapshot {
                id: obj.get_id(),
                position: *obj.get_position(),
                direction: obj.get_unit_direction_vector_2d(),
                velocity,
                has_physics,
                is_infantry: obj.is_kind_of(KindOf::Infantry),
                is_vehicle: obj.is_kind_of(KindOf::Vehicle),
                is_dozer: obj.is_kind_of(KindOf::Dozer),
                moving: self.is_moving,
                ground: self.is_doing_ground_movement(),
                dead: self.is_ai_dead,
                path_destination: self.path.as_ref().and_then(|path| path.last().copied()),
                frames_blocked: self.blocked_frames,
                formation_id: obj.get_formation_id(),
            }
        })
    }

    fn other_collision_snapshot(other_id: ObjectID) -> Option<CollisionObjectSnapshot> {
        // Wave 282: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let (
            id,
            position,
            direction,
            velocity,
            has_physics,
            is_infantry,
            is_vehicle,
            is_dozer,
            formation_id,
            ai,
        ) = OBJECT_REGISTRY.with_object(other_id, |obj| {
            let (velocity, has_physics) = Self::physics_velocity(obj);
            Some((
                obj.get_id(),
                *obj.get_position(),
                obj.get_unit_direction_vector_2d(),
                velocity,
                has_physics,
                obj.is_kind_of(KindOf::Infantry),
                obj.is_kind_of(KindOf::Vehicle),
                obj.is_kind_of(KindOf::Dozer),
                obj.get_formation_id(),
                obj.get_ai_update_interface()?,
            ))
        })??;
        let ai = ai.lock().ok()?;
        Some(CollisionObjectSnapshot {
            id,
            position,
            direction,
            velocity,
            has_physics,
            is_infantry,
            is_vehicle,
            is_dozer,
            moving: ai.is_moving(),
            ground: ai.is_doing_ground_movement(),
            dead: ai.is_ai_in_dead_state(),
            path_destination: ai.get_path_destination(),
            frames_blocked: ai.get_num_frames_blocked(),
            formation_id,
        })
    }

    fn can_crush_or_squish(&self, other_id: ObjectID) -> bool {
        // Wave 282: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner| {
                OBJECT_REGISTRY
                    .with_object(other_id, |other| {
                        owner.can_crush_or_squish(other, CrushSquishTestType::TestCrushOrSquish)
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    fn has_higher_path_priority(
        &self,
        owner: &CollisionObjectSnapshot,
        other: &CollisionObjectSnapshot,
    ) -> bool {
        if owner.is_dozer && !other.is_dozer {
            return true;
        }
        if !owner.is_dozer && other.is_dozer {
            return false;
        }
        if owner.is_vehicle && other.is_infantry {
            return true;
        }
        if owner.is_infantry && other.is_vehicle {
            return false;
        }

        let dot = owner.direction.0 * other.direction.0 + owner.direction.1 * other.direction.1;
        if dot <= 0.0 {
            return owner.id < other.id;
        }

        let combined = (
            owner.direction.0 + other.direction.0,
            owner.direction.1 + other.direction.1,
        );
        let vector_to_other = (
            other.position.x - owner.position.x,
            other.position.y - owner.position.y,
        );
        let dot_product = combined.0 * vector_to_other.0 + combined.1 * vector_to_other.1;
        if dot_product > 0.0 {
            return false;
        }
        if dot_product < 0.0 {
            return true;
        }
        owner.id < other.id
    }

    /// C++ AIUpdateInterface::blockedBy – returns true if we are blocked by
    /// the other object.  Ported from AIUpdate.cpp:1272.
    pub fn blocked_by(&self, other_id: ObjectID) -> bool {
        if !self.is_moving || self.is_approach_path {
            return false;
        }
        let Some(owner) = self.self_collision_snapshot() else {
            return false;
        };
        let Some(other) = Self::other_collision_snapshot(other_id) else {
            return false;
        };

        if let Some(goal) = owner.path_destination {
            let dx = (goal.x - owner.position.x).abs();
            let dy = (goal.y - owner.position.y).abs();
            if dx < PATHFIND_CELL_SIZE_F && dy < PATHFIND_CELL_SIZE_F {
                return false;
            }
        }

        if self.can_crush_or_squish(other_id) || !other.ground {
            return false;
        }

        let dx = owner.position.x - other.position.x;
        let dy = owner.position.y - other.position.y;
        let cur_dist_sqr = dx * dx + dy * dy;

        let dot_dir = owner.direction.0 * other.direction.0 + owner.direction.1 * other.direction.1;
        if owner.is_infantry && other.is_infantry {
            return false;
        }

        let same_cell = PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F * 0.0001;
        if cur_dist_sqr < same_cell {
            return self.has_higher_path_priority(&owner, &other);
        }

        if owner.frames_blocked > LOGICFRAMES_PER_SECOND && dot_dir <= 0.0 {
            return false;
        }

        let vector_to_other = (
            other.position.x - owner.position.x,
            other.position.y - owner.position.y,
        );
        let collision_angle = Self::relative_angle(owner.direction, vector_to_other);
        let other_angle =
            Self::relative_angle(other.direction, (-vector_to_other.0, -vector_to_other.1));
        if collision_angle > std::f32::consts::PI / 2.0
            || collision_angle < -std::f32::consts::PI / 2.0
        {
            return false;
        }

        let mut angle_limit = std::f32::consts::PI / 4.0;
        if !other.moving {
            angle_limit *= 0.75;
        }
        if collision_angle > angle_limit || collision_angle < -angle_limit {
            if dot_dir <= 0.0 {
                return false;
            }
            if !other.moving || !(other_angle > angle_limit || other_angle < -angle_limit) {
                return false;
            }
            let adjusted_dx = dx + owner.direction.0 - other.direction.0;
            let adjusted_dy = dy + owner.direction.1 - other.direction.1;
            if !(cur_dist_sqr > adjusted_dx * adjusted_dx + adjusted_dy * adjusted_dy) {
                return false;
            }
            if self.has_higher_path_priority(&owner, &other) {
                return false;
            }
        }

        !other.dead
    }

    /// C++ AIUpdateInterface::calculateMaxBlockedSpeed – max speed we can have
    /// and not run into the blocking unit.  Ported from AIUpdate.cpp:1234.
    pub fn calculate_max_blocked_speed(&self, other_id: ObjectID) -> Real {
        let Some(owner) = self.self_collision_snapshot() else {
            return self.cur_max_blocked_speed;
        };
        let Some(other) = Self::other_collision_snapshot(other_id) else {
            return self.cur_max_blocked_speed;
        };

        let mut vector_to_other = (
            other.position.x - owner.position.x,
            other.position.y - owner.position.y,
        );
        let length =
            (vector_to_other.0 * vector_to_other.0 + vector_to_other.1 * vector_to_other.1).sqrt();
        if length > 0.0 {
            vector_to_other.0 /= length;
            vector_to_other.1 /= length;
        }

        let dot_product =
            vector_to_other.0 * other.direction.0 + vector_to_other.1 * other.direction.1;
        if dot_product < 0.0 {
            return 0.0;
        }
        if !other.has_physics {
            return self.cur_max_blocked_speed;
        }

        let mut other_velocity = other.velocity;
        other_velocity.z = 0.0;
        let away_speed = other_velocity.length() * dot_product;
        let towards_dot =
            vector_to_other.0 * owner.direction.0 + vector_to_other.1 * owner.direction.1;
        if towards_dot <= 0.0 {
            return self.cur_max_blocked_speed;
        }

        let mut max_speed = away_speed / towards_dot;
        if other.formation_id != FormationID::NONE && owner.formation_id == other.formation_id {
            max_speed *= 0.55;
        }
        max_speed.min(self.cur_max_blocked_speed)
    }

    /// C++ AIUpdateInterface::needToRotate – returns true if we need to rotate
    /// to point in our path's direction.  Ported from AIUpdate.cpp:1380.
    pub fn need_to_rotate(&self) -> bool {
        // Wave 282: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.waiting_for_path {
            return true;
        }
        let Some(path) = self.path.as_ref() else {
            return false;
        };
        let Some((position, orientation)) = OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner| {
                (*owner.get_position(), owner.get_orientation())
            })
        else {
            return false;
        };
        let Some(path_point) = path
            .iter()
            .copied()
            .find(|point| {
                let dx = point.x - position.x;
                let dy = point.y - position.y;
                dx * dx + dy * dy > f32::EPSILON
            })
            .or_else(|| path.last().copied())
        else {
            return false;
        };
        let delta = path_point - position;
        if delta.length_squared() < f32::EPSILON {
            return false;
        }
        let desired_angle = delta.y.atan2(delta.x);
        let delta_angle = normalize_relative_angle(desired_angle - orientation);
        delta_angle.abs() > (std::f32::consts::PI / 30.0)
    }
}
