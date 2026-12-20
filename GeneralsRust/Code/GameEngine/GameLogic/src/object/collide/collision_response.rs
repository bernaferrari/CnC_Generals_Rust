//! Collision Response System (stubbed to match external signatures).

use super::collision_geometry::CollideLocAndNormal;
use super::{CollisionError, Coord3D, DamageType, GameObject};

/// Collision response type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollisionResponseType {
    /// No response (ghost objects)
    None,
    /// Push objects apart
    Push,
    /// Slide along obstacle surface
    Slide,
    /// Stop movement completely
    Block,
    /// Apply crush damage
    Crush,
    /// Projectile hit
    ProjectileHit,
}

/// Collision response configuration.
#[derive(Debug, Clone)]
pub struct CollisionResponseConfig {
    /// Response type to apply
    pub response_type: CollisionResponseType,
    /// Force multiplier for push responses
    pub push_force: f32,
    /// Sliding friction coefficient (0.0 = no friction, 1.0 = full friction)
    pub slide_friction: f32,
    /// Whether to apply damage on collision
    pub apply_damage: bool,
    /// Damage amount if applying damage
    pub damage_amount: f32,
    /// Damage type to apply
    pub damage_type: DamageType,
    /// Whether to trigger callbacks
    pub trigger_callbacks: bool,
}

impl Default for CollisionResponseConfig {
    fn default() -> Self {
        Self {
            response_type: CollisionResponseType::Push,
            push_force: 1.0,
            slide_friction: 0.5,
            apply_damage: false,
            damage_amount: 0.0,
            damage_type: DamageType::Crush,
            trigger_callbacks: true,
        }
    }
}

impl CollisionResponseConfig {
    /// Create config for blocking collision (structures).
    pub fn blocking() -> Self {
        Self {
            response_type: CollisionResponseType::Block,
            ..Default::default()
        }
    }

    /// Create config for crushing collision.
    pub fn crushing(damage: f32) -> Self {
        Self {
            response_type: CollisionResponseType::Crush,
            apply_damage: true,
            damage_amount: damage,
            damage_type: DamageType::Crush,
            ..Default::default()
        }
    }
}

/// Minimal no-op collision response handler matching the external surface.
pub struct CollisionResponseHandler;

impl CollisionResponseHandler {
    pub fn new() -> Self {
        Self
    }

    pub fn apply_response(
        &self,
        _obj_a: &mut dyn GameObject,
        _obj_b: &dyn GameObject,
        _cinfo: &CollideLocAndNormal,
        _config: Option<&CollisionResponseConfig>,
    ) -> Result<(), CollisionError> {
        Ok(())
    }

    pub fn calculate_reflection(&self, velocity: &Coord3D, _normal: &Coord3D) -> Coord3D {
        *velocity
    }
}

impl Default for CollisionResponseHandler {
    fn default() -> Self {
        Self::new()
    }
}

/// Minimal no-op terrain collision handler matching the external surface.
pub struct TerrainCollisionHandler;

impl TerrainCollisionHandler {
    pub fn new() -> Self {
        Self
    }

    pub fn set_world_bounds(&mut self, _min_corner: Coord3D, _max_corner: Coord3D) {}

    pub fn is_in_bounds(&self, _position: &Coord3D) -> bool {
        true
    }
}

impl Default for TerrainCollisionHandler {
    fn default() -> Self {
        Self::new()
    }
}
