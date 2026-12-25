//! C++ `PathfindLayer` wall footprint and bridge AABB cell classification.
//!
//! Dead compatibility helpers (`is_point_on_wall`, `wall_corner_count`,
//! `classify_wall_map_cell`, `classify_layer_map_cell`) were removed.

use super::{PATHFIND_CELL_SIZE_F, PathfindCellType};
use crate::common::{Coord3D, ICoord2D};
use game_engine::system::geometry::GeometryType;

