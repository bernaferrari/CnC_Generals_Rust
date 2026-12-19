//! C++ `PathfindLayer` wall footprint and bridge AABB cell classification.
//!
//! Dead compatibility helpers (`is_point_on_wall`, `wall_corner_count`,
//! `classify_wall_map_cell`, `classify_layer_map_cell`) were removed.

use super::{PATHFIND_CELL_SIZE_F, PathfindCellType};
use crate::common::{Coord3D, ICoord2D};
use game_engine::system::geometry::GeometryType;

/// Frozen geometry from the identity resolved by the driving GameLogic.
#[derive(Clone, Copy)]
pub(crate) struct WallFootprint {
    position: Coord3D,
    major: f32,
    minor: f32,
    sin: f32,
    cos: f32,
    pub(crate) bounds: game_engine::system::geometry::GeometryRegion2D,
}

impl WallFootprint {
    pub(crate) fn from_object(wall: &crate::object::Object) -> Self {
        let position = *wall.get_position();
        let geometry = wall.get_geometry_info();
        let major = geometry.get_major_radius();
        let minor = if geometry.get_geometry_type() == GeometryType::Sphere {
            major
        } else {
            geometry.get_minor_radius()
        };
        let orientation = wall.get_orientation();
        let (sin, cos) = (-orientation).sin_cos();
        let center = game_engine::system::Point3D::new(position.x, position.y, position.z);
        Self {
            position,
            major,
            minor,
            sin,
            cos,
            bounds: geometry.shape.get_2d_bounds(&center, orientation),
        }
    }

    /// C++ PathfindLayer::isPointOnWall compares the inverse-rotated axes.
    pub(crate) fn contains(&self, point: &Coord3D) -> bool {
        let x = point.x - self.position.x;
        let y = point.y - self.position.y;
        (x * self.cos - y * self.sin).abs() <= self.major
            && (x * self.sin + y * self.cos).abs() <= self.minor
    }
}

/// World-space corners of pathfind cell `(i, j)` — C++ classify*MapCell.
#[inline]
pub fn cell_corners(i: i32, j: i32) -> [Coord3D; 4] {
    let x0 = i as f32 * PATHFIND_CELL_SIZE_F;
    let y0 = j as f32 * PATHFIND_CELL_SIZE_F;
    let x1 = x0 + PATHFIND_CELL_SIZE_F;
    let y1 = y0 + PATHFIND_CELL_SIZE_F;
    [
        Coord3D::new(x0, y0, 0.0),
        Coord3D::new(x0, y1, 0.0),
        Coord3D::new(x1, y1, 0.0),
        Coord3D::new(x1, y0, 0.0),
    ]
}

/// Approximate C++ 4-corner bridge-polygon count when only the layer AABB exists.
/// Interior cells → 4 (deck). Edge → 2. Corner → 1. Outside → 0.
pub fn aabb_deck_corner_count(cell_x: i32, cell_y: i32, lo: ICoord2D, hi: ICoord2D) -> u32 {
    if cell_x < lo.x || cell_x > hi.x || cell_y < lo.y || cell_y > hi.y {
        return 0;
    }
    let edge_x = cell_x == lo.x || cell_x == hi.x;
    let edge_y = cell_y == lo.y || cell_y == hi.y;
    match (edge_x, edge_y) {
        (false, false) => 4,
        (true, true) => 1,
        _ => 2,
    }
}

/// Per-cell type for a bridge AABB (pathfind_complete `BridgeLayer` matrix).
pub fn classify_bridge_aabb_cell(
    cell_x: i32,
    cell_y: i32,
    lo: ICoord2D,
    hi: ICoord2D,
    start: ICoord2D,
    end: ICoord2D,
    destroyed: bool,
) -> Option<PathfindCellType> {
    if destroyed {
        return Some(PathfindCellType::BridgeImpassable);
    }
    let count = aabb_deck_corner_count(cell_x, cell_y, lo, hi);
    let is_entry = (cell_x == start.x && cell_y == start.y) || (cell_x == end.x && cell_y == end.y);
    match count {
        4 => Some(PathfindCellType::Clear),
        0 => None,
        _ if is_entry => Some(PathfindCellType::Clear),
        _ => Some(PathfindCellType::BridgeImpassable),
    }
}
