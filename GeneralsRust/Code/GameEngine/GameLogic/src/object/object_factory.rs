//! Object Factory - Creates and manages the complete object hierarchy
//!
//! This factory is responsible for creating the appropriate object types
//! (Unit, Structure, Projectile, SimpleObject) based on templates and
//! managing their lifecycle according to the C++ implementation.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::common::{ ThingTemplate};
use crate::object::simple_object::SimpleObject;
use crate::object::structure::Structure;
use crate::object::unit::{Unit,};
use crate::object::{Object, ObjectID};
use crate::weapon::WeaponTemplate;
use game_engine::common::thing::module_factory::ModuleFactory;

#[path = "factory_ai.rs"]
pub(super) mod factory_ai;

/// Unified object wrapper that can hold any object type
pub(crate) enum GameObjectInstance {
    /// Owned by the factory registry (borrow via get_object / get_object_mut).
    Unit(Unit),
    /// Owned by the factory registry (borrow via get_object_mut).
    Structure(Structure),
    /// Owned by the factory registry (borrow via get_object_mut).
    SimpleObject(SimpleObject),
    /// Base entry retains its admitted object until factory retirement.
    BaseObject {
        object_id: ObjectID,
        base_object: Arc<RwLock<Object>>,
    },
    /// Projectile classification and exact owner survive canonical lookup retirement.
    Projectile {
        object_id: ObjectID,
        base_object: Arc<RwLock<Object>>,
    },
}

impl std::fmt::Debug for GameObjectInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GameObjectInstance::Unit(_) => f.write_str("GameObjectInstance::Unit(..)"),
            GameObjectInstance::Structure(_) => f.write_str("GameObjectInstance::Structure(..)"),
            GameObjectInstance::SimpleObject(_) => {
                f.write_str("GameObjectInstance::SimpleObject(..)")
            }
            GameObjectInstance::BaseObject { object_id, .. } => {
                write!(f, "GameObjectInstance::BaseObject({object_id})")
            }
            GameObjectInstance::Projectile { object_id, .. } => {
                write!(f, "GameObjectInstance::Projectile({object_id})")
            }
        }
    }
}

impl GameObjectInstance {
}

// Object creation flags (moved to generals_game_domain::primitives under
// hq-z1ahpj.1; re-exported so `gamelogic::object::object_factory::X` keeps
// resolving for logic-side users)

type ModuleCatalogSlot = Arc<parking_lot::Mutex<Option<ModuleFactory>>>;

/// Object Factory responsible for creating all game objects
#[derive(Default)]
pub(crate) struct ObjectFactory {
    /// Registry of all created objects
    object_registry: HashMap<ObjectID, GameObjectInstance>,

    /// Template cache for performance
    template_cache: HashMap<String, Arc<dyn ThingTemplate>>,

    /// Weapon template cache
    weapon_template_cache: HashMap<String, Arc<WeaponTemplate>>,

    /// Objects to be destroyed at end of frame
    destruction_queue: Vec<ObjectID>,

    /// Creation statistics
    total_objects_created: u32,
    total_objects_destroyed: u32,

    /// Memory pool statistics
    pool_stats: HashMap<ObjectType, PoolStats>,

    /// A world always supplies its own slot, even before catalog publication.
    /// Only a standalone harness starts without a slot.
    module_factory_slot: Option<ModuleCatalogSlot>,
}

impl std::fmt::Debug for ObjectFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectFactory")
            .field("objects", &self.object_registry.len())
            .field("total_objects_created", &self.total_objects_created)
            .field("total_objects_destroyed", &self.total_objects_destroyed)
            .finish_non_exhaustive()
    }
}

/// Memory pool statistics
#[derive(Debug, Clone, Default)]
pub(crate) struct PoolStats {
    pub(crate) allocated: u32,
    pub(crate) in_use: u32,
    pub(crate) peak_usage: u32,
}

impl ObjectFactory {
    /// Standalone construction is inert. Register compatibility constructors
    /// only if this harness actually needs its own catalog.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn with_module_factory_slot(slot: ModuleCatalogSlot) -> Self {
        Self {
            module_factory_slot: Some(slot),
            ..Self::default()
        }
    }

    // Private helper methods
}

/// Object type enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ObjectType {
    BaseObject,
    Unit,
    Structure,
    Projectile,
    SimpleObject,
}

impl std::fmt::Display for ObjectType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::BaseObject => "BaseObject",
            Self::Unit => "Unit",
            Self::Structure => "Structure",
            Self::Projectile => "Projectile",
            Self::SimpleObject => "SimpleObject",
        })
    }
}

