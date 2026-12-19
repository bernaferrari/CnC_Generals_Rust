//! Physics Integration System
//!
//! This module provides physics simulation with collision responses:
//! - Rigid body dynamics
//! - Collision detection and response
//! - Constraint solving
//! - Force integration
//! - Ray casting for physics queries

mod constraints;
mod geometry;
mod narrow_phase;
mod ray_cast;
mod rigid_body;
mod types;
mod world;

#[cfg(test)]
mod tests;

pub use self::constraints::{Constraint, DistanceConstraint, HingeConstraint};
pub use self::rigid_body::{CollisionShape, PhysicsBodyId, RigidBody, RigidBodyDesc};
pub use self::types::{Collision, CollisionEvent, CollisionEventType, PhysicsStats, RayCastHit};
pub use self::world::PhysicsWorld;
