//! Terrain Logic System - Rust Implementation
//!
//! Logical terrain representation for the game logic side.
//! Based on TerrainLogic.h from the original C++ implementation.
//!
//! This module provides:
//! - Height map management and terrain height queries
//! - Bridge management and pathfinding layer support
//! - Waypoint system for AI navigation
//! - Water table and dynamic water effects
//! - Line of sight calculations
//! - Terrain flattening for buildings

use crate::ai::the_ai;
use crate::common::*;
use crate::object::registry::OBJECT_REGISTRY;
use crate::path::PathfindLayerEnum;
use crate::path::PATHFIND_CELL_SIZE_F;
use crate::polygon_trigger::{PolygonTrigger, PolygonTriggerList};
#[cfg(test)]
use crate::system::map_loader::MapWaypoint;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

// Retained standalone Core bridge/wall adapters; Main terrain phases never
// choose their owner from registry emptiness.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

use generals_sim::terrain::{TerrainGeometry, TerrainMap, WaypointGraph};

pub use generals_sim::terrain::BridgeAttackInfo;
pub(crate) use generals_sim::terrain::BridgeInfo;

/// Legacy names and layer ordinals cross the terrain adapter unchanged.
pub(crate) type Bridge = generals_sim::terrain::Bridge<AsciiString, PathfindLayerEnum>;

/// Main terrain logic system
pub struct TerrainLogic {
    map: TerrainMap,
    /// Filename for terrain data
    filename_string: AsciiString,
    /// Query-mode map load marker.
    ///
    /// When `load_map(..., true)` is used we still populate logical terrain state,
    /// but we suppress the follow-up `new_map` finalization so probe-only loads do
    /// not trigger the client-facing side effects that C++ skips in query mode.
    query_load_pending: bool,
}

// Terrain behavior is divided by C++ subsystem responsibility. Each child module extends
// the same `TerrainLogic` type, so the public API and call ordering remain unchanged.
mod bridges;
mod geometry;
mod map_height;
mod query;
mod terrain_ops;
pub(crate) use generals_sim::terrain::TerrainHeightChange;

mod water;
pub(crate) use generals_sim::terrain::TerrainDynamicWaterSnapshotEntry;
mod waypoint;

// Keep the wrapper's original public path (`crate::terrain::TerrainQueryWrapper`).

// These geometry helpers are shared by the legacy Bridge implementation above and the
// split behavior modules. They remain private to the terrain subsystem.

/// The published world's terrain logic (C++ `TheTerrainLogic`).
pub(crate) fn get_terrain_logic() -> Arc<RwLock<TerrainLogic>> {
    Arc::clone(crate::system::engine_stores::active_services().terrain())
}

