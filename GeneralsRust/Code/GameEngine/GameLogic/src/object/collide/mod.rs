//! Collision system modules for game objects
//!
//! This module contains comprehensive collision handling implementations including:
//! - Collision geometry and detection (box, sphere, cylinder)
//! - Spatial partitioning for efficient queries
//! - Collision response (push, slide, crush, projectile hits)
//! - Crate collision behaviors
//! - Fire weapon collision
//! - Squish collision for crushing units
//!
//! The collision system matches C++ PartitionManager.cpp functionality

pub mod collision_response;
pub mod collision_system;
pub mod fire_weapon_collide;
pub mod partition_manager;
pub mod partition_shroud;
pub mod squish_collide;

pub(crate) use generals_sim::object::collision_geometry;

// Re-export key collision types for convenience
pub(crate) use collision_system::CollisionSystem;

use crate::common::{ GameError, ObjectId,
};
use crate::damage::{
    DamageType as EngineDamageType, DeathType as EngineDeathType,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex,};

pub use crate::common::Coord3D;

/// Damage types that can be applied to objects
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DamageType {
    // Add other damage types as needed
}

impl From<DamageType> for EngineDamageType {
    fn from(value: DamageType) -> Self {
        match value {
        }
    }
}

/// Death types for objects
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DeathType {
    // Add other death types as needed
}

impl From<DeathType> for EngineDeathType {
    fn from(value: DeathType) -> Self {
        match value {
        }
    }
}
