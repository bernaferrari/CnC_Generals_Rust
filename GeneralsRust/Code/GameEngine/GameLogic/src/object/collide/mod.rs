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
pub mod partition_coi;
pub mod partition_distance;
pub mod partition_manager;
pub mod partition_shroud;
pub mod squish_collide;

pub(crate) use generals_sim::object::collision_geometry;

// Re-export key collision types for convenience
pub(crate) use collision_system::CollisionSystem;
pub(crate) use partition_manager::PartitionManager;

use crate::common::{ GameError, ObjectId,
};
use crate::damage::{
    DamageType as EngineDamageType, DeathType as EngineDeathType,
};
use crate::object::Object;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

pub use crate::common::Coord3D;

/// Damage types that can be applied to objects
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DamageType {
    Crush,
    Explosion,
    Fire,
    // Add other damage types as needed
}

impl From<DamageType> for EngineDamageType {
    fn from(value: DamageType) -> Self {
        match value {
            DamageType::Crush => EngineDamageType::Crush,
            DamageType::Explosion => EngineDamageType::Explosion,
            DamageType::Fire => EngineDamageType::Flame,
        }
    }
}

/// Death types for objects
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DeathType {
    Crushed,
    Explosion,
    Normal,
    // Add other death types as needed
}

impl From<DeathType> for EngineDeathType {
    fn from(value: DeathType) -> Self {
        match value {
            DeathType::Crushed => EngineDeathType::Crushed,
            DeathType::Explosion => EngineDeathType::Exploded,
            DeathType::Normal => EngineDeathType::Normal,
        }
    }
}

/// Base collision module trait
pub(crate) trait CollideModule: Send + Sync {
}

/// Helper trait for legacy modules that still operate on concrete object IDs.
pub(crate) trait LegacyCollideAdapter: Send + Sync {
}

impl<T: LegacyCollideAdapter> CollideModule for T {






}

/// Game object trait - simplified interface for collision system
pub(crate) trait GameObject: Send + Sync {
}

impl GameObject for Arc<RwLock<Object>> {














}

impl<T: GameObject + ?Sized> GameObject for Box<T> {














}

/// Errors that can occur during collision processing
#[derive(Debug, Clone)]
pub(crate) enum CollisionError {
    InvalidObject(String),
    InvalidPosition(String),
    DamageApplicationFailed(String),
    AudioSystemError(String),
    PartitionManagerError(String),
}

impl std::fmt::Display for CollisionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CollisionError::InvalidObject(msg) => write!(f, "Invalid object: {}", msg),
            CollisionError::InvalidPosition(msg) => write!(f, "Invalid position: {}", msg),
            CollisionError::DamageApplicationFailed(msg) => {
                write!(f, "Damage application failed: {}", msg)
            }
            CollisionError::AudioSystemError(msg) => write!(f, "Audio system error: {}", msg),
            CollisionError::PartitionManagerError(msg) => {
                write!(f, "Partition manager error: {}", msg)
            }
        }
    }
}

impl std::error::Error for CollisionError {}

impl From<CollisionError> for GameError {
    fn from(err: CollisionError) -> Self {
        match err {
            CollisionError::InvalidObject(msg)
            | CollisionError::InvalidPosition(msg)
            | CollisionError::DamageApplicationFailed(msg)
            | CollisionError::AudioSystemError(msg)
            | CollisionError::PartitionManagerError(msg) => {
                GameError::ModuleError(format!("collision: {}", msg))
            }
        }
    }
}

/// Thread-safe collision manager for handling all collision events
pub(crate) struct CollisionManager {
    modules: Arc<Mutex<HashMap<ObjectId, Vec<Box<dyn CollideModule>>>>>,
}

impl CollisionManager {
    pub(crate) fn new() -> Self {
        Self {
            modules: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Default for CollisionManager {
    fn default() -> Self {
        Self::new()
    }
}

