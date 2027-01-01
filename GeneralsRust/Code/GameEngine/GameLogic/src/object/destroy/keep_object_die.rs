//! KeepObjectDie - Destroy module that keeps the object in the world
//!
//! This module is used for objects like buildings that should remain visible after
//! destruction as rubble or wreckage. Instead of removing the object from the world,
//! it keeps it visible in a destroyed state.
//!
//! Original C++ location: GameLogic/Module/KeepObjectDie.h/.cpp
//! Original C++ Author: Kris Morness, November 2002
//! Rust conversion: 2025

use super::{DestroyModule, DestroyModuleData};
use crate::common::ObjectID;
use crate::modules::DestroyModuleInterface;
use crate::object::Object;
use std::any::Any;
use std::sync::{Arc, RwLock, Weak};

pub use generals_sim::object::die_module_data::KeepObjectDieModuleData;

impl crate::common::types::ModuleData for KeepObjectDieModuleData {}

impl DestroyModuleData for KeepObjectDieModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// KeepObjectDie - Keeps object in world after destruction
///
/// This module prevents the object from being removed from the game world when destroyed.
/// Instead, it remains visible in a destroyed state. This is commonly used for buildings
/// that should leave rubble after being destroyed.
///
/// (Matches C++ KeepObjectDie)
#[derive(Debug)]
pub struct KeepObjectDie;

impl KeepObjectDie {
    /// Create a new KeepObjectDie module
    /// (matches C++ KeepObjectDie constructor)
    pub fn new(_object: Arc<RwLock<Object>>, _module_data: Arc<KeepObjectDieModuleData>) -> Self {
        Self
    }

    /// Get module name
    pub fn get_module_name() -> &'static str {
        "KeepObjectDie"
    }
}

impl DestroyModule for KeepObjectDie {
    /// Called when object is being destroyed
    /// (matches C++ KeepObjectDie - does nothing, keeping object in world)
    fn on_destroy(&mut self, object: &mut Object) {
        // This module intentionally does nothing - it keeps the object in the world.
        // The object will remain visible as rubble/wreckage in its destroyed state.
        // This matches the C++ implementation which has an empty onDie() method.

        log::debug!(
            "KeepObjectDie: Object {} kept in world after destruction",
            object.get_id()
        );

        // NOTE: Unlike DestroyDie which calls TheGameLogic->destroyObject(),
        // this module keeps the object in the world. The object's visual state
        // should be updated elsewhere to show it as destroyed/damaged.
    }

    fn get_destroy_interface(&self) -> Option<&dyn DestroyModuleInterface> {
        // This module implements DestroyModuleInterface via the trait
        None
    }

    fn get_destroy_interface_mut(&mut self) -> Option<&mut dyn DestroyModuleInterface> {
        // This module implements DestroyModuleInterface via the trait
        None
    }
}

impl DestroyModuleInterface for KeepObjectDie {
    /// Called to perform destruction behavior
    /// (matches C++ DestroyModuleInterface::onDestroy)
    fn on_destroy(&mut self, object_id: crate::common::ObjectID) {
        // Keep object in world - don't remove it
        log::debug!(
            "KeepObjectDie: DestroyModuleInterface::on_destroy called for object {}",
            object_id
        );
        // The object stays in the world but in a destroyed state
        // Visual updates should be handled by other systems
    }
}
