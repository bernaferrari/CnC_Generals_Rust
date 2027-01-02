//! Body Module base implementation for Zero Hour
//!
//! Provides the base functionality for object body modules, handling health,
//! damage, armor, and body states in a thread-safe manner.

use crate::common::{AsciiString, ObjectID};
pub(crate) use crate::common::BodyDamageType;
pub(crate) use crate::damage::DamageInfo;
pub(crate) use crate::damage::DamageInfoOutput;
pub(crate) use crate::damage::DamageType;
use crate::object::behavior::behavior_module::BehaviorModuleData;

/// Legacy alias retained for compatibility with existing modules/tests.
pub(crate) type ObjectId = ObjectID;

/// Configuration data for body modules
pub(crate) type BodyModuleData = BehaviorModuleData;

/// Result type for body operations
pub(crate) type BodyResult<T> = Result<T, BodyError>;

/// Errors that can occur in body operations
#[derive(Debug, Clone, thiserror::Error)]
pub(crate) enum BodyError {
    #[error("Invalid damage amount: {0}")]
    InvalidDamage(f32),
    #[error("Object already dead")]
    ObjectDead,
    #[error("Invalid object ID: {0}")]
    InvalidObjectId(ObjectID),
    #[error("Armor validation failed")]
    ArmorValidationFailed,
    #[error("Armor template '{0}' not found")]
    ArmorTemplateNotFound(AsciiString),
    #[error("Operation not supported for this body type")]
    OperationNotSupported,
}

/// Interface for body module operations
pub(crate) trait BodyModuleInterface: Send + Sync {

    /// Try to damage this object
    fn attempt_damage(&mut self, damage_info: &mut DamageInfo) -> BodyResult<()>;

    /// Apply damage with facts about the owner already borrowed by Object.
    /// This context is synchronous and transient; it is not part of DamageInfo
    /// or the Xfer format. Most body types do not need owner facts.
    #[doc(hidden)]
    fn attempt_damage_with_context(
        &mut self,
        damage_info: &mut DamageInfo,
        _context: &BodyDamageContext,
    ) -> BodyResult<()> {
        self.attempt_damage(damage_info)
    }

    /// Get current health
    fn get_health(&self) -> f32;

    /// Get maximum health
    fn get_max_health(&self) -> f32;

    /// Get damage state
    fn get_damage_state(&self) -> BodyDamageType;

    /// Get last damage info snapshot
    fn get_last_damage_info(&self) -> Option<DamageInfo>;

    /// Apply damage scalar
    fn apply_damage_scalar(&mut self, scalar: f32) -> BodyResult<()>;

    /// Get damage scalar
    fn get_damage_scalar(&self) -> f32;

    /// Internal health change (bypasses armor/fx)
    fn internal_change_health(&mut self, delta: f32) -> BodyResult<()>;
}

/// Actor facts the body can use while the damage caller holds Object guards.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BodyDamageContext {
    pub(crate) frame: u32,
}

