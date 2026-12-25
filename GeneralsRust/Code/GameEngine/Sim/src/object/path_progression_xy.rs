//! XY-ground-plane path-progression decisions used by the native GameLogic
//! path object.
//!
//! C++ anchors are the same as the XZ host adapter: `Path::computePointOnPath`
//! (AIPathfind.cpp:732-1014, cache invalidation at :743-757 and lead probes at
//! :909-993) and `Path::computeFlightDistToGoal` (AIPathfind.cpp:1022-1074).
//! The native GameLogic crate stores paths in C++ coordinate order (ground in
//! X/Y, height in Z). This module keeps every branch and probe ordering here;
//! hosts provide node facts and terrain/occupancy probes lazily.

use crate::pathfinding::PATHFIND_CLOSE_ENOUGH;
use glam::Vec3;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct TestPath {
        positions: HashMap<usize, Vec3>,
        next: HashMap<usize, usize>,
        lengths: HashMap<usize, f32>,
        dirs: HashMap<usize, (f32, f32)>,
        can_optimize: HashMap<usize, bool>,
    }

    impl TestPath {
        fn chain(points: &[(f32, f32)]) -> Self {
            let mut path = Self {
                positions: HashMap::new(),
                next: HashMap::new(),
                lengths: HashMap::new(),
                dirs: HashMap::new(),
                can_optimize: HashMap::new(),
            };
            for (i, &(x, y)) in points.iter().enumerate() {
                path.positions.insert(i, Vec3::new(x, y, 0.0));
                path.can_optimize.insert(i, true);
                if i + 1 < points.len() {
                    let (nx, ny) = points[i + 1];
                    let dx = nx - x;
                    let dy = ny - y;
                    let len = (dx * dx + dy * dy).sqrt();
                    path.next.insert(i, i + 1);
                    path.lengths.insert(i, len);
                    path.dirs.insert(i, (dx / len, dy / len));
                }
            }
            path
        }
    }

    #[derive(Default)]
    struct TestContext {
        passable: bool,
        probes: Vec<(u8, Vec3, Vec3)>,
        debug: Vec<Vec3>,
    }

}
