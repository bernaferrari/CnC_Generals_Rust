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


use crate::common::{Bool, Coord3D, Real};

/// Physics object types matching C++ physics behavior types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PhysicsType {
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
pub(crate) struct PhysicsState {
    pub(crate) position: Coord3D,
    pub(crate) mass: Real,
    pub(crate) physics_type: PhysicsType,
    pub(crate) ground_height: Real,
    pub(crate) affected_by_gravity: Bool,
    pub(crate) enabled: Bool,
    pub(crate) terrain_slope: Real,
}

impl PhysicsState {
    /// Create a default physics state.
    pub(crate) fn new() -> Self {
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

