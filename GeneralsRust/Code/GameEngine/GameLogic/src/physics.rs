////////////////////////////////////////////////////////////////////////////////
//
//  (c) 2001-2003 Electronic Arts Inc.
//
////////////////////////////////////////////////////////////////////////////////

//! Minimal physics compatibility stub.
//!
//! Legacy simulation math, force/status helpers, ballistics, and unit tests
//! were retired. Preserves only the types, constant, trait, and no-op engine
//! surface referenced by `GameLogic` siblings and `tests/terrain_integration_test.rs`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, RwLock};

use crate::GameLogicResult;
use crate::common::{Bool, Coord3D, ObjectID, Real};

/// Gravitational acceleration constant (feet per second squared).
pub const GRAVITY: Real = -32.0;

/// Physics object types matching C++ physics behavior types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsType {
    None,
    Normal,
    Projectile,
    Aircraft,
    Bouncing,
    Naval,
    Hover,
}

/// Minimal physics state stub for `GameObjectInstance` and integration tests.
#[derive(Debug, Clone)]
pub struct PhysicsState {
    pub position: Coord3D,
    pub mass: Real,
    pub physics_type: PhysicsType,
    pub ground_height: Real,
    pub affected_by_gravity: Bool,
    pub enabled: Bool,
    pub terrain_slope: Real,
}

impl PhysicsState {
    /// Create a default physics state.
    pub fn new() -> Self {
        Self {
            position: Coord3D::new(0.0, 0.0, 0.0),
            mass: 1.0,
            physics_type: PhysicsType::None,
            ground_height: 0.0,
            affected_by_gravity: true,
            enabled: false,
            terrain_slope: 0.0,
        }
    }
}

impl Default for PhysicsState {
    fn default() -> Self {
        Self::new()
    }
}

/// Surface material types for collision/terrain queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceType {
    Ground,
    Water,
    Rock,
    Metal,
    Wood,
    Glass,
    Bridge,
    Cliff,
    Slope,
    Ice,
    Sand,
    Mud,
    Snow,
}

/// Terrain query interface implemented by `TerrainLogic` and `TerrainQueryWrapper`.
pub trait TerrainQuery: Send + Sync {
    fn get_ground_height(&self, x: Real, y: Real) -> Real;
    fn get_water_depth(&self, x: Real, y: Real) -> Real;
    fn get_terrain_slope(&self, x: Real, y: Real) -> Real;
    fn is_on_bridge(&self, pos: &Coord3D) -> (Bool, Real);
    fn is_cliff(&self, pos: &Coord3D) -> Bool;
    fn get_surface_type(&self, x: Real, y: Real) -> SurfaceType;
}

/// Minimal no-op physics engine stub retained for per-world stores and terrain integration.
pub struct PhysicsEngine {
    physics_objects: HashMap<ObjectID, Arc<RwLock<PhysicsState>>>,
    terrain_query: Option<Arc<dyn TerrainQuery>>,
}

impl fmt::Debug for PhysicsEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhysicsEngine")
            .field("physics_objects", &self.physics_objects.len())
            .field("terrain_query", &self.terrain_query.is_some())
            .finish()
    }
}

impl PhysicsEngine {
    /// Create a new no-op physics engine stub.
    pub fn new() -> Self {
        Self {
            physics_objects: HashMap::new(),
            terrain_query: None,
        }
    }

    /// Store the terrain query adapter for this engine.
    pub fn set_terrain_query(&mut self, terrain_query: Arc<dyn TerrainQuery>) {
        self.terrain_query = Some(terrain_query);
    }

    /// Record a physics state entry by object ID.
    pub fn add_object(&mut self, object_id: ObjectID, physics_state: PhysicsState) {
        self.physics_objects
            .insert(object_id, Arc::new(RwLock::new(physics_state)));
    }

    /// Retrieve a stored physics state by object ID.
    pub fn get_physics_state(&self, object_id: ObjectID) -> Option<Arc<RwLock<PhysicsState>>> {
        self.physics_objects.get(&object_id).cloned()
    }

    /// No-op physics tick.
    pub fn update(&mut self) -> GameLogicResult<()> {
        Ok(())
    }
}

impl Default for PhysicsEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Get the active world's physics engine handle.
pub fn get_physics_engine() -> Arc<RwLock<PhysicsEngine>> {
    Arc::clone(crate::system::engine_stores::active_services().physics())
}
