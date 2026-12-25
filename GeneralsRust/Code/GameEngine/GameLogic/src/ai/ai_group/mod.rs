//! C++ `AIGroup.cpp` helpers extracted from leftover `group.rs`.
//!
//! Keep `AIGroup` methods in `group.rs` (residual include_str scans).

use crate::common::Coord3D;
use crate::path::PATHFIND_CELL_SIZE_F;
use crate::terrain::get_terrain_logic;

/// C++ `STD_WAYPOINT_CLAMP_MARGIN` (`PATHFIND_CELL_SIZE_F * 4`).
pub const STD_WAYPOINT_CLAMP_MARGIN: f32 = PATHFIND_CELL_SIZE_F * 4.0;
/// C++ `STD_AIRCRAFT_EXTRA_MARGIN` (`PATHFIND_CELL_SIZE_F * 10`).
pub const STD_AIRCRAFT_EXTRA_MARGIN: f32 = PATHFIND_CELL_SIZE_F * 10.0;

const CIRCLE: f32 = 2.0 * std::f32::consts::PI;

