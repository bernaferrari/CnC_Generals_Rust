////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Object Manager - Comprehensive object creation, management, and lifecycle
//!
//! This module provides the complete object management system for Command & Conquer Generals Zero Hour,
//! handling object creation, destruction, templates, and factory patterns.
//!
//! The object manager includes:
//! - Object factory for creating instances from templates
//! - Object lifecycle management (creation, update, destruction)
//! - Template system for object definitions
//! - Behavior and module system integration
//! - Spatial partitioning for efficient queries
//! - Save/load support for persistent objects
//!
//! Author: Converted from C++ ThingFactory and Object management systems

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, RwLock};
use std::time::SystemTime;

use crate::common::{
    AsciiString, Bool, Coord3D, Matrix3D, ObjectID, ObjectScriptStatusBits,
    ObjectStatusMaskType, Real, ThingTemplate, UnsignedInt,
};
use crate::object::Object;
use crate::physics::PhysicsState;
use crate::team::Team;

/// Complete object implementation with all systems - matches C++ Object class exactly
pub(crate) struct GameObjectInstance {
    /// Canonical admitted object, retained until this manager removes it.
    base_object: Arc<RwLock<Object>>,
    object_id: ObjectID,

    /// Object template used for creation
    pub(crate) template: Option<Arc<dyn ThingTemplate>>,

    /// Object status bits
    pub(crate) status_bits: ObjectStatusMaskType,

    /// Script status bits
    pub(crate) script_status: HashMap<ObjectScriptStatusBits, Bool>,

    /// Object transform matrix
    pub(crate) transform: Matrix3D,

    /// Cached position for fast access
    pub(crate) cached_position: Coord3D,

    /// Current health and maximum health
    pub(crate) current_health: Real,
    pub(crate) max_health: Real,

    /// Experience and veterancy
    pub(crate) experience: Real,
    pub(crate) veterancy_level: u32,

    /// Physics state for movement and collision
    pub(crate) physics: Option<PhysicsState>,

    /// Object creation timestamp
    pub(crate) creation_time: SystemTime,

    /// Last update frame
    pub(crate) last_update_frame: UnsignedInt,

    /// Whether object is scheduled for destruction
    pub(crate) pending_destruction: Bool,

    /// Custom object data
    pub(crate) custom_data: HashMap<AsciiString, Box<dyn Any + Send + Sync>>,
}

impl fmt::Debug for GameObjectInstance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let id = self.object_id;
        f.debug_struct("GameObjectInstance")
            .field("id", &id)
            .field(
                "template",
                &self.template.as_ref().map(|t| t.get_name().clone()),
            )
            .finish()
    }
}

impl GameObjectInstance {
    /// Borrow the canonical object retained by this instance.
    pub(crate) fn base_object(&self) -> Option<Arc<RwLock<Object>>> {
        Some(Arc::clone(&self.base_object))
    }

    /// Borrow the canonical object retained by this instance.
    pub(crate) fn base(&self) -> Arc<RwLock<Object>> {
        Arc::clone(&self.base_object)
    }

    /// Retrieve behavior modules for this object (delegates to base Object).
    pub(crate) fn get_behavior_modules(&self) -> Vec<crate::object::BehaviorInterfaceHandle> {
        self.base()
            .read()
            .map(|base| base.get_behavior_modules())
            .unwrap_or_default()
    }

    /// Get owning team
    pub(crate) fn get_team(&self) -> Option<Arc<RwLock<Team>>> {
        let object = self.base_object()?;

        object.read().ok()?.get_team()
    }

    // ============================================================================
    // AI INTERFACE METHODS
    // ============================================================================

    // ============================================================================
    // PLAYER OWNERSHIP METHODS
    // ============================================================================
}

// Implement AI command interface for objects

/// Spatial partitioning for efficient object queries - matches C++ PartitionManager
#[derive(Debug)]
pub(crate) struct SpatialPartition {
    /// Grid cells containing object lists
    grid: HashMap<(i32, i32), Vec<ObjectID>>,

    /// Object-to-cell lookup for fast removal/movement
    object_cells: HashMap<ObjectID, (i32, i32)>,

    /// Latest known object positions (world coordinates)
    object_positions: HashMap<ObjectID, Coord3D>,

    /// Grid cell size
    cell_size: Real,
}

impl SpatialPartition {
    pub(crate) fn new(cell_size: Real, _world_min: Coord3D, _world_max: Coord3D) -> Self {
        Self {
            grid: HashMap::new(),
            object_cells: HashMap::new(),
            object_positions: HashMap::new(),
            cell_size,
        }
    }

    /// Add object to spatial partition
    pub(crate) fn add_object(&mut self, object_id: ObjectID, position: Coord3D) {
        let cell = self.position_to_cell(position);

        // Remove from old cell if it exists
        if let Some(old_cell) = self.object_cells.get(&object_id)
            && let Some(objects) = self.grid.get_mut(old_cell) {
                objects.retain(|&id| id != object_id);
            }

        // Add to new cell
        self.grid
            .entry(cell)
            .or_default()
            .push(object_id);
        self.object_cells.insert(object_id, cell);
        self.object_positions.insert(object_id, position);
    }

    /// Find objects within radius of position
    pub(crate) fn find_objects_in_radius(&self, center: Coord3D, radius: Real) -> Vec<ObjectID> {
        let mut result = Vec::new();
        let radius_squared = radius * radius;

        // Calculate cell range to check
        let min_cell =
            self.position_to_cell([center[0] - radius, center[1] - radius, center[2]].into());
        let max_cell =
            self.position_to_cell([center[0] + radius, center[1] + radius, center[2]].into());

        // Check all cells in range
        for x in min_cell.0..=max_cell.0 {
            for y in min_cell.1..=max_cell.1 {
                if let Some(objects) = self.grid.get(&(x, y)) {
                    for &object_id in objects {
                        let Some(pos) = self.object_positions.get(&object_id) else {
                            continue;
                        };

                        // Generals radius queries are typically 2D (X/Y plane), with Z treated as height.
                        let dx = pos.x - center.x;
                        let dy = pos.y - center.y;
                        if dx * dx + dy * dy <= radius_squared {
                            result.push(object_id);
                        }
                    }
                }
            }
        }

        result
    }

    /// Convert world position to grid cell
    fn position_to_cell(&self, position: Coord3D) -> (i32, i32) {
        let x = (position[0] / self.cell_size).floor() as i32;
        let y = (position[1] / self.cell_size).floor() as i32;
        (x, y)
    }
}

/// Per-object entry: owned instance with interior mutability (no Arc sharing).
#[derive(Debug)]
pub(crate) struct ObjectEntry {
    /// THREAD: slots are reachable as `&self` through the global
    /// `THE_OBJECT_MANAGER` Arc, whose clones escape to GameClient and script
    /// callers; the Mutex is what keeps the shared manager `Sync`.
    inner: Mutex<GameObjectInstance>,
}

impl ObjectEntry {

    pub(crate) fn read(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, GameObjectInstance>> {
        self.inner.lock()
    }

    pub(crate) fn write(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, GameObjectInstance>> {
        self.inner.lock()
    }
}

/// Complete object manager - integrates all systems
#[derive(Debug)]
pub(crate) struct ObjectManager {
    /// Object factory for creating instances. World-owned managers share this
    /// handle with their WorldLogicManagers bundle; standalone managers own a
    /// detached factory handle.
    factory: Arc<RwLock<crate::object::object_factory::ObjectFactory>>,

    /// All active objects
    objects: HashMap<ObjectID, ObjectEntry>,

    /// Objects pending destruction
    destroy_queue: Vec<ObjectID>,

    /// Spatial partitioning for queries
    spatial_partition: SpatialPartition,

    /// Next object ID to allocate

    /// Object update order
    update_order: Vec<ObjectID>,

    /// Manager enabled/disabled
    enabled: Bool,
}

impl ObjectManager {

    pub(crate) fn new() -> Self {
        Self::with_object_factory(Arc::new(RwLock::new(
            crate::object::object_factory::ObjectFactory::new(),
        )))
    }

    /// Construct the manager around its receiving object factory. The factory
    /// remains shared with the owning world's manager bundle, so native and
    /// compatibility creation observe one construction registry.
    pub(crate) fn with_object_factory(
        factory: Arc<RwLock<crate::object::object_factory::ObjectFactory>>,
    ) -> Self {
        Self {
            factory,
            objects: HashMap::new(),
            destroy_queue: Vec::new(),
            spatial_partition: SpatialPartition::new(
                100.0,
                [-5000.0, -5000.0, -1000.0].into(),
                [5000.0, 5000.0, 1000.0].into(),
            ),
            update_order: Vec::new(),
            enabled: true,
        }
    }

    /// Get object by ID
    /// Lock slot by ID (prefer `with_object` / `with_object_mut`).
    pub(crate) fn get_object(&self, object_id: ObjectID) -> Option<&ObjectEntry> {
        self.objects.get(&object_id)
    }

    /// Iterate alive objects by direct instance borrow.
    pub(crate) fn for_each_object_instance<F>(&self, mut f: F)
    where
        F: FnMut(ObjectID, &GameObjectInstance),
    {
        for &id in &self.update_order {
            if let Some(slot) = self.objects.get(&id)
                && let Ok(guard) = slot.read() {
                    f(id, &guard);
                }
        }
    }

    /// Find objects within radius
    pub(crate) fn find_objects_in_radius(&self, center: Coord3D, radius: Real) -> Vec<ObjectID> {
        self.spatial_partition
            .find_objects_in_radius(center, radius)
    }

    /// Update spatial partition entry for a single object.
    pub(crate) fn update_object_position(&mut self, object_id: ObjectID, position: Coord3D) {
        self.spatial_partition.add_object(object_id, position);
    }

    /// Find objects owned by a specific player
    ///
    /// Filters objects based on team ownership and returns object IDs owned by the player.
    /// Thread-safe - works with read locks only.
    ///
    /// # Arguments
    ///
    /// * `player_id` - Player index (0-7)
    ///
    /// # Returns
    ///
    /// Vector of object IDs owned by this player
    ///
    /// # Implementation Note
    ///
    /// This is a core method for visibility system integration. It identifies which units
    /// belong to a player so the ShroudManager can aggregate their vision.
    ///
    /// Faithful to C++: Checks `object->team->controlling_player` relationship
    pub(crate) fn get_objects_owned_by_player(&self, player_id: UnsignedInt) -> Vec<ObjectID> {
        let mut owned_objects = Vec::new();

        self.for_each_object_instance(|obj_id, obj_guard| {
            if let Some(team_arc) = obj_guard.get_team()
                && let Ok(team_guard) = team_arc.read()
                    && let Some(controlling_player) = team_guard.get_controlling_player_id()
                        && controlling_player == player_id {
                            owned_objects.push(obj_id);
                        }
        });

        owned_objects
    }
}

impl Default for ObjectManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Get reference to global object manager
pub(crate) fn get_object_manager() -> Arc<RwLock<ObjectManager>> {
    Arc::clone(crate::system::engine_stores::active_services().objects())
}

