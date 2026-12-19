//! pathfind_astar — A* Pathfinding Algorithm, a faithful C++ port.
//!
//! Reference: `/GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp`
//! (every `AIPathfind.*` line citation throughout this crate points there).
//!
//! The former single-file implementation is split by component; each module
//! owns one responsibility of the C++ `Pathfinder`:
//!
//! | Module | Responsibility (C++ anchor) |
//! |---|---|
//! | [`cell`] | cell / coordinate / layer model, terrain surfaces, cost constants |
//! | [`open_set`] | `AStarNode` comparator + open list (`putOnSortedOpenList`) |
//! | [`astar`] | `AStarPathfinder` storage and the `internalFindPath` search loop |
//! | [`passability`] | `validMovementPosition` / `costSoFar` movement cost |
//! | [`grid_edit`] | stored-grid mutation (cell types, connect layers, pinch) |
//! | [`obstacles`] | obstacle owner / fence / transparent annotation |
//! | [`zones`] | `PathfindZoneManager` coarse passable blocks |
//! | [`hierarchical`] | `internal_findHierarchicalPath` zone-edge cell search |
//!
//! Tunneling contract (C++ `m_isTunneling`, AIPathfind.cpp:6259+): a search may
//! begin with `starts_tunneling` set; the main loop in [`astar`] applies the
//! `10 * COST_ORTHOGONAL` invalid-step surcharge while tunneling and clears the
//! flag with `is_tunneling = false` as soon as it expands into a valid
//! non-pinched cell. See
//! [`AStarPathfinder::find_path_with_start_layer_and_layers`]
//! ([`astar::AStarPathfinder`]).
//!
//! [`AStarPathfinder::find_path_with_start_layer_and_layers`] and
//! [`AStarPathfinder::find_path_ex6_with_obstacle_owner`] return [`SearchPathNode`]
//! values carrying ally-blocking and cliff metadata for path construction.
//! Callers provide the ally-blocking observation from the same movement
//! context as their occupancy cost and line-seed checks.
//!
//! Comparator semantics (equal-cost FIFO tie-break) are pinned by the
//! PERMANENT DIFFERENTIAL FIXTURE tests in `tests.rs`, which cite the C++
//! lines they defend; none of those assertions may be relaxed.

mod astar;
mod cell;
mod find_position_sampling;
pub mod flow_field;
mod grid_edit;
pub mod group;
mod hierarchical;
mod line_traversal;
mod obstacles;
mod open_set;
mod passability;
mod route;
mod schedule;
mod zones;

pub use astar::{AStarPathfinder, OCCUPANCY_REJECT_COST, SearchPathNode};
pub use cell::{
    COST_DIAGONAL, COST_ORTHOGONAL, CellFlags, GridCoord, LAYER_LAST, LAYER_WALL,
    LAYER_Z_CLOSE_ENOUGH_F, LocomotorSurfaceTypeMask, MAX_FRAMES_AHEAD, MAX_PATH_ITERATIONS,
    MAX_WALL_PIECES, PATHFIND_CELL_SIZE, PATHFIND_CELL_SIZE_F, PATHFIND_CLOSE_ENOUGH, PathfindCell,
    PathfindCellType, PathfindLayerEnum, SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE,
    SURFACE_WATER, ZONE_IMPASSABLE_COST,
};
pub use find_position_sampling::find_position_around_candidates;
pub use flow_field::{
    CLEAR_TRAVERSAL_COST, CostField, CrowdUnitState, FlowField, FlowFieldCache, FlowFieldKey,
    FlowGridView, FormationLayout, FormationSlot, GridRect, IMPASSABLE_COST, LocalRecomputeStats,
    MUD_TRAVERSAL_COST, PassageId, PassageReservation, PassageReservationTable, PassageSpan,
    ROAD_TRAVERSAL_COST, SlotAssignment, SteeringConfig, SteeringOutput, TurnLookahead,
    UNREACHABLE_COST, UnitRequest, WalkabilityMap, assign_formation_slots,
    generate_formation_slots, steer_crowd_batch, steer_crowd_unit,
};
pub use line_traversal::visit_cell_line;
pub use route::{PathCursor, PathRoute, PathRouteNode, off_map_quick_path, quick_path_points};
pub use schedule::{
    MAX_PENDING_PATH_REQUESTS, PATHFIND_CELLS_PER_FRAME, PATHFIND_QUEUE_LEN, PathRequest,
    PathSchedule, QueuedPath,
};

/// Crate-internal names reached by sibling modules and by `src/tests.rs`
/// through `use super::*;` (the comparator fixtures construct `AStarNode` /
/// `OpenSet` directly).
#[cfg(test)]
use glam::Vec3 as Coord3D;
#[cfg(test)]
pub(crate) use open_set::{AStarNode, OpenSet};
#[cfg(test)]
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod tests;
