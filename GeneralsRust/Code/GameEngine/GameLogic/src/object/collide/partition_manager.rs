//! Partition Manager for Spatial Queries
//!
//! This module provides spatial partitioning for efficient collision detection
//! and object queries. Objects are organized into cells for fast proximity testing.
//!
//! Matches C++ PartitionManager.cpp spatial partitioning system

use super::collision_geometry::{
    CollideInfo, CollideLocAndNormal, GeometryInfo, collide_test_dispatch,
};
use super::{CollisionError, Coord3D, GameObject, ObjectId};
use crate::common::{PlayerMaskType, Relationship};
use crate::object::registry::OBJECT_REGISTRY;
use crate::terrain::get_terrain_logic;
use game_engine::common::discrete_circle::DiscreteCircle;
use game_engine::common::fast_hash::FxHashSet;
use std::collections::{HashMap, HashSet, VecDeque};
use std::f32::consts::PI;
use std::sync::{Arc, RwLock};

// ---------------------------------------------------------------------------
// Constants matching C++ PartitionManager.cpp
// ---------------------------------------------------------------------------

/// Spacing between concentric rings in the find-position search.
/// Matches C++ `static Real ringSpacing = 5.0f;`
const RING_SPACING: f32 = 5.0;

/// Sentinel value indicating the start angle should be randomised.
/// Matches C++ `RANDOM_START_ANGLE = -99999.9f`
pub const RANDOM_START_ANGLE: f32 = -99999.9;

/// Very large distance constant. Matches C++ `HUGE_DIST` (`PartitionManager.h:45`).
const HUGE_DIST: f32 = 1_000_000.0;

// ---------------------------------------------------------------------------
// FindPositionFlags  (C++ FindPositionFlags / FPF_*)
// ---------------------------------------------------------------------------

bitflags::bitflags! {
    /// Flags that control behaviour of `find_position_around` / `try_position`.
    /// Matches C++ `FindPositionFlags` enum.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct FindPositionFlags: u32 {
        const NONE                                        = 0x00000000;
        const IGNORE_WATER                                = 0x00000001;
        const WATER_ONLY                                  = 0x00000002;
        const IGNORE_ALL_OBJECTS                          = 0x00000004;
        const IGNORE_ALLY_OR_NEUTRAL_UNITS                = 0x00000008;
        const IGNORE_ALLY_OR_NEUTRAL_STRUCTURES           = 0x00000010;
        const IGNORE_ENEMY_UNITS                          = 0x00000020;
        const IGNORE_ENEMY_STRUCTURES                     = 0x00000040;
        const USE_HIGHEST_LAYER                           = 0x00000080;
        const CLEAR_CELLS_ONLY                            = 0x00000100;
    }
}

impl Default for FindPositionFlags {
    fn default() -> Self {
        Self::NONE
    }
}

// ---------------------------------------------------------------------------
// FindPositionOptions  (C++ FindPositionOptions struct)
// ---------------------------------------------------------------------------

/// Options that control position-finding queries.
/// Matches C++ `FindPositionOptions` struct.
#[derive(Debug, Clone)]
pub struct FindPositionOptions {
    pub flags: FindPositionFlags,
    pub min_radius: f32,
    pub max_radius: f32,
    pub start_angle: f32,
    pub max_z_delta: f32,
    pub ignore_object: Option<ObjectId>,
    pub source_to_path_to_dest: Option<ObjectId>,
    pub relationship_object: Option<ObjectId>,
}

impl Default for FindPositionOptions {
    fn default() -> Self {
        Self {
            flags: FindPositionFlags::NONE,
            min_radius: 0.0,
            max_radius: 0.0,
            start_angle: RANDOM_START_ANGLE,
            max_z_delta: 1e10,
            ignore_object: None,
            source_to_path_to_dest: None,
            relationship_object: None,
        }
    }
}

// ---------------------------------------------------------------------------
// ValueOrThreat  (C++ ValueOrThreat enum)
// ---------------------------------------------------------------------------

/// Determines whether value queries look at cash or threat.
/// Matches C++ `ValueOrThreat` enum.
/// Owned by `generals_sim::shroud`; re-exported here for existing callers.
pub use generals_sim::shroud::ValueOrThreat;

// ---------------------------------------------------------------------------
// Cell value data for threat/cash queries (C++ CellValueProcParms analogue)
// ---------------------------------------------------------------------------

/// Parameters used internally by `get_nearest_group_with_value`.
struct CellValueQuery {
    value_required: i32,
    greater_than: bool,
    value_type: ValueOrThreat,
    allowed_player_mask: u32,
}

// ---------------------------------------------------------------------------
// Terrain extreme data for `estimate_terrain_extremes_along_line`
// ---------------------------------------------------------------------------

struct TerrainExtremeAccum {
    min_z: Option<f32>,
    max_z: Option<f32>,
    min_z_pos: Option<(f32, f32)>,
    max_z_pos: Option<(f32, f32)>,
    is_valid: bool,
}

/// Size of each partition cell in world units.
/// Matches C++ `TheGlobalData->m_partitionCellSize` from GameData.ini (`PartitionCellSize = 40.0`).
pub const PARTITION_CELL_SIZE: f32 = 40.0;

/// Maximum number of players in the game.
/// Matches C++ `MAX_PLAYER_COUNT` from GameCommon.h.
const MAX_PLAYER_COUNT: usize = 16;

/// Maximum objects per cell before subdivision warning
const MAX_OBJECTS_PER_CELL: usize = 64;

/// Partition cell coordinates
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellCoord {
    pub x: i32,
    pub y: i32,
}

impl CellCoord {
    /// C++ `worldToCell` (PartitionManager.h:1506-1510).
    pub fn from_world_pos(pos: &Coord3D) -> Self {
        super::partition_coi::world_to_cell(pos.x, pos.y)
    }

    /// Get neighboring cells (including this one)
    pub fn neighbors(&self) -> Vec<CellCoord> {
        let mut neighbors = Vec::with_capacity(9);
        for dx in -1..=1 {
            for dy in -1..=1 {
                neighbors.push(CellCoord {
                    x: self.x + dx,
                    y: self.y + dy,
                });
            }
        }
        neighbors
    }

    /// Cells whose footprints can be within the query distance.
    /// C++ `calcMinRadius` / `calcRadiusVec` includes touching neighbors even
    /// in radius zero. DiscreteCircle is for threat/value rasterization;
    /// using it here misses candidates across a cell boundary.
    pub fn cells_in_radius(&self, radius: f32) -> Vec<CellCoord> {
        self.iter_cells_in_radius(radius).collect()
    }

    fn iter_cells_in_radius(self, radius: f32) -> impl Iterator<Item = CellCoord> {
        let cell_radius = super::partition_coi::world_to_cell_dist(radius.max(0.0));
        let extent = cell_radius + 1;
        let radius_squared = i64::from(cell_radius) * i64::from(cell_radius);
        (-extent..=extent).flat_map(move |dy| {
            (-extent..=extent).filter_map(move |dx| {
                // Equivalent to C++'s minimum of the16 corner distances.
                // Cell widths cancel; touching footprints have zero gap.
                let gap_x = i64::from((dx.abs() - 1).max(0));
                let gap_y = i64::from((dy.abs() - 1).max(0));
                (gap_x * gap_x + gap_y * gap_y <= radius_squared).then(|| CellCoord {
                    x: self.x + dx,
                    y: self.y + dy,
                })
            })
        })
    }
}

/// Partition cell containing objects and per-player threat/cash values.
/// Matches C++ `PartitionManager::PartitionCell`.
#[derive(Debug)]
struct PartitionCell {
    objects: Vec<ObjectId>,
    dirty: bool,
    threat_value: [u32; MAX_PLAYER_COUNT],
    cash_value: [u32; MAX_PLAYER_COUNT],
}

impl PartitionCell {
    fn new() -> Self {
        Self {
            objects: Vec::new(),
            dirty: false,
            threat_value: [0u32; MAX_PLAYER_COUNT],
            cash_value: [0u32; MAX_PLAYER_COUNT],
        }
    }

    fn add(&mut self, id: ObjectId) {
        if !self.objects.contains(&id) { self.objects.insert(0, id); }
        self.dirty = true;
    }

    fn remove(&mut self, id: ObjectId) -> bool {
        let Some(index) = self.objects.iter().position(|candidate| *candidate == id) else { return false; };
        self.objects.remove(index);
        self.dirty = true;
        true
    }

    #[allow(dead_code)]
    fn contains(&self, id: ObjectId) -> bool {
        self.objects.contains(&id)
    }

    fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    fn len(&self) -> usize {
        self.objects.len()
    }

    fn get_threat_value(&self, player_index: usize) -> u32 {
        self.threat_value.get(player_index).copied().unwrap_or(0)
    }

    fn get_cash_value(&self, player_index: usize) -> u32 {
        self.cash_value.get(player_index).copied().unwrap_or(0)
    }

    fn add_threat_value(&mut self, player_index: usize, amount: u32) {
        if player_index < MAX_PLAYER_COUNT {
            self.threat_value[player_index] =
                self.threat_value[player_index].saturating_add(amount);
        }
    }

    fn remove_threat_value(&mut self, player_index: usize, amount: u32) {
        if player_index < MAX_PLAYER_COUNT {
            self.threat_value[player_index] =
                self.threat_value[player_index].saturating_sub(amount);
        }
    }

    fn add_cash_value(&mut self, player_index: usize, amount: u32) {
        if player_index < MAX_PLAYER_COUNT {
            self.cash_value[player_index] = self.cash_value[player_index].saturating_add(amount);
        }
    }

    fn remove_cash_value(&mut self, player_index: usize, amount: u32) {
        if player_index < MAX_PLAYER_COUNT {
            self.cash_value[player_index] = self.cash_value[player_index].saturating_sub(amount);
        }
    }
}

/// Object registration in partition system
struct PartitionObject {
    #[allow(dead_code)]
    id: ObjectId,
    position: Coord3D,
    geometry: GeometryInfo,
    cell: CellCoord,
    cells: Vec<CellCoord>,
    angle: f32,
    /// C++ `PartitionData::m_lastCell` (PartitionManager.cpp:2054-2062):
    /// center cell at the previous `friend_updateCellsTouched`. `None` until
    /// the first update, mirroring the C++ NULL initial value — so the first
    /// position sync fires `onPartitionCellChange` (the map-start initial
    /// look) just like C++.
    shroud_last_cell: Option<CellCoord>,
}

/// Partition filter trait for object queries
/// Matches C++ PartitionFilter interface
pub trait PartitionFilter: Send + Sync {
    /// Return true if object should be included in results
    fn allow(&self, object: &dyn GameObject) -> bool;

    /// Debug name for profiling
    fn debug_name(&self) -> &'static str {
        "PartitionFilter"
    }
}

/// Spatial partition manager
/// Matches C++ PartitionManager in PartitionManager.cpp
pub struct PartitionManager {
    /// Spatial grid of cells
    cells: HashMap<CellCoord, PartitionCell>,
    /// Object registry mapping ID to partition data
    objects: HashMap<ObjectId, PartitionObject>,
    /// Full shape replacements have no COIs until the next partition update.
    dirty_geometry: Vec<PartitionObject>,
    /// Contact list for collision detection
    contact_list: Vec<(ObjectId, ObjectId)>,
    /// Reused membership scratch for pairs that can share several cells.
    contact_pairs_seen: FxHashSet<(ObjectId, ObjectId)>,
    /// C++ storeFoggedCells keyed by `(player_index, store_to_fog)`.
    /// C++ PartitionCell shroud levels on the 40wu grid.
    pub(crate) shroud: super::partition_shroud::PartitionShroudGrid,
    /// C++ `m_updatedSinceLastReset`.
    updated_since_last_reset: bool,
    /// Objects whose center partition cell changed since the last drain.
    /// C++ fires `obj->onPartitionCellChange()` inline from
    /// `PartitionData::friend_updateCellsTouched`
    /// (PartitionManager.cpp:2052-2062); here the caller drains and runs
    /// `handle_partition_cell_maintenance` without object guards held.
    cell_changed_events: Vec<ObjectId>,
    /// Host-side centre-point object index and ghost (`PartitionData`) links
    /// that used to live in a second per-`GameLogic` manager.
    pub(crate) host: crate::system::game_logic::HostObjectIndex,
}

impl PartitionManager {
    pub fn new() -> Self {
        Self {
            cells: HashMap::new(),
            objects: HashMap::new(),
            dirty_geometry: Vec::new(),
            contact_list: Vec::new(),
            contact_pairs_seen: FxHashSet::default(),
            shroud: super::partition_shroud::PartitionShroudGrid::new(),
            updated_since_last_reset: false,
            cell_changed_events: Vec::new(),
            host: crate::system::game_logic::HostObjectIndex::new(),
        }
    }

    pub fn updated_since_last_reset(&self) -> bool {
        self.updated_since_last_reset
    }

    pub fn mark_updated_since_last_reset(&mut self) {
        self.updated_since_last_reset = true;
    }

    pub(crate) fn reset_updated_since_last_reset(&mut self) {
        self.updated_since_last_reset = false;
    }

    /// Count an object's COI footprint from this world's shroud grid.
    pub(crate) fn count_shroud_cells(
        &self,
        player_index: i32,
        cells: impl IntoIterator<Item = (i32, i32)>,
    ) -> super::partition_shroud::PartitionCellShroudCounts {
        self.shroud.count_cells(player_index, cells)
    }

    pub fn add_looker(&mut self, player_index: i32, x: i32, y: i32) {
        self.shroud.add_looker(player_index, x, y);
    }

    pub fn remove_looker(&mut self, player_index: i32, x: i32, y: i32) {
        self.shroud.remove_looker(player_index, x, y);
    }

    pub fn object_coi_cells(&self, id: ObjectId) -> Option<&[CellCoord]> {
        self.objects.get(&id).map(|obj| obj.cells.as_slice()).or_else(|| {
            // New PartitionData has zero COIs until the dirty list drains.
            // A shroud observer must not rasterize the new shape early.
            self.dirty_geometry.iter().any(|obj| obj.id == id).then_some(&[])
        })
    }

    pub fn has_known_shroud_cell(&self, x: i32, y: i32) -> bool {
        self.shroud.has_known_cell(x, y)
    }

    pub fn shutdown(&mut self) {
        self.clear();
    }

    pub fn register_ghost_object(
        &mut self,
        id: ObjectId,
        position: Coord3D,
        geometry: GeometryInfo,
    ) -> Result<(), CollisionError> {
        self.register_object_oriented(id, position, geometry, 0.0)
    }

    pub fn unregister_ghost_object(&mut self, id: ObjectId) -> Result<(), CollisionError> {
        self.unregister_object(id)
    }
    pub fn register_object(
        &mut self,
        id: ObjectId,
        position: Coord3D,
        geometry: GeometryInfo,
    ) -> Result<(), CollisionError> {
        self.register_object_oriented(id, position, geometry, 0.0)?;
        self.cell_changed_events.push(id);
        Ok(())
    }

    pub fn register_object_oriented(
        &mut self,
        id: ObjectId,
        position: Coord3D,
        geometry: GeometryInfo,
        angle: f32,
    ) -> Result<(), CollisionError> {
        drop(self.take_dirty_geometry(id));
        let cells = super::partition_coi::cells_touched_for_geometry(
            position.x, position.y, &geometry, angle,
        );
        // C++ m_lastCell is worldToCell(position), not the first COI cell.
        let cell = CellCoord::from_world_pos(&position);
        self.insert_partition_object(PartitionObject {
            id,
            position,
            geometry,
            cell,
            cells,
            angle,
            shroud_last_cell: Some(cell),
        });
        Ok(())
    }

    fn insert_partition_object(&mut self, object: PartitionObject) {
        for &cell in &object.cells {
            self.cells
                .entry(cell)
                .or_insert_with(PartitionCell::new)
                .add(object.id);
        }
        self.objects.insert(object.id, object);
    }

    fn remove_partition_object(&mut self, id: ObjectId) -> Option<PartitionObject> {
        let object = self.objects.remove(&id)?;
        for &cell in &object.cells {
            if let Some(bucket) = self.cells.get_mut(&cell) {
                bucket.remove(id);
                if bucket.is_empty() {
                    self.cells.remove(&cell);
                }
            }
        }
        Some(object)
    }

    fn take_dirty_geometry(&mut self, id: ObjectId) -> Option<PartitionObject> {
        let index = self.dirty_geometry.iter().position(|obj| obj.id == id)?;
        Some(self.dirty_geometry.remove(index))
    }

    pub(crate) fn rekey_restored_birth(
        &mut self,
        provisional: ObjectId,
        saved: ObjectId,
        ghosts: &mut crate::object::W3DGhostObjectManager,
    ) -> Result<(), &'static str> {
        self.check_restored_birth_identity(saved)?;
        self.host.rekey_restored_birth(provisional, saved, ghosts);
        if let Some(mut object) = self.objects.remove(&provisional) {
            for cell in &object.cells {
                if let Some(bucket) = self.cells.get_mut(cell) {
                    if let Some(id) = bucket.objects.iter_mut().find(|id| **id == provisional) {
                        *id = saved;
                    }
                }
            }
            object.id = saved;
            self.objects.insert(saved, object);
        }
        if let Some(object) = self
            .dirty_geometry
            .iter_mut()
            .find(|object| object.id == provisional)
        {
            object.id = saved;
        }
        for event in &mut self.cell_changed_events {
            if *event == provisional {
                *event = saved;
            }
        }
        Ok(())
    }

    pub(crate) fn check_restored_birth_identity(&self, saved: ObjectId) -> Result<(), &'static str> {
        if self.objects.contains_key(&saved)
            || self.dirty_geometry.iter().any(|object| object.id == saved)
            || self.host.contains_object(saved)
        {
            return Err("saved identity already exists in the receiving partition");
        }
        Ok(())
    }

    /// Object.cpp:746–760 replaces the registration, then
    /// PartitionManager.cpp:2204–2237 puts the new footprint on the dirty list.
    pub(crate) fn replace_object_geometry(
        &mut self,
        id: ObjectId,
        position: Coord3D,
        geometry: GeometryInfo,
        angle: f32,
    ) -> bool {
        let Some(mut object) = self
            .remove_partition_object(id)
            .or_else(|| self.take_dirty_geometry(id))
        else {
            return false;
        };
        object.position = position;
        object.angle = angle;
        object.geometry = geometry;
        object.cells = Vec::new();
        object.shroud_last_cell = None;
        self.dirty_geometry.push(object);
        true
    }

    /// PartitionManager.cpp:2703–2725 drains the newest dirty registration
    /// first. Contact callbacks can queue more work for the next update.
    pub(crate) fn update_dirty_geometry(&mut self) {
        while let Some(mut object) = self.dirty_geometry.pop() {
            object.cell = CellCoord::from_world_pos(&object.position);
            object.cells = super::partition_coi::cells_touched_for_geometry(
                object.position.x,
                object.position.y,
                &object.geometry,
                object.angle,
            );
            object.shroud_last_cell = Some(object.cell);
            self.cell_changed_events.push(object.id);
            self.insert_partition_object(object);
        }
    }

    pub fn unregister_object(&mut self, id: ObjectId) -> Result<(), CollisionError> {
        let _ = self.remove_partition_object(id);
        drop(self.take_dirty_geometry(id));
        Ok(())
    }

    pub fn update_object_position(
        &mut self,
        id: ObjectId,
        new_position: Coord3D,
    ) -> Result<(), CollisionError> {
        let angle = match self.objects.get(&id) {
            Some(obj) => obj.angle,
            None => {
                if let Some(object) = self.dirty_geometry.iter_mut().find(|obj| obj.id == id) {
                    object.position = new_position;
                }
                return Ok(());
            }
        };
        self.update_object_pose(id, new_position, angle)
    }

    pub fn update_object_pose(
        &mut self,
        id: ObjectId,
        new_position: Coord3D,
        angle: f32,
    ) -> Result<(), CollisionError> {
        let Some(mut object) = self.remove_partition_object(id) else {
            if let Some(object) = self.dirty_geometry.iter_mut().find(|obj| obj.id == id) {
                object.position = new_position;
                object.angle = angle;
            }
            return Ok(());
        };
        // The footprint raster depends only on XY, geometry and angle. Keep
        // the existing bucket reinsertion order even when reusing its cells.
        if object.position.x.to_bits() != new_position.x.to_bits()
            || object.position.y.to_bits() != new_position.y.to_bits()
            || object.angle.to_bits() != angle.to_bits()
        {
            drop(std::mem::take(&mut object.cells));
            object.cells = super::partition_coi::cells_touched_for_geometry(
                new_position.x,
                new_position.y,
                &object.geometry,
                angle,
            );
        }
        let previous_cell = object.shroud_last_cell;
        object.position = new_position;
        object.angle = angle;
        object.cell = CellCoord::from_world_pos(&new_position);
        object.shroud_last_cell = Some(object.cell);
        let cell_changed = previous_cell != object.shroud_last_cell;
        self.insert_partition_object(object);
        if cell_changed {
            self.cell_changed_events.push(id);
        }
        Ok(())
    }
    /// Drain the ids whose center partition cell changed since the last
    /// drain. The caller runs `Object::handle_partition_cell_maintenance`
    /// (C++ `Object::onPartitionCellChange`) for each — deferred so no
    /// object read guard is held while the object is mutably borrowed.
    pub fn take_cell_changed_events(&mut self) -> Vec<ObjectId> {
        std::mem::take(&mut self.cell_changed_events)
    }
    pub fn find_objects_in_radius(
        &self,
        center: &Coord3D,
        radius: f32,
        filters: &[Box<dyn PartitionFilter>],
    ) -> Vec<ObjectId> {
        self.find_objects_in_radius_dc(
            center,
            radius,
            filters,
            super::partition_distance::DistanceCalculationType::FromCenter2D,
        )
    }

    /// IDs in the footprint of a nearby query before distance and shape
    /// filtering. An object that touches several cells may occur repeatedly.
    pub(crate) fn collision_candidates_near(
        &self,
        center: &Coord3D,
        radius: f32,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        CellCoord::from_world_pos(center)
            .iter_cells_in_radius(radius)
            .filter_map(|cell| self.cells.get(&cell))
            .flat_map(|cell| cell.objects.iter().copied())
    }

    pub fn find_objects_in_radius_dc(
        &self,
        center: &Coord3D,
        radius: f32,
        filters: &[Box<dyn PartitionFilter>],
        dc: super::partition_distance::DistanceCalculationType,
    ) -> Vec<ObjectId> {
        let center_cell = CellCoord::from_world_pos(center);
        let cells_to_check = center_cell.cells_in_radius(radius);
        let mut results = Vec::new();
        for cell_coord in cells_to_check {
            let Some(cell) = self.cells.get(&cell_coord) else {
                continue;
            };
            for &obj_id in &cell.objects {
                let Some(partition_obj) = self.objects.get(&obj_id) else {
                    continue;
                };
                if !super::partition_distance::within_radius(
                    center,
                    &partition_obj.position,
                    &partition_obj.geometry,
                    radius,
                    dc,
                ) {
                    continue;
                }
                if filters.is_empty() {
                    results.push(obj_id);
                    continue;
                }
                let Some(handle) = OBJECT_REGISTRY.get_object(obj_id) else {
                    continue;
                };
                if filters.iter().all(|filter| filter.allow(&handle)) {
                    results.push(obj_id);
                }
            }
        }
        results.sort_unstable();
        results.dedup();
        results
    }

    pub fn find_closest_objects(
        &self,
        center: &Coord3D,
        max_count: usize,
        max_radius: f32,
        filters: &[Box<dyn PartitionFilter>],
    ) -> Vec<(ObjectId, f32)> {
        let dc = super::partition_distance::DistanceCalculationType::FromCenter2D;
        let mut candidates: Vec<(ObjectId, f32)> = self
            .find_objects_in_radius_dc(center, max_radius, filters, dc)
            .into_iter()
            .filter_map(|id| {
                self.objects.get(&id).map(|obj| {
                    let dist = super::partition_distance::distance_from_position(
                        center,
                        &obj.position,
                        &obj.geometry,
                        dc,
                    );
                    (id, dist)
                })
            })
            .collect();
        candidates.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        candidates.truncate(max_count);
        candidates
    }

    /// Iterate objects in a rectangular region
    pub fn iterate_objects_in_rect(
        &self,
        min_corner: &Coord3D,
        max_corner: &Coord3D,
    ) -> Vec<ObjectId> {
        let min_cell = CellCoord::from_world_pos(min_corner);
        let max_cell = CellCoord::from_world_pos(max_corner);

        let mut results = Vec::new();

        for x in min_cell.x..=max_cell.x {
            for y in min_cell.y..=max_cell.y {
                let cell_coord = CellCoord { x, y };
                if let Some(cell) = self.cells.get(&cell_coord) {
                    for &obj_id in &cell.objects {
                        if let Some(partition_obj) = self.objects.get(&obj_id) {
                            // Check if actually in bounds
                            if partition_obj.position.x >= min_corner.x
                                && partition_obj.position.x <= max_corner.x
                                && partition_obj.position.y >= min_corner.y
                                && partition_obj.position.y <= max_corner.y
                            {
                                results.push(obj_id);
                            }
                        }
                    }
                }
            }
        }

        results
    }

    /// Test collision between two objects
    pub fn test_collision_between(
        &self,
        id_a: ObjectId,
        id_b: ObjectId,
    ) -> Result<bool, CollisionError> {
        let obj_a = self.objects.get(&id_a).ok_or_else(|| {
            CollisionError::PartitionManagerError(format!("Object {} not found", id_a))
        })?;

        let obj_b = self.objects.get(&id_b).ok_or_else(|| {
            CollisionError::PartitionManagerError(format!("Object {} not found", id_b))
        })?;
        let info_a = CollideInfo::new(obj_a.position, obj_a.geometry, obj_a.angle);
        let info_b = CollideInfo::new(obj_b.position, obj_b.geometry, obj_b.angle);

        Ok(super::collision_geometry::collision_test(
            &info_a, &info_b, None,
        ))
    }

    pub fn get_object_info(&self, id: ObjectId) -> Option<(Coord3D, GeometryInfo)> {
        self.objects
            .get(&id)
            .map(|obj| (obj.position, obj.geometry))
    }

    pub fn get_object_pose(&self, id: ObjectId) -> Option<(Coord3D, GeometryInfo, f32)> {
        self.objects
            .get(&id)
            .map(|obj| (obj.position, obj.geometry, obj.angle))
    }

    /// Build contact list of potentially colliding objects
    /// Matches C++ PartitionManager collision detection
    pub fn build_contact_list(&mut self) {
        self.update_dirty_geometry();
        self.contact_list.clear();
        self.contact_pairs_seen.clear();
        for cell in self.cells.values() {
            for (i, &id_a) in cell.objects.iter().enumerate() {
                for &id_b in &cell.objects[i + 1..] {
                    let (Some(obj_a), Some(obj_b)) =
                        (self.objects.get(&id_a), self.objects.get(&id_b))
                    else {
                        continue;
                    };
                    // PartitionManager.cpp:2354–2361 deduplicates both sides
                    // without changing the first encounter's orientation.
                    if obj_a.cells.len() > 1 && obj_b.cells.len() > 1 {
                        let pair = (id_a.min(id_b), id_a.max(id_b));
                        if !self.contact_pairs_seen.insert(pair) {
                            continue;
                        }
                    }
                    let max_radius = obj_a.geometry.get_bounding_circle_radius()
                        + obj_b.geometry.get_bounding_circle_radius();
                    let dx = obj_a.position.x - obj_b.position.x;
                    let dy = obj_a.position.y - obj_b.position.y;
                    if dx * dx + dy * dy <= max_radius * max_radius {
                        self.contact_list.push((id_a, id_b));
                    }
                }
            }
        }
    }

    /// Get the contact list
    pub fn get_contact_list(&self) -> &[(ObjectId, ObjectId)] {
        &self.contact_list
    }

    /// Get object count
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Get cell count
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// Get statistics for debugging
    pub fn get_statistics(&self) -> PartitionStatistics {
        let mut max_objects_per_cell = 0;
        let mut total_objects_in_cells = 0;
        let mut overcrowded_cells = 0;

        for cell in self.cells.values() {
            let count = cell.len();
            max_objects_per_cell = max_objects_per_cell.max(count);
            total_objects_in_cells += count;

            if count > MAX_OBJECTS_PER_CELL {
                overcrowded_cells += 1;
            }
        }

        let avg_objects_per_cell = if !self.cells.is_empty() {
            total_objects_in_cells as f32 / self.cells.len() as f32
        } else {
            0.0
        };

        PartitionStatistics {
            total_objects: self.objects.len(),
            total_cells: self.cells.len(),
            max_objects_per_cell,
            avg_objects_per_cell,
            overcrowded_cells,
            contact_pairs: self.contact_list.len(),
        }
    }

    // ===================================================================
    //  Advanced query methods ported from C++ PartitionManager.cpp
    // ===================================================================

    // ------------------------------------------------------------------
    // 1. find_position_around  (C++ PartitionManager::findPositionAround)
    // ------------------------------------------------------------------

    /// Search for a valid placement position around `center` within the
    /// radii specified in `options`.  Tries concentric rings expanding
    /// outward, sampling points on each ring at increasing angular
    /// density.  Returns `Some(pos)` on the first accepted point or
    /// `None` if no legal position exists.
    ///
    /// Matches C++ `PartitionManager::findPositionAround`.
    pub fn find_position_around(
        &self,
        center: &Coord3D,
        options: &FindPositionOptions,
    ) -> Option<Coord3D> {
        // If the center is off the map (scripted setup), just return it.
        if let Ok(terrain) = get_terrain_logic().read() {
            let extent = terrain.get_maximum_pathfind_extent();
            if center.x < extent.lo.x
                || center.x > extent.hi.x
                || center.y < extent.lo.y
                || center.y > extent.hi.y
            {
                return Some(*center);
            }
        }

        // Sanity -- FPF_IGNORE_WATER and FPF_WATER_ONLY are mutually exclusive.
        debug_assert!(
            !(options.flags.contains(FindPositionFlags::IGNORE_WATER)
                && options.flags.contains(FindPositionFlags::WATER_ONLY)),
            "FPF_IGNORE_WATER and FPF_WATER_ONLY are mutually exclusive"
        );

        // Pick a start angle (random or user-supplied).
        let start_angle = if (options.start_angle - RANDOM_START_ANGLE).abs() < 0.1 {
            // Pseudo-random angle using a simple hash of the position.
            let bits = center.x.to_bits() ^ center.y.to_bits();
            (bits as f32 / u32::MAX as f32) * 2.0 * PI
        } else {
            options.start_angle
        };

        let two_pi = 2.0 * PI;

        // Search from min_radius to max_radius in RING_SPACING increments.
        let mut dist = options.min_radius;
        while dist <= options.max_radius {
            // Angular spacing depends on ring size so larger rings are denser.
            let angle_spacing = if (dist - options.min_radius).abs() < 1e-4 {
                two_pi
            } else {
                (RING_SPACING / (dist + 1.0)) * (two_pi / 6.0)
            };

            let samples = (two_pi / angle_spacing / 2.0).ceil() as i32;

            for i in 0..samples {
                // Try one side
                if let Some(pos) = self.try_position(
                    center,
                    dist,
                    start_angle + angle_spacing * i as f32,
                    options,
                ) {
                    return Some(pos);
                }
                // Try the other side (skip duplicate at i==0)
                if i != 0 {
                    if let Some(pos) = self.try_position(
                        center,
                        dist,
                        start_angle - angle_spacing * i as f32,
                        options,
                    ) {
                        return Some(pos);
                    }
                }
            }

            dist += RING_SPACING;
        }

        None
    }

    // ------------------------------------------------------------------
    // 2. try_position  (C++ PartitionManager::tryPosition)
    // ------------------------------------------------------------------

    /// Test whether a specific (distance, angle) offset from `center`
    /// yields a valid placement.  Checks terrain height delta, cliffs,
    /// water, impassable cells, and overlapping objects depending on
    /// `options.flags`.  Returns `Some(pos)` if valid, `None` otherwise.
    ///
    /// Matches C++ `PartitionManager::tryPosition`.
    fn try_position(
        &self,
        center: &Coord3D,
        dist: f32,
        angle: f32,
        options: &FindPositionOptions,
    ) -> Option<Coord3D> {
        let cos_a = angle.cos();
        let sin_a = angle.sin();
        let mut pos = Coord3D::new(dist * cos_a + center.x, dist * sin_a + center.y, 0.0);

        // Query terrain for height.
        let terrain_owner_handle = get_terrain_logic();
        let terrain = terrain_owner_handle.read().ok()?;
        let use_highest = options.flags.contains(FindPositionFlags::USE_HIGHEST_LAYER);
        pos.z = terrain.get_ground_height(pos.x, pos.y, None);

        // Z-delta check
        if (pos.z - center.z).abs() > options.max_z_delta {
            return None;
        }

        // Cliff check (ground layer only)
        if terrain.is_cliff_cell(pos.x, pos.y) && !use_highest {
            return None;
        }

        // Impassable cell check
        {
            // The C++ uses pathfinding cells (PATHFIND_CELL_SIZE) which are
            // separate from partition cells.  We approximate the check by
            // querying the terrain's ground height -- if the height is
            // wildly out of range or the position is underwater, treat it
            // as impassable.  A full implementation would consult the
            // AI pathfinder's cell grid.
            let _ = &terrain; // used above
        }
        // Impassable / CLEAR_CELLS_ONLY: C++ floors to PATHFIND_CELL_SIZE.
        {
            use generals_sim::pathfinding::PathfindCellType;
            use crate::ai::the_ai;
            let cell_size = crate::path::PATHFIND_CELL_SIZE_F;
            let snapped = Coord3D::new(
                (pos.x / cell_size).floor() * cell_size,
                (pos.y / cell_size).floor() * cell_size,
                pos.z,
            );
            let snapped_pf = crate::common::Coord3D::new(snapped.x, snapped.y, snapped.z);
            let ai_store = the_ai();
            let cell_type = ai_store.read().ok().and_then(|ai| {
                ai.pathfinder().and_then(|pf| {
                    pf.read()
                        .ok()
                        .and_then(|pf| pf.get_cell_type_at(&snapped_pf))
                })
            });
            if cell_type == Some(PathfindCellType::Impassable)
                || cell_type.is_none()
                    && options.flags.contains(FindPositionFlags::CLEAR_CELLS_ONLY)
            {
                if cell_type == Some(PathfindCellType::Impassable) {
                    return None;
                }
            }
            if options.flags.contains(FindPositionFlags::CLEAR_CELLS_ONLY)
                && cell_type != Some(PathfindCellType::Clear)
            {
                return None;
            }
        }

        // Object overlap checks
        if !options
            .flags
            .contains(FindPositionFlags::IGNORE_ALL_OBJECTS)
        {
            // C++ PartitionManager.cpp:3759-3762 — probe the position with a
            // small sphere geometry (radius 5) and iterate potential
            // collisions. iteratePotentialCollisions (:3605-3625) queries
            // FROM_BOUNDINGSPHERE_2D at 1.1x the probe's bounding sphere
            // radius (~5.5) measured from each object's boundary, so large
            // objects are candidates whenever their edge is close.
            let probe_geometry = GeometryInfo::new_sphere(5.0, true);
            let query_dist = probe_geometry.get_bounding_sphere_radius() * 1.1;
            let nearby = self.find_objects_in_radius_dc(
                &pos,
                query_dist,
                &[],
                super::partition_distance::DistanceCalculationType::FromBoundingSphere2D,
            );

            for &obj_id in &nearby {
                // Skip ignored object
                if options.ignore_object == Some(obj_id) {
                    continue;
                }
                // Skip source object (it will path to this position)
                if options.source_to_path_to_dest == Some(obj_id) {
                    continue;
                }

                // Relationship-based filtering
                if let Some(rel_id) = options.relationship_object {
                    if let Some((is_enemy, is_ally_or_neutral, is_unit, is_structure)) =
                        OBJECT_REGISTRY
                            .with_object(rel_id, |rel_guard| {
                                OBJECT_REGISTRY.with_object(obj_id, |other_guard| {
                                    let relationship = rel_guard.relationship_to(other_guard);
                                    let is_enemy = relationship == Relationship::Enemies;
                                    let is_ally_or_neutral = !is_enemy;
                                    let is_unit = other_guard
                                        .is_kind_of(crate::common::KindOf::Infantry)
                                        || other_guard.is_kind_of(crate::common::KindOf::Vehicle);
                                    let is_structure =
                                        other_guard.is_kind_of(crate::common::KindOf::Structure);
                                    (is_enemy, is_ally_or_neutral, is_unit, is_structure)
                                })
                            })
                            .flatten()
                    {
                        if options
                            .flags
                            .contains(FindPositionFlags::IGNORE_ALLY_OR_NEUTRAL_UNITS)
                            && is_ally_or_neutral
                            && is_unit
                        {
                            continue;
                        }
                        if options
                            .flags
                            .contains(FindPositionFlags::IGNORE_ALLY_OR_NEUTRAL_STRUCTURES)
                            && is_ally_or_neutral
                            && is_structure
                        {
                            continue;
                        }
                        if options
                            .flags
                            .contains(FindPositionFlags::IGNORE_ENEMY_UNITS)
                            && is_enemy
                            && is_unit
                        {
                            continue;
                        }
                        if options
                            .flags
                            .contains(FindPositionFlags::IGNORE_ENEMY_STRUCTURES)
                            && is_enemy
                            && is_structure
                        {
                            continue;
                        }
                    }
                } else {
                    // No relationship object -- we cannot determine
                    // alliances, so only skip the explicitly ignored
                    // objects.  If any non-ignored object is nearby we
                    // conservatively reject the position.
                }

                // If we reach here, reject only on a real collision:
                // C++ PartitionFilterWouldCollide::allow (:5149-5177) — a
                // one-sided z-overlap precheck, then the exact oriented
                // geometry-vs-geometry test from the C++ dispatch table.
                if let Some(pobj) = self.objects.get(&obj_id) {
                    let this_info = CollideInfo::new(pos, probe_geometry, 0.0);
                    let that_info = CollideInfo::new(pobj.position, pobj.geometry, pobj.angle);
                    let z_overlaps = this_info.position.z
                        + probe_geometry.get_max_height_above_position()
                        >= that_info.position.z
                        && this_info.position.z
                            <= that_info.position.z
                                + pobj.geometry.get_max_height_above_position();
                    if z_overlaps
                        && collide_test_dispatch(
                            probe_geometry.get_geom_type(),
                            pobj.geometry.get_geom_type(),
                            &this_info,
                            &that_info,
                            None,
                        )
                    {
                        return None;
                    }
                }
            }
        }

        if let Some(source_id) = options.source_to_path_to_dest {
            if let Some(src) = self.objects.get(&source_id) {
                use crate::ai::the_ai;
                let src_pos = src.position;
                let ai_store = the_ai();
                let exists = ai_store.read().ok().and_then(|ai| {
                    ai.pathfinder().and_then(|pf| {
                        pf.read().ok().and_then(|pf| {
                            OBJECT_REGISTRY.with_object(source_id, |obj| {
                                let Some(ai_iface) = obj.get_ai_update_interface() else {
                                    return true;
                                };
                                let Ok(ai_guard) = ai_iface.lock() else {
                                    return true;
                                };
                                let Some(loco) = ai_guard.get_locomotor_set_clone() else {
                                    return true;
                                };
                                pf.client_safe_quick_does_path_exist(
                                    &loco,
                                    &crate::common::Coord3D::new(src_pos.x, src_pos.y, src_pos.z),
                                    &crate::common::Coord3D::new(pos.x, pos.y, pos.z),
                                )
                            })
                        })
                    })
                });
                if exists == Some(false) {
                    return None;
                }
            }
        }

        Some(pos)
    }

    // ------------------------------------------------------------------
    // 3. is_clear_line_of_sight_terrain
    //     (C++ PartitionManager::isClearLineOfSightTerrain)
    // ------------------------------------------------------------------

    /// Check whether terrain blocks the line of sight between `pos` and
    /// `other_pos`.  Both positions are adjusted to represent eye-level
    /// (object top) when an `obj_id` is provided.
    ///
    /// Matches C++ `PartitionManager::isClearLineOfSightTerrain`.
    pub fn is_clear_line_of_sight_terrain(
        obj_id: Option<ObjectId>,
        obj_pos: &Coord3D,
        other_id: Option<ObjectId>,
        other_pos: &Coord3D,
    ) -> bool {
        let pos = if let Some(id) = obj_id {
            if let Some(p) = OBJECT_REGISTRY.with_object(id, |obj| *obj.get_position()) {
                // Adjust z to top of collision shape (eye level).
                if let Some((_, geom)) = world_partition_manager()
                    .read()
                    .ok()
                    .and_then(|pm| pm.get_object_info(id))
                {
                    Coord3D::new(p.x, p.y, p.z + geom.get_max_height_above_position())
                } else {
                    *obj_pos
                }
            } else {
                *obj_pos
            }
        } else {
            *obj_pos
        };

        let pos_other = if let Some(id) = other_id {
            if let Some(p) = OBJECT_REGISTRY.with_object(id, |obj| *obj.get_position()) {
                if let Some((_, geom)) = world_partition_manager()
                    .read()
                    .ok()
                    .and_then(|pm| pm.get_object_info(id))
                {
                    Coord3D::new(p.x, p.y, p.z + geom.get_max_height_above_position())
                } else {
                    *other_pos
                }
            } else {
                *other_pos
            }
        } else {
            *other_pos
        };

        // Delegate to the terrain logic LOS check, matching C++
        // `TheTerrainLogic->isClearLineOfSight(pos, posOther)`.
        if let Ok(terrain) = get_terrain_logic().read() {
            let pos_v3 = glam::Vec3::new(pos.x, pos.y, pos.z);
            let other_v3 = glam::Vec3::new(pos_other.x, pos_other.y, pos_other.z);
            terrain.is_clear_line_of_sight(&pos_v3, &other_v3)
        } else {
            // C++ W3DTerrainLogic: no render object → false.
            false
        }
    }

    // ------------------------------------------------------------------
    // 4. iterate_cells_along_line
    //     (C++ PartitionManager::iterateCellsAlongLine)
    // ------------------------------------------------------------------

    /// Walk partition cells from `pos` to `other_pos` using a Bresenham
    /// line algorithm.  Calls `callback` for each cell along the way.
    /// Returns the number of cells visited, or the first non-zero return
    /// value from `callback` (which signals early exit).
    ///
    /// Matches C++ `PartitionManager::iterateCellsAlongLine`.
    pub fn iterate_cells_along_line<F>(
        &self,
        pos: &Coord3D,
        other_pos: &Coord3D,
        mut callback: F,
    ) -> i32
    where
        F: FnMut(CellCoord) -> i32,
    {
        let start = CellCoord::from_world_pos(pos);
        let end = CellCoord::from_world_pos(other_pos);

        let delta_x = (end.x - start.x).abs();
        let delta_y = (end.y - start.y).abs();

        let mut x = start.x;
        let mut y = start.y;

        let (xinc1, xinc2) = if end.x >= start.x { (1, 1) } else { (-1, -1) };
        let (yinc1, yinc2) = if end.y >= start.y { (1, 1) } else { (-1, -1) };

        let (den, numadd, numpixels, xinc1, yinc1, xinc2, yinc2) = if delta_x >= delta_y {
            let den = delta_x;
            let _num = delta_x / 2;
            let numadd = delta_y;
            // xinc1 stays 0 (don't change x when numerator >= denominator)
            let yinc2_new = 0; // don't change y every iteration
            (den, numadd, delta_x, 0, yinc1, xinc2, yinc2_new)
        } else {
            let den = delta_y;
            let _num = delta_y / 2;
            let numadd = delta_x;
            let xinc2_new = 0; // don't change x every iteration
            let yinc1_new = 0; // don't change y when numerator >= denominator
            (den, numadd, delta_y, xinc1, yinc1_new, xinc2_new, yinc2)
        };

        let mut num = den / 2;

        for _curpixel in 0..=numpixels {
            let cell_coord = CellCoord { x, y };
            let ret = callback(cell_coord);
            if ret != 0 {
                return ret;
            }

            num += numadd;
            if num >= den {
                num -= den;
                x += xinc1;
                y += yinc1;
            }
            x += xinc2;
            y += yinc2;
        }

        0
    }

    // ------------------------------------------------------------------
    // 5. iterate_cells_breadth_first
    //     (C++ PartitionManager::iterateCellsBreadthFirst)
    // ------------------------------------------------------------------

    /// Fixed map-grid extent used to terminate BFS at the map edge.
    /// Matches C++ `m_cellCountX` / `m_cellCountY` plus `curX-1>=0` /
    /// `curX+1<m_cellCountX` checks. Returns `(min_x, min_y, max_x_excl, max_y_excl)`.
    fn cell_grid_limits(&self) -> (i32, i32, i32, i32) {
        if let Ok(terrain) = get_terrain_logic().try_read() {
            let extent = terrain.get_extent();
            if extent.hi.x > extent.lo.x && extent.hi.y > extent.lo.y {
                let min_x = (extent.lo.x / PARTITION_CELL_SIZE).floor() as i32;
                let min_y = (extent.lo.y / PARTITION_CELL_SIZE).floor() as i32;
                let max_x = (extent.hi.x / PARTITION_CELL_SIZE).ceil() as i32;
                let max_y = (extent.hi.y / PARTITION_CELL_SIZE).ceil() as i32;
                if max_x > min_x && max_y > min_y {
                    return (min_x, min_y, max_x, max_y);
                }
            }
        }
        if self.cells.is_empty() {
            return (0, 0, 1, 1);
        }
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for c in self.cells.keys() {
            min_x = min_x.min(c.x);
            min_y = min_y.min(c.y);
            max_x = max_x.max(c.x + 1);
            max_y = max_y.max(c.y + 1);
        }
        (min_x, min_y, max_x, max_y)
    }

    fn cell_in_grid(coord: CellCoord, min_x: i32, min_y: i32, max_x: i32, max_y: i32) -> bool {
        coord.x >= min_x && coord.x < max_x && coord.y >= min_y && coord.y < max_y
    }

    /// C++ `getCellX() * m_partitionCellSize` — cell corner, not center.
    fn cell_corner_world(coord: CellCoord) -> Coord3D {
        Coord3D::new(
            coord.x as f32 * PARTITION_CELL_SIZE,
            coord.y as f32 * PARTITION_CELL_SIZE,
            0.0,
        )
    }

    /// Walk cells outward from `pos` in expanding rings using a breadth-
    /// first search (left, up, right, down).  Calls `callback` for each
    /// cell.  Returns the linear cell index of the first cell whose
    /// callback returns non-zero, or -1 if none match.
    ///
    /// Matches C++ `PartitionManager::iterateCellsBreadthFirst`.
    pub fn iterate_cells_breadth_first<F>(&self, pos: &Coord3D, mut callback: F) -> i32
    where
        F: FnMut(CellCoord) -> i32,
    {
        let (min_x, min_y, max_x, max_y) = self.cell_grid_limits();
        let count_x = (max_x - min_x).max(1);

        let mut start = CellCoord::from_world_pos(pos);
        start.x = start.x.clamp(min_x, max_x - 1);
        start.y = start.y.clamp(min_y, max_y - 1);

        let mut visited: HashSet<CellCoord> = HashSet::new();
        let mut queue: VecDeque<CellCoord> = VecDeque::new();

        visited.insert(start);
        queue.push_back(start);

        while let Some(cur) = queue.pop_front() {
            // Enqueue unvisited in-grid neighbors (left, up, right, down)
            let neighbors = [
                CellCoord {
                    x: cur.x - 1,
                    y: cur.y,
                },
                CellCoord {
                    x: cur.x,
                    y: cur.y - 1,
                },
                CellCoord {
                    x: cur.x + 1,
                    y: cur.y,
                },
                CellCoord {
                    x: cur.x,
                    y: cur.y + 1,
                },
            ];
            for n in &neighbors {
                if Self::cell_in_grid(*n, min_x, min_y, max_x, max_y) && !visited.contains(n) {
                    visited.insert(*n);
                    queue.push_back(*n);
                }
            }

            if callback(cur) != 0 {
                // C++ `cellY * m_cellCountX + cellX`
                return (cur.y - min_y) * count_x + (cur.x - min_x);
            }
        }

        -1
    }

    // ------------------------------------------------------------------
    // 6. get_most_valuable_location
    //     (C++ PartitionManager::getMostValuableLocation)
    // ------------------------------------------------------------------

    /// Scan all partition cells and return the corner of the cell with the
    /// highest aggregate threat or cash value belonging to
    /// `allowed_player_mask`.  Returns `None` if no cells carry value.
    ///
    /// Matches C++ `PartitionManager::getMostValuableLocation`.
    pub fn get_most_valuable_location(
        &self,
        _player_index: i32,
        allowed_player_mask: u32,
        val_type: ValueOrThreat,
    ) -> Option<Coord3D> {
        if allowed_player_mask == 0 {
            return None;
        }
        let mut best_cell: Option<CellCoord> = None;
        let mut best_value: i32 = -1;

        for (&cell_coord, cell) in &self.cells {
            let mut cell_value: i32 = 0;

            for player_idx in 0..MAX_PLAYER_COUNT {
                let mask = 1u32 << player_idx;
                if (mask & allowed_player_mask) == 0 {
                    continue;
                }
                let contribution = match val_type {
                    ValueOrThreat::CashValue => cell.get_cash_value(player_idx) as i32,
                    ValueOrThreat::ThreatValue => cell.get_threat_value(player_idx) as i32,
                };
                cell_value += contribution;
            }

            let better = cell_value > best_value
                || best_cell.is_some_and(|best| {
                    cell_value == best_value && (cell_coord.y, cell_coord.x) < (best.y, best.x)
                });
            if better {
                best_value = cell_value;
                best_cell = Some(cell_coord);
            }
        }

        best_cell.map(Self::cell_corner_world)
    }

    // ------------------------------------------------------------------
    // 7. get_nearest_group_with_value
    //     (C++ PartitionManager::getNearestGroupWithValue)
    // ------------------------------------------------------------------

    /// Starting from `source_pos`, search outward using breadth-first cell
    /// iteration and return the corner of the first cell whose aggregate
    /// value exceeds (or is below) `value_required`.
    ///
    /// Retail aliases `greaterThan = valueRequired` (nonzero Int → true),
    /// discarding the script's greaterThan argument. Matches C++
    /// `PartitionManager::getNearestGroupWithValue`.
    pub fn get_nearest_group_with_value(
        &self,
        _player_index: i32,
        allowed_player_mask: u32,
        val_type: ValueOrThreat,
        source_pos: &Coord3D,
        value_required: i32,
        _greater_than: bool,
    ) -> Option<Coord3D> {
        if allowed_player_mask == 0 {
            return None;
        }
        // C++: parms.greaterThan = valueRequired; (Bool from Int)
        let query = CellValueQuery {
            value_required,
            greater_than: value_required != 0,
            value_type: val_type,
            allowed_player_mask,
        };

        let mut result_coord: Option<CellCoord> = None;
        let result_index = self.iterate_cells_breadth_first(source_pos, |cell_coord| {
            let mut value: i32 = 0;

            if let Some(cell) = self.cells.get(&cell_coord) {
                for player_idx in 0..MAX_PLAYER_COUNT {
                    let mask = 1u32 << player_idx;
                    if (mask & query.allowed_player_mask) != 0 {
                        let contrib = match query.value_type {
                            ValueOrThreat::CashValue => cell.get_cash_value(player_idx) as i32,
                            ValueOrThreat::ThreatValue => cell.get_threat_value(player_idx) as i32,
                        };
                        value += contrib;
                    }
                }
            }

            // C++ promotes Int valueRequired to UnsignedInt. A negative
            // requirement becomes a huge threshold, so 0 is not a hit.
            let val_u = value as u32;
            let required_u = query.value_required as u32;
            let passes = if query.greater_than {
                val_u > required_u
            } else {
                val_u < required_u
            };

            if passes {
                result_coord = Some(cell_coord);
                1
            } else {
                0
            }
        });

        if result_index < 0 {
            return None;
        }

        result_coord.map(Self::cell_corner_world)
    }

    // ------------------------------------------------------------------
    // 8. estimate_terrain_extremes_along_line
    //     (C++ PartitionManager::estimateTerrainExtremesAlongLine)
    // ------------------------------------------------------------------

    /// Walk the cells along the line from `pos` to `other_pos` and
    /// estimate the minimum and maximum terrain heights encountered,
    /// together with their positions.  Returns `Some((min_z, max_z,
    /// min_z_pos, max_z_pos))` or `None` if no cells were visited.
    ///
    /// Matches C++ `PartitionManager::estimateTerrainExtremesAlongLine`.
    pub fn estimate_terrain_extremes_along_line(
        &self,
        pos: &Coord3D,
        other_pos: &Coord3D,
    ) -> Option<(f32, f32, (f32, f32), (f32, f32))> {
        let terrain_owner_handle = get_terrain_logic();
        let terrain = terrain_owner_handle.read().ok()?;

        let mut accum = TerrainExtremeAccum {
            min_z: Some(HUGE_DIST),
            max_z: Some(-HUGE_DIST),
            min_z_pos: None,
            max_z_pos: None,
            is_valid: false,
        };

        let (min_x, min_y, max_x, max_y) = self.cell_grid_limits();
        self.iterate_cells_along_line(pos, other_pos, |cell_coord| {
            if !Self::cell_in_grid(cell_coord, min_x, min_y, max_x, max_y) {
                return 0;
            }
            accum.is_valid = true;
            let xbase = cell_coord.x as f32 * PARTITION_CELL_SIZE;
            let ybase = cell_coord.y as f32 * PARTITION_CELL_SIZE;
            let rough = crate::common::MAP_XY_FACTOR.max(1.0);
            let num_steps = (PARTITION_CELL_SIZE / rough).ceil().max(1.0);
            let step = PARTITION_CELL_SIZE / num_steps;
            let mut lo_z = HUGE_DIST;
            let mut hi_z = -HUGE_DIST;
            let mut yy = 0.0;
            while yy <= PARTITION_CELL_SIZE {
                let mut xx = 0.0;
                while xx <= PARTITION_CELL_SIZE {
                    let h = terrain.get_ground_height(xbase + xx, ybase + yy, None);
                    if h < lo_z {
                        lo_z = h;
                    }
                    if h > hi_z {
                        hi_z = h;
                    }
                    xx += step;
                }
                yy += step;
            }
            let cx = xbase + PARTITION_CELL_SIZE * 0.5;
            let cy = ybase + PARTITION_CELL_SIZE * 0.5;
            if let Some(ref mut min_z) = accum.min_z {
                if lo_z < *min_z {
                    *min_z = lo_z;
                    accum.min_z_pos = Some((cx, cy));
                }
            }
            if let Some(ref mut max_z) = accum.max_z {
                if hi_z > *max_z {
                    *max_z = hi_z;
                    accum.max_z_pos = Some((cx, cy));
                }
            }
            0
        });

        if !accum.is_valid {
            return None;
        }

        Some((
            accum.min_z.unwrap_or(0.0),
            accum.max_z.unwrap_or(0.0),
            accum.min_z_pos.unwrap_or((0.0, 0.0)),
            accum.max_z_pos.unwrap_or((0.0, 0.0)),
        ))
    }

    // ------------------------------------------------------------------
    // do_threat_affect / do_value_affect
    //     (C++ PartitionManager::doThreatAffect / doValueAffect)
    // ------------------------------------------------------------------

    /// Distribute `threat_value` from `player_index` across a DiscreteCircle of
    /// partition cells. Falloff is **cell-index** distance over `(cellRadius+1)`.
    ///
    /// Matches C++ `PartitionManager::doThreatAffect`.
    pub fn do_threat_affect(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        player_index: usize,
        threat_value: u32,
    ) {
        self.distribute_cell_value(cx, cy, radius, player_index, threat_value, true, true);
    }

    /// Distribute `cash_value` from `player_index` across a DiscreteCircle of
    /// partition cells. Falloff is **cell-index** distance over `(cellRadius+1)`.
    ///
    /// Matches C++ `PartitionManager::doValueAffect`.
    pub fn do_value_affect(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        player_index: usize,
        cash_value: u32,
    ) {
        self.distribute_cell_value(cx, cy, radius, player_index, cash_value, false, true);
    }

    pub fn remove_threat_affect(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        player_index: usize,
        threat_value: u32,
    ) {
        self.distribute_cell_value(cx, cy, radius, player_index, threat_value, true, false);
    }

    pub fn remove_value_affect(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        player_index: usize,
        cash_value: u32,
    ) {
        self.distribute_cell_value(cx, cy, radius, player_index, cash_value, false, false);
    }

    fn distribute_cell_value(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        player_index: usize,
        value: u32,
        is_threat: bool,
        add: bool,
    ) {
        if radius <= 0.0 || value == 0 || player_index >= MAX_PLAYER_COUNT {
            return;
        }

        let center_cell = CellCoord::from_world_pos(&Coord3D::new(cx, cy, 0.0));
        let mut cell_radius = super::partition_coi::world_to_cell_dist(radius);
        if cell_radius < 1 {
            cell_radius = 1;
        }
        // C++ parms.radius = INT_TO_REAL(cellRadius + 1); x/y are cell indices.
        let influence = (cell_radius + 1) as f32;
        let cx_i = center_cell.x as f32;
        let cy_i = center_cell.y as f32;
        DiscreteCircle::draw_circle_at(center_cell.x, center_cell.y, cell_radius, |x1, x2, y| {
            let (lo, hi) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
            for x in lo..=hi {
                let dx = x as f32 - cx_i;
                let dy = y as f32 - cy_i;
                let distance = (dx * dx + dy * dy).sqrt();
                let mul_val = (1.0 - distance / influence).clamp(0.0, 1.0);
                let cell_addition = (value as f32 * mul_val) as u32;
                if cell_addition == 0 {
                    continue;
                }
                // C++ hLineAdd/RemoveThreat/Value updates each visited cell
                // immediately. Borrow our cells directly instead of allocating
                // a second traversal buffer; emission order stays unchanged.
                let coord = CellCoord { x, y };
                let cell = if add {
                    Some(self.cells.entry(coord).or_insert_with(PartitionCell::new))
                } else {
                    self.cells.get_mut(&coord)
                };
                if let Some(cell) = cell {
                    match (is_threat, add) {
                        (true, true) => cell.add_threat_value(player_index, cell_addition),
                        (true, false) => cell.remove_threat_value(player_index, cell_addition),
                        (false, true) => cell.add_cash_value(player_index, cell_addition),
                        (false, false) => cell.remove_cash_value(player_index, cell_addition),
                    }
                }
            }
        });
    }

    // ------------------------------------------------------------------
    // geom_collides_with_geom
    //     (C++ PartitionManager::geomCollidesWithGeom)
    // ------------------------------------------------------------------

    /// Check if a geometry collides with another geometry.
    /// Uses one-sided Z check (assumes ground-level objects).
    /// Matches C++ PartitionManager::geomCollidesWithGeom (PartitionManager.cpp:1964)
    pub fn geom_collides_with_geom(
        &self,
        pos1: &Coord3D,
        geom1: &GeometryInfo,
        angle1: f32,
        pos2: &Coord3D,
        geom2: &GeometryInfo,
        angle2: f32,
    ) -> bool {
        let this_info = CollideInfo::new(*pos1, *geom1, angle1);
        let that_info = CollideInfo::new(*pos2, *geom2, angle2);

        // One-sided Z check: thisTop >= thatZ && thisZ <= thatTop
        if this_info.position.z + this_info.geom.get_max_height_above_position()
            >= that_info.position.z
            && this_info.position.z
                <= that_info.position.z + that_info.geom.get_max_height_above_position()
        {
            let mut cloc =
                CollideLocAndNormal::new(Coord3D::new(0.0, 0.0, 0.0), Coord3D::new(0.0, 0.0, 0.0));
            return collide_test_dispatch(
                geom1.get_geom_type(),
                geom2.get_geom_type(),
                &this_info,
                &that_info,
                Some(&mut cloc),
            );
        }

        false
    }

    // ------------------------------------------------------------------
    // is_colliding
    //     (C++ PartitionManager::isColliding)
    // ------------------------------------------------------------------

    /// Check if two registered objects are colliding.
    /// Uses full AABB Z check.
    /// Matches C++ PartitionManager::isColliding (PartitionManager.cpp:3629)
    pub fn is_colliding(&self, id_a: ObjectId, id_b: ObjectId) -> bool {
        let obj_a = match self.objects.get(&id_a) {
            Some(o) => o,
            None => return false,
        };
        let obj_b = match self.objects.get(&id_b) {
            Some(o) => o,
            None => return false,
        };

        let this_info = CollideInfo::new(obj_a.position, obj_a.geometry, 0.0);
        let that_info = CollideInfo::new(obj_b.position, obj_b.geometry, 0.0);

        let this_top = this_info.position.z + this_info.geom.get_max_height_above_position();
        let this_bot = this_info.position.z - this_info.geom.get_max_height_below_position();
        let that_top = that_info.position.z + that_info.geom.get_max_height_above_position();
        let that_bot = that_info.position.z - that_info.geom.get_max_height_below_position();

        if this_top >= that_bot && this_bot <= that_top {
            return collide_test_dispatch(
                this_info.geom.get_geom_type(),
                that_info.geom.get_geom_type(),
                &this_info,
                &that_info,
                None,
            );
        }

        false
    }

    // ------------------------------------------------------------------
    // get_ground_or_structure_height
    //     (C++ PartitionManager::getGroundOrStructureHeight)
    // ------------------------------------------------------------------

    /// Get ground height plus tallest structure height at a position.
    /// Matches C++ PartitionManager::getGroundOrStructureHeight (PartitionManager.cpp:4674)
    pub fn get_ground_or_structure_height(&self, posx: f32, posy: f32) -> f32 {
        let terrain_height = if let Ok(terrain) = get_terrain_logic().read() {
            terrain.get_ground_height(posx, posy, None)
        } else {
            0.0
        };

        const RANGE: f32 = 1.0;
        let pos = Coord3D::new(posx, posy, terrain_height);

        let mut tallest_height: f32 = 0.0;

        let center_cell = CellCoord::from_world_pos(&pos);
        for cell_coord in center_cell.neighbors() {
            if let Some(cell) = self.cells.get(&cell_coord) {
                for &obj_id in &cell.objects {
                    let is_structure = OBJECT_REGISTRY
                        .with_object(obj_id, |g| g.is_kind_of(crate::common::KindOf::Structure))
                        .unwrap_or(false);
                    if !is_structure {
                        continue;
                    }

                    if let Some(pobj) = self.objects.get(&obj_id) {
                        let dx = pobj.position.x - pos.x;
                        let dy = pobj.position.y - pos.y;
                        let dist_2d = (dx * dx + dy * dy).sqrt();
                        // C++ FROM_BOUNDINGSPHERE_2D / BoundaryAndBoundary_2D
                        // subtracts bounding-circle, not major radius.
                        let bounding_r = pobj.geometry.get_bounding_circle_radius();

                        if dist_2d - bounding_r <= RANGE {
                            let this_height = pobj.geometry.get_max_height_above_position();
                            if this_height > tallest_height {
                                tallest_height = this_height;
                            }
                        }
                    }
                }
            }
        }

        terrain_height + tallest_height
    }

    pub fn refresh_shroud_for_local_player(&self) {
        use crate::system::shroud_manager::ShroudManagerHostExt;
        if let Ok(mut shroud) = crate::system::shroud_manager::get_shroud_manager().lock() {
            shroud.refresh_shroud_for_local_player();
        }
    }

    pub fn calc_min_radius(&self, cur: CellCoord) -> i32 {
        let half = PARTITION_CELL_SIZE * 0.5;
        let centers = [(-half, -half), (half, -half), (-half, half), (half, half)];
        let x = cur.x as f32 * PARTITION_CELL_SIZE;
        let y = cur.y as f32 * PARTITION_CELL_SIZE;
        let others = [
            (x - half, y - half),
            (x + half, y - half),
            (x - half, y + half),
            (x + half, y + half),
        ];
        let mut min_dist_sqr = f32::MAX;
        for center in centers {
            for other in others {
                let dx = center.0 - other.0;
                let dy = center.1 - other.1;
                min_dist_sqr = min_dist_sqr.min(dx * dx + dy * dy);
            }
        }
        (min_dist_sqr.sqrt() / PARTITION_CELL_SIZE).ceil() as i32
    }

    pub fn calc_radius_vec(&self) -> Vec<Vec<CellCoord>> {
        let mut result = vec![Vec::new()];
        for cell in self.cells.keys().copied() {
            let radius = self.calc_min_radius(cell).max(0) as usize;
            if radius >= result.len() {
                result.resize(radius + 1, Vec::new());
            }
            result[radius].push(cell);
        }
        result
    }

    pub fn get_vector_to(&self, from: &Coord3D, to: &Coord3D) -> Coord3D {
        Coord3D::new(to.x - from.x, to.y - from.y, to.z - from.z)
    }

    pub fn get_distance_squared(&self, from: &Coord3D, to: &Coord3D) -> f32 {
        let dx = from.x - to.x;
        let dy = from.y - to.y;
        let dz = from.z - to.z;
        dx * dx + dy * dy + dz * dz
    }

    pub fn get_relative_angle_2d(&self, from: &Coord3D, forward: &Coord3D, to: &Coord3D) -> f32 {
        let mut delta = self.get_vector_to(from, to);
        delta.z = 0.0;
        let len = (delta.x * delta.x + delta.y * delta.y).sqrt();
        if len <= f32::EPSILON {
            return 0.0;
        }
        delta.x /= len;
        delta.y /= len;
        let dot = (forward.x * delta.x + forward.y * delta.y).clamp(-1.0, 1.0);
        let mut angle = dot.acos();
        let perp_z = forward.x * delta.y - forward.y * delta.x;
        if perp_z < 0.0 {
            angle = -angle;
        }
        angle
    }

    pub fn do_shroud_cover(&self, center: &Coord3D, radius: f32, player_mask: PlayerMaskType) {
        if let Ok(mut shroud) = crate::system::shroud_manager::get_shroud_manager().lock() {
            let c = glam::Vec3::new(center.x, center.y, center.z);
            shroud.do_shroud_cover(&c, radius, player_mask.bits());
        }
    }

    pub fn undo_shroud_cover(&self, center: &Coord3D, radius: f32, player_mask: PlayerMaskType) {
        if let Ok(mut shroud) = crate::system::shroud_manager::get_shroud_manager().lock() {
            let c = glam::Vec3::new(center.x, center.y, center.z);
            shroud.undo_shroud_cover(&c, radius, player_mask.bits());
        }
    }

    pub fn get_cell_center_pos(&self, x: i32, y: i32) -> Coord3D {
        Coord3D::new(
            x as f32 * PARTITION_CELL_SIZE + PARTITION_CELL_SIZE * 0.5,
            y as f32 * PARTITION_CELL_SIZE + PARTITION_CELL_SIZE * 0.5,
            0.0,
        )
    }

    pub(crate) fn capture_boundary_shroud(
        &self,
        width: f32,
        height: f32,
        status: game_engine::common::system::radar::CellShroudStatus,
    ) -> Vec<(i32, i32, i32)> {
        let width = (width / self.shroud.cell_size()).ceil() as i32;
        let height = (height / self.shroud.cell_size()).ceil() as i32;
        let mut cells = Vec::new();
        for (x, y) in self.shroud.iter_known_cells() {
            if x >= 0 && x < width && y >= 0 && y < height {
                for player in 0..crate::common::MAX_PLAYER_COUNT as i32 {
                    if self.shroud.cell_status(player, x, y) == status {
                        cells.push((player, x, y));
                    }
                }
            }
        }
        cells
    }

    pub(crate) fn restore_boundary_shroud(
        &mut self,
        cells: Vec<(i32, i32, i32)>,
        width: f32,
        height: f32,
        fogged: bool,
    ) {
        let width = (width / self.shroud.cell_size()).ceil() as i32;
        let height = (height / self.shroud.cell_size()).ceil() as i32;
        for (player, x, y) in cells {
            if x < width && y < height {
                self.shroud.add_looker(player, x, y);
                if fogged {
                    self.shroud.remove_looker(player, x, y);
                }
            }
        }
    }

    /// Clear all data
    pub fn clear(&mut self) {
        self.cells.clear();
        self.objects.clear();
        self.dirty_geometry.clear();
        self.contact_list.clear();
        self.contact_pairs_seen.clear();
        self.shroud.clear();
        self.updated_since_last_reset = false;
    }
}

impl Default for PartitionManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Partition statistics for debugging and profiling
#[derive(Debug, Clone)]
pub struct PartitionStatistics {
    pub total_objects: usize,
    pub total_cells: usize,
    pub max_objects_per_cell: usize,
    pub avg_objects_per_cell: f32,
    pub overcrowded_cells: usize,
    pub contact_pairs: usize,
}

/// The published world's partition manager (C++ `ThePartitionManager`).
pub fn world_partition_manager() -> Arc<RwLock<PartitionManager>> {
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().partition)
}

#[cfg(test)]
mod tests {
    use super::super::collision_geometry::GeometryInfo;
    use super::*;

    #[test]
    fn test_cell_coord_from_world_pos() {
        let pos = Coord3D::new(150.0, 250.0, 0.0);
        let cell = CellCoord::from_world_pos(&pos);
        assert_eq!(cell.x, 3);
        assert_eq!(cell.y, 6);

        let neg_pos = Coord3D::new(-150.0, -50.0, 0.0);
        let neg_cell = CellCoord::from_world_pos(&neg_pos);
        assert_eq!(neg_cell.x, -4);
        assert_eq!(neg_cell.y, -2);
    }

    #[test]
    fn test_cell_neighbors() {
        let cell = CellCoord { x: 0, y: 0 };
        let neighbors = cell.neighbors();
        assert_eq!(neighbors.len(), 9);
        assert!(neighbors.contains(&CellCoord { x: 0, y: 0 }));
        assert!(neighbors.contains(&CellCoord { x: 1, y: 1 }));
        assert!(neighbors.contains(&CellCoord { x: -1, y: -1 }));
    }

    #[test]
    fn range_query_mask_uses_cpp_minimum_cell_footprint_distance() {
        let center = CellCoord { x: 0, y: 0 };
        let touching = center.cells_in_radius(0.0);
        assert_eq!(touching.len(), 9);
        assert!(touching.contains(&CellCoord { x: -1, y: 1 }));
        // Half a cell: worldToCellDist = REAL_TO_INT_CEIL(0.5) = 1.
        let one = center.cells_in_radius(PARTITION_CELL_SIZE * 0.5);
        assert!(one.contains(&CellCoord { x: 2, y: 0 }));
        assert!(one.contains(&CellCoord { x: -2, y: 1 }));
        assert!(!one.contains(&CellCoord { x: 2, y: 2 }));
        assert!(!one.contains(&CellCoord { x: 3, y: 0 }));
        // Exactly one cell: C++ fast_float_ceil adds almost-one before
        // truncating (BaseType.h:204-210), so REAL_TO_INT_CEIL(1.0) = 2.
        let exact = center.cells_in_radius(PARTITION_CELL_SIZE);
        assert!(exact.contains(&CellCoord { x: 2, y: 2 }));
        assert!(exact.contains(&CellCoord { x: 3, y: 0 }));
        assert!(!exact.contains(&CellCoord { x: 3, y: 2 }));
    }

    #[test]
    fn test_partition_manager_register_unregister() {
        let mut pm = PartitionManager::new();

        let geom = GeometryInfo::new_sphere(5.0, false);
        let pos = Coord3D::new(50.0, 50.0, 0.0);

        pm.register_object(1, pos, geom).unwrap();
        assert_eq!(pm.object_count(), 1);

        pm.unregister_object(1).unwrap();
        assert_eq!(pm.object_count(), 0);
    }

    #[test]
    fn owned_partition_queries_isolate_identical_ids_across_instances() {
        let mut first = PartitionManager::new();
        let mut second = PartitionManager::new();
        let geometry = GeometryInfo::new_sphere(5.0, true);
        let near = Coord3D::new(10.0, 10.0, 0.0);
        let far = Coord3D::new(210.0, 210.0, 0.0);
        first.register_object(1, near, geometry).unwrap();
        second.register_object(1, far, geometry).unwrap();
        assert_eq!(first.find_objects_in_radius(&near, 15.0, &[]), vec![1]);
        assert!(second.find_objects_in_radius(&near, 15.0, &[]).is_empty());
        assert_eq!(second.find_objects_in_radius(&far, 15.0, &[]), vec![1]);
        first.update_object_position(1, far).unwrap();
        assert!(first.find_objects_in_radius(&near, 15.0, &[]).is_empty());
        assert_eq!(first.find_objects_in_radius(&far, 15.0, &[]), vec![1]);
        first.clear();
        assert!(first.find_objects_in_radius(&far, 15.0, &[]).is_empty());
        assert_eq!(second.find_objects_in_radius(&far, 15.0, &[]), vec![1]);
    }

    #[test]
    fn test_partition_manager_update_position() {
        let mut pm = PartitionManager::new();

        let geom = GeometryInfo::new_sphere(5.0, false);
        let pos1 = Coord3D::new(50.0, 50.0, 0.0);
        let pos2 = Coord3D::new(250.0, 250.0, 0.0);

        pm.register_object(1, pos1, geom).unwrap();

        let cell1 = CellCoord::from_world_pos(&pos1);
        assert_eq!(pm.objects.get(&1).unwrap().cell, cell1);

        pm.update_object_position(1, pos2).unwrap();

        let cell2 = CellCoord::from_world_pos(&pos2);
        assert_eq!(pm.objects.get(&1).unwrap().cell, cell2);
        assert_ne!(cell1, cell2);
    }

    #[test]
    fn test_find_objects_in_radius() {
        let mut pm = PartitionManager::new();

        let geom = GeometryInfo::new_sphere(5.0, false);

        pm.register_object(1, Coord3D::new(0.0, 0.0, 0.0), geom)
            .unwrap();
        pm.register_object(2, Coord3D::new(10.0, 0.0, 0.0), geom)
            .unwrap();
        pm.register_object(3, Coord3D::new(100.0, 0.0, 0.0), geom)
            .unwrap();

        let center = Coord3D::new(0.0, 0.0, 0.0);
        let results = pm.find_objects_in_radius(&center, 20.0, &[]);

        assert_eq!(results.len(), 2); // Objects 1 and 2
        assert!(results.contains(&1));
        assert!(results.contains(&2));
        assert!(!results.contains(&3));
    }

    #[test]
    fn test_find_closest_objects() {
        let mut pm = PartitionManager::new();

        let geom = GeometryInfo::new_sphere(5.0, false);

        pm.register_object(1, Coord3D::new(5.0, 0.0, 0.0), geom)
            .unwrap();
        pm.register_object(2, Coord3D::new(10.0, 0.0, 0.0), geom)
            .unwrap();
        pm.register_object(3, Coord3D::new(15.0, 0.0, 0.0), geom)
            .unwrap();

        let center = Coord3D::new(0.0, 0.0, 0.0);
        let results = pm.find_closest_objects(&center, 2, 50.0, &[]);

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, 1); // Closest
        assert_eq!(results[1].0, 2); // Second closest
    }

    #[test]
    fn test_iterate_objects_in_rect() {
        let mut pm = PartitionManager::new();

        let geom = GeometryInfo::new_sphere(5.0, false);

        pm.register_object(1, Coord3D::new(25.0, 25.0, 0.0), geom)
            .unwrap();
        pm.register_object(2, Coord3D::new(75.0, 75.0, 0.0), geom)
            .unwrap();
        pm.register_object(3, Coord3D::new(200.0, 200.0, 0.0), geom)
            .unwrap();

        let min_corner = Coord3D::new(0.0, 0.0, 0.0);
        let max_corner = Coord3D::new(100.0, 100.0, 0.0);
        let results = pm.iterate_objects_in_rect(&min_corner, &max_corner);

        assert_eq!(results.len(), 2);
        assert!(results.contains(&1));
        assert!(results.contains(&2));
        assert!(!results.contains(&3));
    }

    #[test]
    fn test_build_contact_list() {
        let mut pm = PartitionManager::new();

        let geom = GeometryInfo::new_sphere(5.0, false);

        // Place two objects close together
        pm.register_object(1, Coord3D::new(0.0, 0.0, 0.0), geom)
            .unwrap();
        pm.register_object(2, Coord3D::new(8.0, 0.0, 0.0), geom)
            .unwrap();

        // Place one far away
        pm.register_object(3, Coord3D::new(1000.0, 0.0, 0.0), geom)
            .unwrap();

        pm.build_contact_list();
        let contacts = pm.get_contact_list();

        assert_eq!(contacts.len(), 1); // Only 1 and 2 should be in contact
        assert!(contacts.contains(&(1, 2)) || contacts.contains(&(2, 1)));
    }

    #[test]
    fn overlapping_cells_emit_one_contact_in_its_first_encounter_order() {
        let mut pm = PartitionManager::new();
        let geometry = GeometryInfo::new_cylinder(105., 12., false);
        let first = Coord3D::new(131., 126., 0.);
        let second = Coord3D::new(136., 128., 0.);
        pm.register_object(7, first, geometry).unwrap();
        pm.register_object(8, second, geometry).unwrap();

        // The two occupancies share 21 buckets. Reflect either iteration
        // orientation, including cells listing the same pair reversed.
        assert_eq!(pm.cells.len(), 21);
        let first_cell = pm.cells.values_mut().next().unwrap();
        assert_eq!(first_cell.objects, [8, 7]);
        first_cell.objects.swap(0, 1);
        assert!(pm.cells.values().any(|cell| cell.objects == [8, 7]));
        let ids = &pm.cells.values().next().unwrap().objects;
        let encounter = (ids[0], ids[1]);

        for _ in 0..2 {
            pm.build_contact_list();
            assert_eq!(pm.get_contact_list(), &[encounter]);
        }

        pm.update_object_position(7, Coord3D::new(500., 126., 0.))
            .unwrap();
        pm.build_contact_list();
        assert!(pm.get_contact_list().is_empty());

        pm.update_object_position(7, first).unwrap();
        pm.build_contact_list();
        assert_eq!(pm.get_contact_list(), &[(7, 8)]);
    }

    #[test]
    fn unchanged_planar_pose_reuses_the_footprint_and_keeps_cell_order() {
        let mut pm = PartitionManager::new();
        let geometry = GeometryInfo::new_box(150., 24., false);
        let position = Coord3D::new(131., 126., 0.);
        pm.register_object(7, position, geometry).unwrap();
        pm.register_object(8, position, geometry).unwrap();
        assert_eq!(pm.take_cell_changed_events(), [7, 8]);

        let owner = pm.objects.get_mut(&7).unwrap();
        // The original raster allocates a fresh Vec for this unchanged pose.
        owner.cells.reserve_exact(128);
        let capacity = owner.cells.capacity();
        let footprint = owner.cells.clone();
        assert!(footprint.len() > 1);
        assert!(
            footprint
                .iter()
                .all(|cell| pm.cells[cell].objects == [8, 7])
        );

        let raised = Coord3D::new(position.x, position.y, 12.);
        pm.update_object_position(7, raised).unwrap();
        assert_eq!(pm.objects[&7].cells.capacity(), capacity);
        assert_eq!(pm.objects[&7].cells, footprint);
        assert_eq!(pm.get_object_pose(7).unwrap().0, raised);
        assert!(
            footprint
                .iter()
                .all(|cell| pm.cells[cell].objects == [7, 8])
        );
        assert!(pm.take_cell_changed_events().is_empty());

        let angle = std::f32::consts::FRAC_PI_2;
        pm.update_object_pose(7, raised, angle).unwrap();
        assert_eq!(pm.get_object_pose(7).unwrap().2, angle);
        assert_ne!(pm.objects[&7].cells, footprint);
        assert!(pm.take_cell_changed_events().is_empty());

        let moved = Coord3D::new(301., raised.y, raised.z);
        pm.update_object_pose(7, moved, angle).unwrap();
        assert_eq!(pm.get_object_pose(7).unwrap().0, moved);
        assert_eq!(pm.take_cell_changed_events(), [7]);
    }

    #[test]
    fn test_partition_statistics() {
        let mut pm = PartitionManager::new();

        let geom = GeometryInfo::new_sphere(5.0, false);

        for i in 0..10 {
            pm.register_object(i, Coord3D::new((i * 10) as f32, 0.0, 0.0), geom)
                .unwrap();
        }

        let stats = pm.get_statistics();
        assert_eq!(stats.total_objects, 10);
        assert!(stats.total_cells > 0);
        assert!(stats.avg_objects_per_cell > 0.0);
    }

    #[test]
    fn value_affect_uses_discrete_circle_cell_index_falloff() {
        let mut pm = PartitionManager::new();
        // world (0,0) → cell (0,0); radius 60 → REAL_TO_INT_CEIL(1.5) =
        // cellRadius 2, influence 3 (PartitionManager.cpp doValueAffect).
        pm.do_value_affect(0.0, 0.0, 60.0, 0, 100);
        let cash_at = |pm: &PartitionManager, x, y| {
            pm.cells
                .get(&CellCoord { x, y })
                .map(|c| c.get_cash_value(0))
                .unwrap_or(0)
        };
        assert_eq!(
            cash_at(&pm, 0, 0),
            100,
            "center cell-index dist 0 → full value"
        );
        assert_eq!(cash_at(&pm, 1, 0), 66, "axis neighbor 1 - 1/3");
        assert_eq!(cash_at(&pm, 0, 1), 66);
        assert_eq!(
            cash_at(&pm, 2, 2),
            0,
            "square corner is outside DiscreteCircle r=2"
        );
        pm.remove_value_affect(0.0, 0.0, 60.0, 0, 100);
        assert_eq!(cash_at(&pm, 0, 0), 0);
        assert_eq!(cash_at(&pm, 1, 0), 0);
    }

    #[test]
    fn threat_affect_undo_matches_add() {
        let mut pm = PartitionManager::new();
        // radius 60 → cellRadius 2, influence 3.
        pm.do_threat_affect(0.0, 0.0, 60.0, 1, 90);
        let threat_at = |pm: &PartitionManager, x, y| {
            pm.cells
                .get(&CellCoord { x, y })
                .map(|c| c.get_threat_value(1))
                .unwrap_or(0)
        };
        assert_eq!(threat_at(&pm, 0, 0), 90);
        // C++ float mulVal = 1 - 1/3; 90 * mulVal truncates to 59.
        assert_eq!(threat_at(&pm, 1, 0), 59);
        pm.remove_threat_affect(0.0, 0.0, 60.0, 1, 90);
        assert_eq!(threat_at(&pm, 0, 0), 0);
        assert_eq!(threat_at(&pm, 1, 0), 0);
    }

    #[test]
    fn value_affect_exact_cell_multiple_radius_uses_cpp_ceil() {
        let mut pm = PartitionManager::new();
        // radius 80 is exactly 2 cells; C++ REAL_TO_INT_CEIL(2.0) = 3
        // (BaseType.h:204-210), so influence is 4 and the axis neighbor
        // gets 1 - 1/4.
        pm.do_value_affect(0.0, 0.0, 80.0, 0, 100);
        let cash = pm
            .cells
            .get(&CellCoord { x: 1, y: 0 })
            .map(|c| c.get_cash_value(0))
            .unwrap_or(0);
        assert_eq!(cash, 75);
        pm.remove_value_affect(0.0, 0.0, 80.0, 0, 100);
        assert_eq!(
            pm.cells
                .get(&CellCoord { x: 1, y: 0 })
                .map(|c| c.get_cash_value(0))
                .unwrap_or(0),
            0
        );
    }

    #[test]
    fn large_box_coi_shares_cells_with_distant_center() {
        let mut pm = PartitionManager::new();
        let building = GeometryInfo::new_box(160.0, 160.0, false);
        let tank = GeometryInfo::new_sphere(5.0, true);
        pm.register_object_oriented(1, Coord3D::new(0.0, 0.0, 0.0), building, 0.0)
            .unwrap();
        pm.register_object_oriented(2, Coord3D::new(80.0, 0.0, 0.0), tank, 0.0)
            .unwrap();
        let b_cells = pm.objects.get(&1).unwrap().cells.clone();
        let t_cells = pm.objects.get(&2).unwrap().cells.clone();
        assert!(
            b_cells.iter().any(|c| t_cells.contains(c)),
            "building hull and tank must share a COI cell"
        );
        let found = pm.find_objects_in_radius_dc(
            &Coord3D::new(80.0, 0.0, 0.0),
            15.0,
            &[],
            super::super::partition_distance::DistanceCalculationType::FromBoundingSphere2D,
        );
        assert!(
            found.contains(&1),
            "iterate must see hull-in-range structure"
        );
    }
}

#[path = "partition_search.rs"]
mod partition_search;
