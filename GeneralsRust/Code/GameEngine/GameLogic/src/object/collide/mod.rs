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

pub mod collide_module;
pub mod collision_response;
pub mod collision_system;
pub mod crate_collide;
pub mod fire_weapon_collide;
pub mod partition_coi;
pub mod partition_distance;
pub mod partition_filters;
pub mod partition_manager;
pub mod partition_shroud;
pub mod squish_collide;

pub use generals_sim::object::collision_geometry;

// Re-export key collision types for convenience
pub use collision_geometry::{
    CollideInfo, CollideLocAndNormal, GeometryInfo, GeometryType, collide_test_dispatch,
    collision_test,
};
pub use collision_response::{
    CollisionResponseConfig, CollisionResponseHandler, CollisionResponseType,
    TerrainCollisionHandler,
};
pub use collision_system::{
    CollisionSystem, CollisionSystemStatistics, with_collision_system,
    with_collision_system_mut,
};
pub use partition_manager::{
    CellCoord, FindPositionFlags, FindPositionOptions, PARTITION_CELL_SIZE, world_partition_manager,
    PartitionFilter, PartitionManager, PartitionStatistics, RANDOM_START_ANGLE, ValueOrThreat,
};

use crate::common::{
    Coord3DExt, GameError, INVALID_ID, ObjectId, ObjectStatusMaskType, ObjectStatusTypes, PlayerId,
    Relationship, VeterancyLevel,
};
use crate::damage::{
    DamageInfo as EngineDamageInfo, DamageType as EngineDamageType, DeathType as EngineDeathType,
};
use crate::object::Object;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

pub use crate::common::Coord3D;

/// Object status mask type for tracking unit states
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectStatusMask(pub u64);

impl ObjectStatusMask {
    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn from_status(status: ObjectStatusTypes) -> Self {
        Self(ObjectStatusMaskType::from_status(status).bits())
    }

    pub const fn from_mask(mask: ObjectStatusMaskType) -> Self {
        Self(mask.bits())
    }

    pub const fn bits(self) -> u64 {
        self.0
    }

    pub fn to_mask(self) -> ObjectStatusMaskType {
        ObjectStatusMaskType::from_bits_retain(self.0)
    }

    pub fn test_for_all(&self, mask: ObjectStatusMask) -> bool {
        (self.0 & mask.0) == mask.0
    }

    pub fn test_for_any(&self, mask: ObjectStatusMask) -> bool {
        (self.0 & mask.0) != 0
    }
}

/// Damage types that can be applied to objects
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DamageType {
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
pub enum DeathType {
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

/// Damage information structure
#[derive(Debug, Clone)]
pub struct DamageInfo {
    pub damage_type: DamageType,
    pub death_type: DeathType,
    pub source_id: ObjectId,
    pub amount: f32,
}

/// Base collision module trait
pub trait CollideModule: Send + Sync {
    /// Called when collision occurs
    fn on_collide(
        &mut self,
        other: Option<&dyn GameObject>,
        loc: &Coord3D,
        normal: &Coord3D,
    ) -> Result<(), CollisionError>;

    /// Check if this module would like to collide with another object
    fn would_like_to_collide_with(&self, other: &dyn GameObject) -> bool;

    /// Module-specific identification methods
    fn is_hijacked_vehicle_crate_collide(&self) -> bool {
        false
    }
    fn is_sabotage_building_crate_collide(&self) -> bool {
        false
    }
    fn is_car_bomb_crate_collide(&self) -> bool {
        false
    }
    fn is_railroad(&self) -> bool {
        false
    }
    fn is_salvage_crate_collide(&self) -> bool {
        false
    }
}

/// Helper trait for legacy modules that still operate on concrete object IDs.
pub trait LegacyCollideAdapter: Send + Sync {
    /// Legacy collision handler using the target object ID.
    fn legacy_on_collide(
        &mut self,
        other_id: ObjectId,
        loc: &Coord3D,
        normal: &Coord3D,
    ) -> Result<(), GameError>;

    /// Legacy collision predicate using the target object ID.
    fn legacy_would_like_to_collide_with(&self, other_id: ObjectId) -> Result<bool, GameError>;

    fn legacy_is_hijacked_vehicle_crate_collide(&self) -> bool {
        false
    }

    fn legacy_is_sabotage_building_crate_collide(&self) -> bool {
        false
    }

    fn legacy_is_car_bomb_crate_collide(&self) -> bool {
        false
    }

    fn legacy_is_railroad(&self) -> bool {
        false
    }

    fn legacy_is_salvage_crate_collide(&self) -> bool {
        false
    }
}

fn resolve_object_id(other: &dyn GameObject) -> Result<ObjectId, CollisionError> {
    let id = other.get_id();
    if id == INVALID_ID {
        return Err(CollisionError::InvalidObject(
            "GameObject did not expose a valid ObjectId".into(),
        ));
    }
    Ok(id)
}

fn resolve_object_handle(other: &dyn GameObject) -> Result<Arc<RwLock<Object>>, CollisionError> {
    other.as_object_handle().ok_or_else(|| {
        CollisionError::InvalidObject("GameObject did not expose an Object handle".into())
    })
}

impl<T: LegacyCollideAdapter> CollideModule for T {
    fn on_collide(
        &mut self,
        other: Option<&dyn GameObject>,
        loc: &Coord3D,
        normal: &Coord3D,
    ) -> Result<(), CollisionError> {
        let Some(other_obj) = other else {
            return Ok(());
        };

        let other_id = resolve_object_id(other_obj)?;
        self.legacy_on_collide(other_id, loc, normal)
            .map_err(|err| CollisionError::InvalidObject(err.to_string()))
    }

    fn would_like_to_collide_with(&self, other: &dyn GameObject) -> bool {
        match resolve_object_id(other) {
            Ok(other_id) => self
                .legacy_would_like_to_collide_with(other_id)
                .unwrap_or(false),
            Err(_) => false,
        }
    }

    fn is_hijacked_vehicle_crate_collide(&self) -> bool {
        self.legacy_is_hijacked_vehicle_crate_collide()
    }

    fn is_sabotage_building_crate_collide(&self) -> bool {
        self.legacy_is_sabotage_building_crate_collide()
    }

    fn is_car_bomb_crate_collide(&self) -> bool {
        self.legacy_is_car_bomb_crate_collide()
    }

    fn is_railroad(&self) -> bool {
        self.legacy_is_railroad()
    }

    fn is_salvage_crate_collide(&self) -> bool {
        self.legacy_is_salvage_crate_collide()
    }
}

/// Game object trait - simplified interface for collision system
pub trait GameObject: Send + Sync {
    fn get_id(&self) -> ObjectId;
    fn get_position(&self) -> Coord3D;
    fn get_orientation(&self) -> f32;
    fn get_controlling_player(&self) -> PlayerId;
    fn get_veterancy_level(&self) -> VeterancyLevel;
    fn get_relationship(&self, other: &dyn GameObject) -> Relationship;
    fn get_crusher_level(&self) -> u32;
    fn is_effectively_dead(&self) -> bool;
    fn is_significantly_above_terrain(&self) -> bool;
    fn is_using_airborne_locomotor(&self) -> bool;
    fn get_status_bits(&self) -> ObjectStatusMask;
    fn attempt_damage(&mut self, damage: &DamageInfo) -> Result<(), String>;
    fn set_undetected_defector(&mut self, value: bool);

    /// Set or clear status bits. Default implementation is a no-op so tests can opt-in.
    fn set_status(&self, _mask: ObjectStatusMask, _set: bool) {}

    /// Try to expose the backing `Object` handle when available.
    fn as_object_handle(&self) -> Option<Arc<RwLock<Object>>> {
        None
    }

    /// C++ `TheAudio` of the GameEngine that owns this Object.
    fn owning_audio(&self) -> Option<crate::helpers::TheAudio> {
        let handle = self.as_object_handle()?;
        let guard = handle.read().ok()?;
        crate::helpers::TheAudio::of_object(&guard)
    }
}

impl GameObject for Arc<RwLock<Object>> {
    fn get_id(&self) -> ObjectId {
        self.read().map(|obj| obj.get_id()).unwrap_or(INVALID_ID)
    }

    fn get_position(&self) -> Coord3D {
        self.read()
            .map(|obj| {
                let pos = obj.get_position();
                Coord3D::new(pos.x, pos.y, pos.z)
            })
            .unwrap_or(Coord3D::ZERO)
    }

    fn get_orientation(&self) -> f32 {
        self.read().map(|obj| obj.get_orientation()).unwrap_or(0.0)
    }

    fn get_controlling_player(&self) -> PlayerId {
        self.read()
            .ok()
            .and_then(|obj| obj.get_player_id())
            .unwrap_or(PlayerId::NEUTRAL)
    }

    fn get_veterancy_level(&self) -> VeterancyLevel {
        self.read()
            .map(|obj| obj.get_veterancy_level())
            .unwrap_or(VeterancyLevel::Regular)
    }

    fn get_relationship(&self, other: &dyn GameObject) -> Relationship {
        if let Some(other_handle) = other.as_object_handle() {
            if Arc::ptr_eq(&other_handle, self) {
                return Relationship::Allies;
            }
            if let (Ok(this_guard), Ok(other_guard)) = (self.read(), other_handle.read()) {
                return this_guard.relationship_to(&other_guard);
            }
        }
        Relationship::Neutral
    }

    fn get_crusher_level(&self) -> u32 {
        self.read().map(|obj| obj.get_crusher_level()).unwrap_or(0)
    }

    fn is_effectively_dead(&self) -> bool {
        self.read()
            .map(|obj| obj.is_effectively_dead())
            .unwrap_or(true)
    }

    fn is_significantly_above_terrain(&self) -> bool {
        self.read()
            .map(|obj| obj.is_significantly_above_terrain())
            .unwrap_or(false)
    }

    fn is_using_airborne_locomotor(&self) -> bool {
        self.read()
            .map(|obj| obj.is_using_airborne_locomotor())
            .unwrap_or(false)
    }

    fn get_status_bits(&self) -> ObjectStatusMask {
        self.read()
            .map(|obj| ObjectStatusMask(obj.get_status_bits().bits() as u64))
            .unwrap_or_else(|_| ObjectStatusMask::empty())
    }

    fn attempt_damage(&mut self, damage: &DamageInfo) -> Result<(), String> {
        match self.write() {
            Ok(mut obj) => {
                let mut packet = EngineDamageInfo::with_simple(
                    damage.amount,
                    damage.source_id,
                    EngineDamageType::from(damage.damage_type),
                    EngineDeathType::from(damage.death_type),
                );
                obj.attempt_damage(&mut packet)
                    .map_err(|err| err.to_string())
            }
            Err(_) => Err("Failed to lock object for damage processing".to_string()),
        }
    }

    fn set_undetected_defector(&mut self, value: bool) {
        if let Ok(mut obj) = self.write() {
            obj.set_undetected_defector(value);
        }
    }

    fn set_status(&self, mask: ObjectStatusMask, set: bool) {
        if let Ok(mut obj) = self.write() {
            let bitmask = ObjectStatusMaskType::from_bits_truncate(mask.0);
            obj.set_status(bitmask, set);
        }
    }

    fn as_object_handle(&self) -> Option<Arc<RwLock<Object>>> {
        Some(self.clone())
    }
}

impl<T: GameObject + ?Sized> GameObject for Box<T> {
    fn get_id(&self) -> ObjectId {
        (**self).get_id()
    }

    fn get_position(&self) -> Coord3D {
        (**self).get_position()
    }

    fn get_orientation(&self) -> f32 {
        (**self).get_orientation()
    }

    fn get_controlling_player(&self) -> PlayerId {
        (**self).get_controlling_player()
    }

    fn get_veterancy_level(&self) -> VeterancyLevel {
        (**self).get_veterancy_level()
    }

    fn get_relationship(&self, other: &dyn GameObject) -> Relationship {
        (**self).get_relationship(other)
    }

    fn get_crusher_level(&self) -> u32 {
        (**self).get_crusher_level()
    }

    fn is_effectively_dead(&self) -> bool {
        (**self).is_effectively_dead()
    }

    fn is_significantly_above_terrain(&self) -> bool {
        (**self).is_significantly_above_terrain()
    }

    fn is_using_airborne_locomotor(&self) -> bool {
        (**self).is_using_airborne_locomotor()
    }

    fn get_status_bits(&self) -> ObjectStatusMask {
        (**self).get_status_bits()
    }

    fn attempt_damage(&mut self, damage: &DamageInfo) -> Result<(), String> {
        (**self).attempt_damage(damage)
    }

    fn set_undetected_defector(&mut self, value: bool) {
        (**self).set_undetected_defector(value)
    }

    fn set_status(&self, mask: ObjectStatusMask, set: bool) {
        (**self).set_status(mask, set)
    }

    fn as_object_handle(&self) -> Option<Arc<RwLock<Object>>> {
        (**self).as_object_handle()
    }
}

/// Errors that can occur during collision processing
#[derive(Debug, Clone)]
pub enum CollisionError {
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

/// Receiving inputs for the mounted Physics callback during the contact pass.
pub(crate) struct AuthoredContactPhysics<'a> {
    pub frame: u32,
    pub world: &'a crate::system::engine_stores::WorldServices,
    pub awaken: &'a mut dyn FnMut(ObjectId, &crate::modules::UpdateModulePtr),
    pub handled_ground_contact: bool,
}

/// Thread-safe collision manager for handling all collision events
pub struct CollisionManager {
    modules: Arc<Mutex<HashMap<ObjectId, Vec<Box<dyn CollideModule>>>>>,
}

impl CollisionManager {
    pub fn new() -> Self {
        Self {
            modules: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn register_collide_module(
        &self,
        object_id: ObjectId,
        module: Box<dyn CollideModule>,
    ) -> Result<(), CollisionError> {
        let mut modules = self
            .modules
            .lock()
            .map_err(|e| CollisionError::InvalidObject(format!("Failed to acquire lock: {}", e)))?;

        modules
            .entry(object_id)
            .or_insert_with(Vec::new)
            .push(module);
        Ok(())
    }

    pub fn handle_collision(
        &self,
        object_id: ObjectId,
        other: Option<&dyn GameObject>,
        loc: &Coord3D,
        normal: &Coord3D,
    ) -> Result<(), CollisionError> {
        self.handle_collision_with_owner(object_id, None, other, loc, normal, None)
    }

    /// Dispatch a collision through the exact owner retained by the collision
    /// system's contact pass. The ID-based API remains for standalone callers.
    pub(crate) fn handle_collision_for_owner(
        &self,
        object_id: ObjectId,
        owner: &Arc<RwLock<Object>>,
        other: Option<&dyn GameObject>,
        loc: &Coord3D,
        normal: &Coord3D,
        physics: Option<&mut AuthoredContactPhysics<'_>>,
    ) -> Result<(), CollisionError> {
        self.handle_collision_with_owner(object_id, Some(owner), other, loc, normal, physics)
    }

    fn handle_collision_with_owner(
        &self,
        object_id: ObjectId,
        owner: Option<&Arc<RwLock<Object>>>,
        other: Option<&dyn GameObject>,
        loc: &Coord3D,
        normal: &Coord3D,
        physics: Option<&mut AuthoredContactPhysics<'_>>,
    ) -> Result<(), CollisionError> {
        // C++ Object::onCollide (Object.cpp:2369-2389) iterates every behavior
        // getCollide() — PhysicsBehaviorUpdate is one of those modules.
        dispatch_behavior_collides_for_owner(object_id, owner, other, physics);

        let mut modules = self
            .modules
            .lock()
            .map_err(|e| CollisionError::InvalidObject(format!("Failed to acquire lock: {}", e)))?;

        if let Some(object_modules) = modules.get_mut(&object_id) {
            let object_handle = owner
                .cloned()
                .or_else(|| crate::helpers::TheGameLogic::find_object_by_id(object_id));
            for module in object_modules.iter_mut() {
                if let Some(handle) = &object_handle {
                    if let Ok(obj_guard) = handle.read() {
                        if obj_guard.test_status(ObjectStatusTypes::NoCollisions) {
                            break;
                        }
                    }
                }
                module.on_collide(other, loc, normal)?;
            }
        }

        Ok(())
    }

    pub fn would_like_to_collide_with(
        &self,
        object_id: ObjectId,
        other: &dyn GameObject,
    ) -> Result<bool, CollisionError> {
        let modules = self
            .modules
            .lock()
            .map_err(|e| CollisionError::InvalidObject(format!("Failed to acquire lock: {}", e)))?;

        if let Some(object_modules) = modules.get(&object_id) {
            for module in object_modules.iter() {
                if module.would_like_to_collide_with(other) {
                    return Ok(true);
                }
            }
        }

        Ok(false)
    }

    pub fn would_like_to_collide_with_matching<F>(
        &self,
        object_id: ObjectId,
        other: &dyn GameObject,
        matcher: F,
    ) -> Result<bool, CollisionError>
    where
        F: Fn(&dyn CollideModule) -> bool,
    {
        let modules = self
            .modules
            .lock()
            .map_err(|e| CollisionError::InvalidObject(format!("Failed to acquire lock: {}", e)))?;

        if let Some(object_modules) = modules.get(&object_id) {
            for module in object_modules.iter() {
                if matcher(module.as_ref()) && module.would_like_to_collide_with(other) {
                    return Ok(true);
                }
            }
        }

        Ok(false)
    }

    pub fn unregister_object(&self, object_id: ObjectId) -> Result<(), CollisionError> {
        let mut modules = self
            .modules
            .lock()
            .map_err(|e| CollisionError::InvalidObject(format!("Failed to acquire lock: {}", e)))?;

        modules.remove(&object_id);
        Ok(())
    }
}

impl Default for CollisionManager {
    fn default() -> Self {
        Self::new()
    }
}

/// C++ Object.cpp:2369 — call CollideModuleInterface on each behavior module.
fn dispatch_behavior_collides_for_owner(
    object_id: ObjectId,
    owner: Option<&Arc<RwLock<Object>>>,
    other: Option<&dyn GameObject>,
    mut physics: Option<&mut AuthoredContactPhysics<'_>>,
) {
    let obj = owner
        .cloned()
        .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(object_id));
    let Some(obj) = obj else {
        return;
    };
    let Ok(guard) = obj.try_read() else {
        return;
    };
    if guard.test_status(ObjectStatusTypes::NoCollisions) {
        return;
    }
    let behaviors = guard.get_behavior_modules();
    drop(guard);
    let other_id = other.map(|o| o.get_id()).unwrap_or(INVALID_ID);
    let other_owner = physics.as_ref().and_then(|_| other?.as_object_handle());
    for mut behavior in behaviors {
        let obj = owner
            .cloned()
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(object_id));
        if let Some(obj) = obj {
            if let Ok(guard) = obj.try_read() {
                if guard.test_status(ObjectStatusTypes::NoCollisions) {
                    break;
                }
            }
        }
        if let (Some(physics), Some(owner), Some(other)) =
            (physics.as_deref_mut(), owner, other_owner.as_ref())
        {
            if behavior.ground_obstacle_contact(owner, other, physics) {
                physics.handled_ground_contact = true;
                continue;
            }
        }
        let Ok(mut module) = behavior.try_access() else {
            continue;
        };
        if let Some(collide) = module.get_collide() {
            collide.on_collision(object_id, other_id);
        }
    }
    if other_id != INVALID_ID {
        let obj = owner
            .cloned()
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(object_id));
        if let Some(obj) = obj {
            let contain = obj.try_read().ok().and_then(|guard| guard.get_contain());
            if let Some(contain) = contain {
                if let Ok(mut contain_guard) = contain.try_lock() {
                    let _ = contain_guard.on_collide_enter(other_id);
                }
            }
        }
    }
}

/// The published world's collide-module dispatch table.
pub fn world_collision_manager() -> Arc<CollisionManager> {
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().collision_manager)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_coord3d_operations() {
        let pos1 = Coord3D::new(1.0, 2.0, 3.0);
        let pos2 = Coord3D::new(4.0, 5.0, 6.0);

        assert_eq!(pos1.dot(pos2), 32.0);
        assert!((pos1.distance_to(&pos2) - 5.196).abs() < 0.01);
    }

    #[test]
    fn test_object_status_mask() {
        let mask1 = ObjectStatusMask(0b1010);
        let mask2 = ObjectStatusMask(0b1000);
        let mask3 = ObjectStatusMask(0b0010);

        assert!(mask1.test_for_any(mask2));
        assert!(mask1.test_for_any(mask3));
        assert!(mask1.test_for_all(mask2));
        assert!(mask1.test_for_all(mask3));
        assert!(!mask2.test_for_all(mask1));
    }

    #[test]
    fn test_collision_manager() {
        let manager = CollisionManager::new();

        // Test would require a mock CollideModule implementation
        // This is a basic structure test
        assert!(manager.modules.lock().is_ok());
    }
}
