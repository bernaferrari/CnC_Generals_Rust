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
use crate::object::registry::OBJECT_REGISTRY;
use game_engine::common::discrete_circle::DiscreteCircle;
use game_engine::common::fast_hash::FxHashSet;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

// ---------------------------------------------------------------------------
// Constants matching C++ PartitionManager.cpp
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// FindPositionFlags  (C++ FindPositionFlags / FPF_*)
// ---------------------------------------------------------------------------

bitflags::bitflags! {
    /// Flags that control behaviour of `find_position_around` / `try_position`.
    /// Matches C++ `FindPositionFlags` enum.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct FindPositionFlags: u32 {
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

// ---------------------------------------------------------------------------
// Terrain extreme data for `estimate_terrain_extremes_along_line`
// ---------------------------------------------------------------------------

/// Size of each partition cell in world units.
/// Matches C++ `TheGlobalData->m_partitionCellSize` from GameData.ini (`PartitionCellSize = 40.0`).
pub(crate) const PARTITION_CELL_SIZE: f32 = 40.0;

/// Maximum number of players in the game.
/// Matches C++ `MAX_PLAYER_COUNT` from GameCommon.h.
const MAX_PLAYER_COUNT: usize = 16;

/// Partition cell coordinates
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CellCoord {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

impl CellCoord {
    /// C++ `worldToCell` (PartitionManager.h:1506-1510).
    pub(crate) fn from_world_pos(pos: &Coord3D) -> Self {
        super::partition_coi::world_to_cell(pos.x, pos.y)
    }

    /// Cells whose footprints can be within the query distance.
    /// C++ `calcMinRadius` / `calcRadiusVec` includes touching neighbors even
    /// in radius zero. DiscreteCircle is for threat/value rasterization;
    /// using it here misses candidates across a cell boundary.
    pub(crate) fn cells_in_radius(&self, radius: f32) -> Vec<CellCoord> {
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

    fn remove(&mut self, id: ObjectId) -> bool {
        let Some(index) = self.objects.iter().position(|candidate| *candidate == id) else { return false; };
        self.objects.remove(index);
        self.dirty = true;
        true
    }

    fn is_empty(&self) -> bool {
        self.objects.is_empty()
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
pub(crate) trait PartitionFilter: Send + Sync {
    /// Return true if object should be included in results
    fn allow(&self, object: &dyn GameObject) -> bool;
}

/// Spatial partition manager
/// Matches C++ PartitionManager in PartitionManager.cpp
pub(crate) struct PartitionManager {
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
    pub(crate) fn new() -> Self {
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

    pub(crate) fn updated_since_last_reset(&self) -> bool {
        self.updated_since_last_reset
    }

    pub(crate) fn mark_updated_since_last_reset(&mut self) {
        self.updated_since_last_reset = true;
    }

    pub(crate) fn object_coi_cells(&self, id: ObjectId) -> Option<&[CellCoord]> {
        self.objects.get(&id).map(|obj| obj.cells.as_slice()).or_else(|| {
            // New PartitionData has zero COIs until the dirty list drains.
            // A shroud observer must not rasterize the new shape early.
            self.dirty_geometry.iter().any(|obj| obj.id == id).then_some(&[])
        })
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

    pub(crate) fn unregister_object(&mut self, id: ObjectId) -> Result<(), CollisionError> {
        let _ = self.remove_partition_object(id);
        drop(self.take_dirty_geometry(id));
        Ok(())
    }

    pub(crate) fn find_objects_in_radius(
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

    pub(crate) fn find_objects_in_radius_dc(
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

    // ===================================================================
    //  Advanced query methods ported from C++ PartitionManager.cpp
    // ===================================================================

    // ------------------------------------------------------------------
    // 1. find_position_around  (C++ PartitionManager::findPositionAround)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // 2. try_position  (C++ PartitionManager::tryPosition)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // 3. is_clear_line_of_sight_terrain
    //     (C++ PartitionManager::isClearLineOfSightTerrain)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // 4. iterate_cells_along_line
    //     (C++ PartitionManager::iterateCellsAlongLine)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // 5. iterate_cells_breadth_first
    //     (C++ PartitionManager::iterateCellsBreadthFirst)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // 6. get_most_valuable_location
    //     (C++ PartitionManager::getMostValuableLocation)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // 7. get_nearest_group_with_value
    //     (C++ PartitionManager::getNearestGroupWithValue)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // 8. estimate_terrain_extremes_along_line
    //     (C++ PartitionManager::estimateTerrainExtremesAlongLine)
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // do_threat_affect / do_value_affect
    //     (C++ PartitionManager::doThreatAffect / doValueAffect)
    // ------------------------------------------------------------------

    /// Distribute `threat_value` from `player_index` across a DiscreteCircle of
    /// partition cells. Falloff is **cell-index** distance over `(cellRadius+1)`.
    ///
    /// Matches C++ `PartitionManager::doThreatAffect`.
    pub(crate) fn do_threat_affect(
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
    pub(crate) fn do_value_affect(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        player_index: usize,
        cash_value: u32,
    ) {
        self.distribute_cell_value(cx, cy, radius, player_index, cash_value, false, true);
    }

    pub(crate) fn remove_threat_affect(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        player_index: usize,
        threat_value: u32,
    ) {
        self.distribute_cell_value(cx, cy, radius, player_index, threat_value, true, false);
    }

    pub(crate) fn remove_value_affect(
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
    pub(crate) fn geom_collides_with_geom(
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
    // ------------------------------------------------------------------
    // get_ground_or_structure_height
    //     (C++ PartitionManager::getGroundOrStructureHeight)
    // ------------------------------------------------------------------
}

impl Default for PartitionManager {
    fn default() -> Self {
        Self::new()
    }
}

/// The published world's partition manager (C++ `ThePartitionManager`).
pub(crate) fn world_partition_manager() -> Arc<RwLock<PartitionManager>> {
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().partition)
}

#[path = "partition_search.rs"]
mod partition_search;
