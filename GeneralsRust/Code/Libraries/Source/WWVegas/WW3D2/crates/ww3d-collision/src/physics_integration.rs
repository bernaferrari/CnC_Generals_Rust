//! Physics Integration System
//!
//! This module provides physics simulation with collision responses:
//! - Rigid body dynamics
//! - Collision detection and response
//! - Constraint solving
//! - Force integration
//! - Ray casting for physics queries

mod geometry;
mod rigid_body;
mod types;

#[cfg(test)]
mod tests;

pub use self::rigid_body::{CollisionShape, PhysicsBodyId, RigidBody, RigidBodyDesc};
pub use self::types::Collision;
