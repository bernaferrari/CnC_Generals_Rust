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

/// Closest-point result in the native XY path representation. Layer is a raw
/// C++ layer ordinal so host-only leftover layer values above `LAYER_WALL` are
/// preserved exactly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XyClosestPointOnPath {
    pub dist_along_path: f32,
    pub pos_on_path: Vec3,
    pub layer: u8,
}

impl Default for XyClosestPointOnPath {
    fn default() -> Self {
        Self {
            dist_along_path: 0.0,
            pos_on_path: Vec3::ZERO,
            layer: 1,
        }
    }
}

/// Nonserialized `m_cpop*` cache state. Path storage remains host-owned, but
/// the cache policy and all decision use of it are sim-owned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XyPathProgressCache {
    pub valid: bool,
    pub countdown: i32,
    pub input: Vec3,
    pub output: XyClosestPointOnPath,
}

impl Default for XyPathProgressCache {
    fn default() -> Self {
        Self {
            valid: false,
            countdown: XY_CPOP_MAX_CACHE,
            input: Vec3::ZERO,
            output: XyClosestPointOnPath::default(),
        }
    }
}

impl XyPathProgressCache {
    pub fn invalidate(&mut self) {
        self.valid = false;
        self.countdown = XY_CPOP_MAX_CACHE;
    }
}

/// C++ `Path::MAX_CPOP`.
pub const XY_CPOP_MAX_CACHE: i32 = 20;

fn xy_really_close(a: Vec3, b: Vec3) -> bool {
    const CLOSE_ENOUGH: f32 = 0.1;
    (a.x - b.x).abs() <= CLOSE_ENOUGH
        && (a.y - b.y).abs() <= CLOSE_ENOUGH
        && (a.z - b.z).abs() <= CLOSE_ENOUGH
}

/// Lazy node facts for one optimized XY path chain. Keys remain host-owned;
/// implementations may use SlotMap keys, indices, or any copyable identity.
pub trait XyOptimizedPathView {
    type Key: Copy + Eq;

    fn contains_node(&self, key: Self::Key) -> bool;
    fn node_position(&self, key: Self::Key) -> Vec3;
    fn node_layer(&self, key: Self::Key) -> u8;
    fn node_previous(&self, key: Self::Key) -> Option<Self::Key>;
    fn node_next_optimized(&self, key: Self::Key) -> Option<Self::Key>;
    fn node_next_direction_2d(&self, key: Self::Key) -> (f32, f32);
    fn node_next_length_2d(&self, key: Self::Key) -> f32;
    fn node_can_optimize(&self, key: Self::Key) -> bool;
}

/// Lazy world probes used by `computePointOnPath`. The method order and arity
/// are observable behavior; implementors must not perform additional world
/// reads beyond the probe itself.
pub trait XyPathMovementContext {
    fn object_layer(&mut self) -> u8;
    fn is_line_passable(&mut self, layer: u8, from: Vec3, to: Vec3) -> bool;
    fn set_debug_path_position(&mut self, position: Vec3);
}

/// Native XY `Path::computePointOnPath` decision procedure
/// (AIPathfind.cpp:732-1014). This intentionally preserves the native
/// GameLogic behavior of raising `distAlongPath` to the displacement of the
/// selected lead point (C++ :999-1007), which is distinct from the Main host's
/// older closest-projection adapter.
pub fn compute_xy_point_on_path<R, C>(
    path: &R,
    head: Option<R::Key>,
    tail: Option<R::Key>,
    pos: Vec3,
    cache: &mut XyPathProgressCache,
    context: &mut C,
) -> XyClosestPointOnPath
where
    R: XyOptimizedPathView,
    C: XyPathMovementContext,
{
    let mut out = XyClosestPointOnPath::default();
    let Some(head) = head else {
        cache.valid = false;
        return out;
    };
    out.layer = path.node_layer(head);
    if cache.valid && cache.countdown > 0 && xy_really_close(pos, cache.input) {
        cache.countdown -= 1;
        return cache.output;
    }
    cache.countdown = XY_CPOP_MAX_CACHE;
    out.pos_on_path = tail.map_or(Vec3::ZERO, |key| path.node_position(key));

    let mut closest = None;
    let mut closest_distance_squared = 99_999_999.9_f32;
    let mut total_length = 0.0;
    let mut length_to_position = 0.0;
    let mut previous_key = head;
    while let Some(next_key) = path.node_next_optimized(previous_key) {
        let previous_pos = path.node_position(previous_key);
        let next_pos = path.node_position(next_key);
        let direction = path.node_next_direction_2d(previous_key);
        let length = path.node_next_length_2d(previous_key);
        let dx = pos.x - previous_pos.x;
        let dy = pos.y - previous_pos.y;
        let mut along = direction.0 * dx + direction.1 * dy;
        let point;
        if along < 0.0 {
            along = 0.0;
            point = previous_pos;
        } else if along > length {
            if path.node_next_optimized(next_key).is_some() {
                total_length += length;
                previous_key = next_key;
                continue;
            }
            along = length;
            point = next_pos;
        } else {
            point = Vec3::new(
                previous_pos.x + along * direction.0,
                previous_pos.y + along * direction.1,
                0.0,
            );
        }
        let offset_x = pos.x - point.x;
        let offset_y = pos.y - point.y;
        let distance_squared = offset_x * offset_x + offset_y * offset_y;
        if distance_squared < closest_distance_squared {
            closest_distance_squared = distance_squared;
            closest = Some(previous_key);
            out.pos_on_path = point;
            length_to_position = total_length + along;
        }
        total_length += length;
        previous_key = next_key;
    }

    if let Some(close_key) = closest {
        let close_pos = path.node_position(close_key);
        let close_layer = path.node_layer(close_key);
        let next_key = path
            .node_next_optimized(close_key)
            .expect("closest segment has a successor");
        let next_pos = path.node_position(next_key);
        let next_layer = path.node_layer(next_key);
        let direction = path.node_next_direction_2d(close_key);
        let length = path.node_next_length_2d(close_key);
        if path
            .node_previous(close_key)
            .is_some_and(|key| path.node_layer(key) > 1)
        {
            out.layer = close_layer;
        }
        if close_layer > 1 {
            out.layer = close_layer;
        }
        if next_layer > 1 {
            out.layer = next_layer;
        }
        let dx = pos.x - close_pos.x;
        let dy = pos.y - close_pos.y;
        let mut along = direction.0 * dx + direction.1 * dy;
        if along < 0.0 {
            along = 0.0;
        }
        let offset_squared = dx * dx + dy * dy - along * along;
        let offset = if offset_squared <= 0.0 {
            0.0
        } else {
            offset_squared.sqrt()
        };
        let mut k = (offset / (3.0 * crate::pathfinding::PATHFIND_CELL_SIZE_F)).min(1.0);
        let mut got_position = false;
        if context.is_line_passable(out.layer, pos, next_pos) {
            out.pos_on_path = next_pos;
            got_position = true;
            let mut try_ahead = along > length * 0.5;
            if !path.node_can_optimize(next_key) || close_layer != next_layer {
                try_ahead = false;
            }
            if context.object_layer() != 1 {
                try_ahead = false;
            }
            let very_close = length - along < 1.0;
            if very_close {
                try_ahead = true;
            }
            if try_ahead {
                if let Some(ahead_key) = path.node_next_optimized(next_key) {
                    let ahead_pos = path.node_position(ahead_key);
                    let candidate = Vec3::new(
                        (next_pos.x + ahead_pos.x) * 0.5,
                        (next_pos.y + ahead_pos.y) * 0.5,
                        next_pos.z,
                    );
                    if very_close || context.is_line_passable(next_layer, pos, candidate) {
                        out.pos_on_path = candidate;
                    }
                }
            }
        } else if k > 0.5 {
            let try_distance = along + 0.5 * (length - along);
            out.pos_on_path = Vec3::new(
                close_pos.x + try_distance * direction.0,
                close_pos.y + try_distance * direction.1,
                close_pos.z,
            );
            if context.is_line_passable(out.layer, pos, out.pos_on_path) {
                k = 0.5;
                got_position = true;
            }
        }
        along += (1.0 - k) * (length - along);
        if !got_position {
            if along > length {
                out.pos_on_path = next_pos;
            } else {
                out.pos_on_path = Vec3::new(
                    close_pos.x + along * direction.0,
                    close_pos.y + along * direction.1,
                    close_pos.z,
                );
                if (pos.x - out.pos_on_path.x).abs() < 1.0
                    && (pos.y - out.pos_on_path.y).abs() < 1.0
                {
                    if let Some(ahead_key) = path.node_next_optimized(next_key) {
                        out.pos_on_path = path.node_position(ahead_key);
                    }
                }
            }
        }
    }
    context.set_debug_path_position(out.pos_on_path);
    out.dist_along_path = total_length - length_to_position;
    let dx = out.pos_on_path.x - pos.x;
    let dy = out.pos_on_path.y - pos.y;
    let displacement = (dx * dx + dy * dy).sqrt();
    if displacement > out.dist_along_path && out.dist_along_path > PATHFIND_CLOSE_ENOUGH {
        out.dist_along_path = displacement;
    }
    cache.input = pos;
    cache.output = out;
    cache.valid = true;
    out
}

/// Decision result for `computeFlightDistToGoal`, including the nonserialized
/// recent-start cursor update C++ performs while walking the optimized chain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XyFlightCourseDecision<Key> {
    pub distance: f32,
    pub goal: Vec3,
    pub recent_start: Option<Key>,
}

/// Native XY `Path::computeFlightDistToGoal` decision procedure
/// (AIPathfind.cpp:1022-1074). Positive forward projections are summed; the
/// first unpassed node becomes the recent start only while no positive leg has
/// been found.
pub fn evaluate_xy_flight_course<R>(
    path: &R,
    head: Option<R::Key>,
    recent_start: Option<R::Key>,
    pos: Vec3,
) -> XyFlightCourseDecision<R::Key>
where
    R: XyOptimizedPathView,
{
    let Some(head) = head else {
        return XyFlightCourseDecision {
            distance: 0.0,
            goal: Vec3::ZERO,
            recent_start,
        };
    };
    let mut current_key = recent_start
        .filter(|key| path.contains_node(*key))
        .unwrap_or(head);
    let mut new_recent_start = Some(current_key);
    let mut next_key = path.node_next_optimized(current_key);
    let mut goal = path.node_position(current_key);
    let mut distance = 0.0;
    let mut use_next = true;
    while let Some(next) = next_key {
        let start = path.node_position(current_key);
        let end = path.node_position(next);
        if use_next {
            goal = end;
        }
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let length = (dx * dx + dy * dy).sqrt();
        let (dir_x, dir_y) = if length > 0.0 {
            (dx / length, dy / length)
        } else {
            (0.0, 0.0)
        };
        let dot = (end.x - pos.x) * dir_x + (end.y - pos.y) * dir_y;
        if dot >= 0.0 {
            distance += dot;
            use_next = false;
        } else if use_next {
            new_recent_start = Some(next);
        }
        current_key = next;
        next_key = path.node_next_optimized(current_key);
    }
    XyFlightCourseDecision {
        distance,
        goal,
        recent_start: new_recent_start,
    }
}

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

    impl XyOptimizedPathView for TestPath {
        type Key = usize;
        fn contains_node(&self, key: usize) -> bool {
            self.positions.contains_key(&key)
        }
        fn node_position(&self, key: usize) -> Vec3 {
            self.positions[&key]
        }
        fn node_layer(&self, _key: usize) -> u8 {
            1
        }
        fn node_previous(&self, key: usize) -> Option<usize> {
            key.checked_sub(1)
        }
        fn node_next_optimized(&self, key: usize) -> Option<usize> {
            self.next.get(&key).copied()
        }
        fn node_next_direction_2d(&self, key: usize) -> (f32, f32) {
            self.dirs.get(&key).copied().unwrap_or((0.0, 0.0))
        }
        fn node_next_length_2d(&self, key: usize) -> f32 {
            self.lengths.get(&key).copied().unwrap_or(0.0)
        }
        fn node_can_optimize(&self, key: usize) -> bool {
            self.can_optimize.get(&key).copied().unwrap_or(false)
        }
    }

    #[derive(Default)]
    struct TestContext {
        passable: bool,
        probes: Vec<(u8, Vec3, Vec3)>,
        debug: Vec<Vec3>,
    }

    impl XyPathMovementContext for TestContext {
        fn object_layer(&mut self) -> u8 {
            1
        }
        fn is_line_passable(&mut self, layer: u8, from: Vec3, to: Vec3) -> bool {
            self.probes.push((layer, from, to));
            self.passable
        }
        fn set_debug_path_position(&mut self, position: Vec3) {
            self.debug.push(position);
        }
    }

    #[test]
    fn xy_blocked_on_path_lead_heads_for_next_node() {
        let path = TestPath::chain(&[(0.0, 0.0), (100.0, 0.0)]);
        let mut cache = XyPathProgressCache::default();
        let mut context = TestContext::default();
        let out = compute_xy_point_on_path(
            &path,
            Some(0),
            Some(1),
            Vec3::new(20.0, 0.0, 0.0),
            &mut cache,
            &mut context,
        );
        assert_eq!(out.pos_on_path, Vec3::new(100.0, 0.0, 0.0));
        assert!(cache.valid);
    }

    #[test]
    fn xy_cpop_cache_reuses_close_input_and_decrements_countdown() {
        let path = TestPath::chain(&[(0.0, 0.0), (100.0, 0.0)]);
        let mut cache = XyPathProgressCache::default();
        let mut context = TestContext {
            passable: true,
            probes: Vec::new(),
            debug: Vec::new(),
        };
        let first = compute_xy_point_on_path(
            &path,
            Some(0),
            Some(1),
            Vec3::new(20.0, 0.0, 0.0),
            &mut cache,
            &mut context,
        );
        let probe_count = context.probes.len();
        let second = compute_xy_point_on_path(
            &path,
            Some(0),
            Some(1),
            Vec3::new(20.05, 0.0, 0.0),
            &mut cache,
            &mut context,
        );
        assert_eq!(first, second);
        assert_eq!(context.probes.len(), probe_count);
        assert_eq!(cache.countdown, XY_CPOP_MAX_CACHE - 1);
    }

    #[test]
    fn xy_flight_course_updates_recent_start_only_until_forward_leg() {
        let path = TestPath::chain(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]);
        let decision = evaluate_xy_flight_course(
            &path,
            Some(0),
            Some(0),
            Vec3::new(12.0, 0.0, 0.0),
        );
        assert!((decision.distance - 8.0).abs() < 0.001);
        assert_eq!(decision.goal, Vec3::new(20.0, 0.0, 0.0));
        assert_eq!(decision.recent_start, Some(1));
    }
}
