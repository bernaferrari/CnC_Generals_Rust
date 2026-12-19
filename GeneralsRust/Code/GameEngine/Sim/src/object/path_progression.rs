//! Path-following progression decisions owned by the simulation.
//!
//! C++ anchors:
//! - `Path::computePointOnPath` closest-segment scan and lead-point selection,
//!   AIPathfind.cpp:732-1014 (segment scan :769-860, passable-lead ordering
//!   :909-993, `distAlongPath` :997-1007).
//! - `Path::computeFlightDistToGoal`, AIPathfind.cpp:1022-1074.
//! - `AIUpdateInterface::getTreatAsAircraftForLocoDistToGoal` /
//!   `getLocomotorDistanceToGoal`, AIUpdate.cpp:2411-2504.
//! - `AIFollowPathState::onEnter` path-extra-distance and projectile precise-Z
//!   latch, AIStates.cpp:3233-3282.
//! - `AIFollowWaypointPathState::calcExtraPathDistance`, AIStates.cpp:3821-3839.
//!
//! Hosts retain only world-dependent facts: receiver/occupancy line probes,
//! path storage mutation, and the object fields that consume these decisions.

use crate::pathfinding::{
    PATHFIND_CELL_SIZE_F, PATHFIND_CLOSE_ENOUGH, PathCursor, PathRoute,
};
use glam::Vec3;

#[inline]
fn horizontal_distance(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}

/// Closest-segment projection on the XZ polyline, starting at `start` in raw
/// node indexes. Returns the closest segment's start-node raw index and its
/// clamped projection parameter.
///
/// C++ AIPathfind.cpp:769-860 scans the optimized node chain. The clamped
/// parameter is the shipped Rust behavior: it is shared by cursor advance and
/// the lead computation so both agree on the same closest point.
pub fn closest_segment_projection(
    pos: Vec3,
    path: &PathRoute,
    start: Option<usize>,
) -> (Option<usize>, f32) {
    let mut best_d2 = f32::MAX;
    let mut best_seg = None;
    let mut best_t = 0.0f32;
    let mut positions = path.iter_from_raw(start);
    let Some((mut a_index, first)) = positions.next() else {
        return (best_seg, best_t);
    };
    let mut a = &first.position;
    for (b_index, node) in positions {
        let b = &node.position;
        let sx = b.x - a.x;
        let sz = b.z - a.z;
        let len_sqr = sx * sx + sz * sz;
        let t = if len_sqr <= 1.0e-8 {
            0.0
        } else {
            let tx = pos.x - a.x;
            let tz = pos.z - a.z;
            ((tx * sx + tz * sz) / len_sqr).clamp(0.0, 1.0)
        };
        let px = a.x + sx * t;
        let pz = a.z + sz * t;
        let dx = pos.x - px;
        let dz = pos.z - pz;
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = Some(a_index);
            best_t = t;
        }
        a = b;
        a_index = b_index;
    }
    (best_seg, best_t)
}

/// Advance an optimized-route cursor by closest-segment projection.
///
/// C++ tracks the path by closest segment with forward projection
/// (AIPathfind.cpp:769-860): intermediate nodes have no arrival radius — only
/// the final goal uses `closeEnoughDist` (AIStates.cpp:1885-1904). Crossing a
/// segment end advances one additional optimized node; stopping mid-segment
/// still advances to that segment's end node.
pub fn advance_path_cursor_by_projection(
    path: &PathRoute,
    mut cursor: PathCursor,
    pos: Vec3,
) -> PathCursor {
    let start = cursor.previous().or(cursor.current());
    let (best_seg, best_t) = closest_segment_projection(pos, path, start);
    let Some(segment) = best_seg else { return cursor };
    let Some(next) = path.node(segment).and_then(|n| n.next_optimized) else {
        return cursor;
    };
    let target = if best_t >= 1.0 {
        path.node(next).and_then(|n| n.next_optimized).unwrap_or(next)
    } else {
        next
    };
    while cursor.current().is_some_and(|i| i < target) {
        cursor.advance(path);
    }
    cursor
}

/// Remaining route distance from `start` in raw node indexes.
///
/// Ground movement uses closest-point winding (`distAlongPath`,
/// AIPathfind.cpp:997-1007). Aircraft/hover movement uses the forward dot
/// projections of `computeFlightDistToGoal` (AIPathfind.cpp:1022-1074).
pub fn route_distance(path: &PathRoute, start: Option<usize>, pos: Vec3, flight: bool) -> f32 {
    let mut points = path.iter_from_raw(start).map(|(_, node)| &node.position);
    let Some(first) = points.next().copied() else { return 0.0 };
    if points.next().is_none() {
        return horizontal_distance(pos, first);
    }
    let pairs = || {
        let points = || path.iter_from_raw(start).map(|(_, node)| &node.position);
        points().zip(points().skip(1))
    };
    if flight {
        return pairs()
            .map(|(a, b)| {
                let dx = b.x - a.x;
                let dz = b.z - a.z;
                let length = (dx * dx + dz * dz).sqrt();
                if length <= 1.0e-8 {
                    0.0
                } else {
                    ((b.x - pos.x) * dx + (b.z - pos.z) * dz).max(0.0) / length
                }
            })
            .sum();
    }
    let mut best_distance = f32::MAX;
    let mut best_index = 0;
    let mut best_t = 0.0;
    for (index, (a, b)) in pairs().enumerate() {
        let dx = b.x - a.x;
        let dz = b.z - a.z;
        let len2 = dx * dx + dz * dz;
        let t = if len2 <= 1.0e-8 {
            0.0
        } else {
            (((pos.x - a.x) * dx + (pos.z - a.z) * dz) / len2).clamp(0.0, 1.0)
        };
        let x = pos.x - (a.x + dx * t);
        let z = pos.z - (a.z + dz * t);
        let d2 = x * x + z * z;
        if d2 < best_distance {
            best_distance = d2;
            best_index = index;
            best_t = t;
        }
    }
    let remaining: f32 = pairs()
        .enumerate()
        .skip(best_index)
        .map(|(index, (a, b))| {
            let length = ((b.x - a.x).powi(2) + (b.z - a.z).powi(2)).sqrt();
            if index == best_index {
                (1.0 - best_t) * length
            } else {
                length
            }
        })
        .sum();
    let off = best_distance.sqrt();
    if off > remaining && remaining > PATHFIND_CLOSE_ENOUGH {
        off
    } else {
        remaining
    }
}

/// Select the geometric lead point on a plain optimized waypoint polyline.
///
/// This is the route-independent half of `Path::computePointOnPath`
/// (AIPathfind.cpp:732-1014). `line_passable` is the host's lazy terrain /
/// occupancy probe; the ordering and arity of probes is part of shipped
/// behavior and must not be reordered.
pub fn select_path_lead(
    pos: Vec3,
    waypoints: &[Vec3],
    cell_size: f32,
    mut line_passable: impl FnMut(Vec3) -> bool,
) -> Vec3 {
    if waypoints.is_empty() {
        return pos;
    }
    if waypoints.len() == 1 {
        return waypoints[0];
    }
    let mut best_d2 = f32::MAX;
    let mut best_seg = 0usize;
    let mut best_t = 0.0f32;
    for i in 0..waypoints.len() - 1 {
        let a = waypoints[i];
        let b = waypoints[i + 1];
        let sx = b.x - a.x;
        let sz = b.z - a.z;
        let len_sqr = sx * sx + sz * sz;
        let t = if len_sqr <= 1.0e-8 {
            0.0
        } else {
            ((pos.x - a.x) * sx + (pos.z - a.z) * sz) / len_sqr
        }
        .clamp(0.0, 1.0);
        let px = a.x + sx * t;
        let pz = a.z + sz * t;
        let dx = pos.x - px;
        let dz = pos.z - pz;
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_t = t;
        }
    }
    let a = waypoints[best_seg];
    let b = waypoints[best_seg + 1];
    let sx = b.x - a.x;
    let sz = b.z - a.z;
    let length = (sx * sx + sz * sz).sqrt();
    let along = best_t * length;
    let k = (best_d2.sqrt() / (3.0 * cell_size)).clamp(0.0, 1.0);
    if line_passable(b) {
        // C++ tries the next segment midpoint when close to the end or more
        // than half-way along the current segment (AIPathfind.cpp:912-953).
        let remaining = length - along;
        if best_seg + 2 < waypoints.len() && (best_t > 0.5 || remaining < 1.0) {
            let p = waypoints[best_seg + 2];
            let mid = Vec3::new((b.x + p.x) * 0.5, b.y, (b.z + p.z) * 0.5);
            if remaining < 1.0 || line_passable(mid) {
                return mid;
            }
        }
        return b;
    }
    // First fallback: halfway from projection to segment end, if passable.
    if k > 0.5 && length > 1.0e-6 {
        let fraction = ((along + 0.5 * (length - along)) / length).clamp(0.0, 1.0);
        let mid = Vec3::new(a.x + sx * fraction, a.y, a.z + sz * fraction);
        if line_passable(mid) {
            return mid;
        }
    }
    // Final fallback: k blends alongPathDist from the projection (k=1) to the
    // segment end (k=0). C++ therefore aims at the next node when on-path.
    let forward = along + (1.0 - k) * (length - along);
    if forward > length {
        return b;
    }
    let fraction = if length > 1.0e-6 { forward / length } else { 0.0 };
    let point = Vec3::new(a.x + sx * fraction, a.y, a.z + sz * fraction);
    if (pos.x - point.x).abs() < 1.0
        && (pos.z - point.z).abs() < 1.0
        && best_seg + 2 < waypoints.len()
    {
        waypoints[best_seg + 2]
    } else {
        point
    }
}

/// Enhanced ground travel stays on the current leg until the vehicle passes
/// the bend or starts following the outgoing leg. A parallel road farther
/// along a switchback cannot steal the cursor through a wall.
pub fn ground_progress(path: &PathRoute, mut cursor: PathCursor, pos: Vec3) -> PathCursor {
    // A fast vehicle can cross several closely spaced samples per tick.
    // Stay on the linked leg, never search for a nearby parallel lane.
    while let Some(a) = cursor.previous().and_then(|i| path.node(i)) {
        let Some(b) = cursor.current().and_then(|i| path.node(i)) else { break };
        let Some(c) = b.next_optimized.and_then(|i| path.node(i)) else { break };
        let incoming = (b.position - a.position).with_y(0.).normalize_or_zero();
        let outgoing = (c.position - b.position).with_y(0.).normalize_or_zero();
        let delta = (pos - b.position).with_y(0.);
        let along = delta.dot(incoming);
        let same_layer = a.layer == b.layer && b.layer == c.layer;
        let rounded = b.can_optimize && same_layer
            && delta.length_squared() <= PATHFIND_CELL_SIZE_F.powi(2)
            && delta.dot(outgoing) > -along;
        if along < 0. && !rounded { break; }
        cursor.advance(path);
        if !same_layer || along < 0. || delta.length_squared() > PATHFIND_CELL_SIZE_F.powi(2) {
            break;
        }
    }
    cursor
}

/// Ease the steering target around an ordinary ground bend. Bound both the
/// approach and departure distances so a long following straight cannot
/// pull the vehicle across the inside of a turn.
fn corner_target(pos: Vec3, a: Vec3, b: Vec3, c: Vec3, cell: f32) -> Vec3 {
    let reach = (horizontal_distance(a, b) * 0.5).min(2. * cell);
    let exit = horizontal_distance(b, c);
    if reach < 0.001 || exit < 0.001 {
        return b;
    }
    let t = (1. - horizontal_distance(pos, b) / reach).clamp(0., 1.);
    let advance = t * t * (3. - 2. * t) * cell.min(exit * 0.5);
    b + Vec3::new(c.x - b.x, 0., c.z - b.z) * (advance / exit)
}

/// Result of route-aware lead selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteLead {
    pub position: Vec3,
    /// Ordinal along the optimized chain containing the closest segment.
    pub ordinal: usize,
    /// Bridge/ground layer requested by the selected route nodes.
    pub layer: Option<u8>,
}

/// Select the lead point on a stored [`PathRoute`], retaining optimized-link
/// order, bridge layers, and `canOptimize` gates.
///
/// This is the route-owned form of `Path::computePointOnPath`
/// (AIPathfind.cpp:732-1014). `line_passable(target, layer)` is host-lazy and
/// executes grid/occupancy reads; all progression ordering stays here.
#[allow(clippy::too_many_arguments)]
pub fn select_route_lead(
    pos: Vec3,
    route: &PathRoute,
    start_ordinal: usize,
    cell_size: f32,
    initial_layer_fallback: Option<u8>,
    object_layer: Option<u8>,
    rules: crate::world_rules::MotionRules,
    mut line_passable: impl FnMut(Vec3, Option<u8>) -> bool,
) -> RouteLead {
    let Some(mut raw) = route.raw_index(start_ordinal) else {
        return RouteLead {
            position: pos,
            ordinal: start_ordinal,
            layer: None,
        };
    };
    let initial_layer = route
        .nodes()
        .first()
        .and_then(|node| node.layer)
        .or(initial_layer_fallback);
    let mut best = None;
    let mut ordinal = start_ordinal;
    while let Some(next) = route.nodes()[raw].next_optimized {
        let a = route.nodes()[raw].position;
        let b = route.nodes()[next].position;
        let (sx, sz) = (b.x - a.x, b.z - a.z);
        let len2 = sx * sx + sz * sz;
        let projected = if len2 <= 1.0e-8 {
            0.0
        } else {
            ((pos.x - a.x) * sx + (pos.z - a.z) * sz) / len2
        };
        if !rules.enhanced() && projected > 1.0 && route.nodes()[next].next_optimized.is_some() {
            raw = next;
            ordinal += 1;
            continue;
        }
        let t = projected.clamp(0.0, 1.0);
        let d2 = (pos.x - a.x - sx * t).powi(2) + (pos.z - a.z - sz * t).powi(2);
        if best
            .as_ref()
            .is_none_or(|(_, _, _, _, distance)| d2 < *distance)
        {
            best = Some((raw, next, ordinal, t, d2));
        }
        // Enhanced callers already projected the active cursor.
        if rules.enhanced() { break; }
        raw = next;
        ordinal += 1;
    }
    let Some((close, next_index, ordinal, t, d2)) = best else {
        return RouteLead {
            position: route.nodes()[raw].position,
            ordinal: start_ordinal,
            layer: initial_layer,
        };
    };
    let a_node = &route.nodes()[close];
    let b_node = &route.nodes()[next_index];
    let mut layer = initial_layer;
    if close
        .checked_sub(1)
        .and_then(|i| route.nodes()[i].layer)
        .is_some_and(|l| l > 1)
    {
        layer = a_node.layer;
    }
    if a_node.layer.is_some_and(|l| l > 1) {
        layer = a_node.layer;
    }
    if b_node.layer.is_some_and(|l| l > 1) {
        layer = b_node.layer;
    }
    let (a, next) = (a_node.position, b_node.position);
    let (sx, sz) = (next.x - a.x, next.z - a.z);
    let length = (sx * sx + sz * sz).sqrt();
    let along = t * length;
    let k = (d2.sqrt() / (3.0 * cell_size)).clamp(0.0, 1.0);
    let result = if line_passable(next, layer) {
        if rules.enhanced() {
            let aim = b_node.next_optimized
                .filter(|_| b_node.can_optimize && a_node.layer == b_node.layer
                    && layer.unwrap_or(1) == 1 && object_layer.unwrap_or(1) == 1)
                .and_then(|i| route.node(i))
                .filter(|c| c.layer == b_node.layer)
                .map(|c| corner_target(pos, a, next, c.position, cell_size))
                .filter(|&p| p != next && line_passable(p, layer))
                .unwrap_or(next);
            return RouteLead { position: aim, ordinal, layer };
        }
        let remaining = length - along;
        let mut try_ahead = t > 0.5
            && b_node.can_optimize
            && a_node.layer == b_node.layer
            && object_layer.is_none_or(|layer| layer == 1);
        if remaining < 1.0 {
            try_ahead = true;
        }
        if let Some(ahead) = b_node.next_optimized.filter(|_| try_ahead) {
            let p = route.nodes()[ahead].position;
            let mid = Vec3::new((next.x + p.x) * 0.5, next.y, (next.z + p.z) * 0.5);
            if remaining < 1.0 || line_passable(mid, b_node.layer) {
                mid
            } else {
                next
            }
        } else {
            next
        }
    } else {
        let candidate = if k > 0.5 && length > 1.0e-6 {
            let fraction = ((along + 0.5 * (length - along)) / length).clamp(0.0, 1.0);
            Some(Vec3::new(a.x + sx * fraction, a.y, a.z + sz * fraction))
        } else {
            None
        };
        if let Some(mid) = candidate.filter(|p| line_passable(*p, layer)) {
            mid
        } else {
            let forward = along + (1.0 - k) * (length - along);
            if forward > length {
                next
            } else {
                let fraction = if length > 1.0e-6 { forward / length } else { 0.0 };
                let point = Vec3::new(a.x + sx * fraction, a.y, a.z + sz * fraction);
                if !rules.enhanced() && (pos.x - point.x).abs() < 1.0 && (pos.z - point.z).abs() < 1.0 {
                    b_node
                        .next_optimized
                        .map_or(point, |i| route.nodes()[i].position)
                } else {
                    point
                }
            }
        }
    };
    RouteLead {
        position: result,
        ordinal,
        layer,
    }
}

/// C++ `Path::computePointOnPath` `distAlongPath` (AIPathfind.cpp:997-1007):
/// remaining polyline from the closest point, raised to the off-path gap when
/// the actor is farther off-path than the remaining winding.
pub fn distance_along_path(pos: Vec3, waypoints: &[Vec3]) -> f32 {
    if waypoints.is_empty() {
        return 0.0;
    }
    if waypoints.len() == 1 {
        return horizontal_distance(pos, waypoints[0]);
    }
    let mut best_d2 = f32::MAX;
    let mut best_seg = 0usize;
    let mut best_t = 0.0f32;
    for i in 0..waypoints.len() - 1 {
        let a = waypoints[i];
        let b = waypoints[i + 1];
        let sx = b.x - a.x;
        let sz = b.z - a.z;
        let len_sqr = sx * sx + sz * sz;
        let t = if len_sqr <= 1.0e-8 {
            0.0
        } else {
            let tx = pos.x - a.x;
            let tz = pos.z - a.z;
            ((tx * sx + tz * sz) / len_sqr).clamp(0.0, 1.0)
        };
        let px = a.x + sx * t;
        let pz = a.z + sz * t;
        let dx = pos.x - px;
        let dz = pos.z - pz;
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_t = t;
        }
    }
    let mut remaining = 0.0f32;
    for i in best_seg..waypoints.len() - 1 {
        let a = waypoints[i];
        let b = waypoints[i + 1];
        let seg = ((b.x - a.x) * (b.x - a.x) + (b.z - a.z) * (b.z - a.z)).sqrt();
        if i == best_seg {
            remaining += (1.0 - best_t) * seg;
        } else {
            remaining += seg;
        }
    }
    let off = best_d2.sqrt();
    if off > remaining && remaining > PATHFIND_CLOSE_ENOUGH {
        off
    } else {
        remaining
    }
}

/// C++ `Path::computeFlightDistToGoal` (AIPathfind.cpp:1022-1074): sum the
/// positive forward projections of each remaining segment. This deliberately
/// does not snap to the nearest later dogleg segment.
pub fn flight_distance_to_goal(pos: Vec3, waypoints: &[Vec3]) -> f32 {
    if waypoints.is_empty() {
        return 0.0;
    }
    if waypoints.len() == 1 {
        return horizontal_distance(pos, waypoints[0]);
    }
    let mut distance = 0.0f32;
    for i in 0..waypoints.len() - 1 {
        let start = waypoints[i];
        let end = waypoints[i + 1];
        let pvx = end.x - start.x;
        let pvz = end.z - start.z;
        let plen = (pvx * pvx + pvz * pvz).sqrt();
        if plen <= 1.0e-8 {
            continue;
        }
        let nx = pvx / plen;
        let nz = pvz / plen;
        let dot = (end.x - pos.x) * nx + (end.z - pos.z) * nz;
        if dot >= 0.0 {
            distance += dot;
        }
    }
    distance
}

/// Facts consumed by `AIUpdateInterface::getLocomotorDistanceToGoal`
/// (AIUpdate.cpp:2411-2504). They are booleans rather than object reads so
/// hosts can supply template/kind/locomotor facts lazily.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocomotorDistanceFacts {
    pub close_enough_dist_3d: bool,
    pub doing_ground_movement: bool,
    pub hover_appearance: bool,
    pub path_extra_distance: f32,
}

/// Decide whether the locomotor uses the loose aircraft/flight distance test.
/// C++ AIUpdate.cpp:2411-2428: non-ground movement, any meaningful
/// path-extra-distance, or a hover locomotor all select aircraft tests.
pub fn evaluate_treat_as_aircraft_for_loco_dist(facts: LocomotorDistanceFacts) -> bool {
    !facts.doing_ground_movement
        || facts.path_extra_distance > PATHFIND_CLOSE_ENOUGH
        || facts.hover_appearance
}

/// Locomotor distance-to-goal metric (AIUpdate.cpp:2430-2504).
///
/// Ground movement compares closest-point winding with straight-line distance
/// to the final node. Aircraft/hover movement compares forward flight
/// projection with that same final-node straight line and takes the shorter.
pub fn evaluate_locomotor_distance_to_goal(
    current: Vec3,
    goal: Vec3,
    path: &PathRoute,
    cursor: PathCursor,
    facts: LocomotorDistanceFacts,
) -> f32 {
    let last = path.last().copied().unwrap_or(goal);
    if facts.close_enough_dist_3d {
        return current.distance(last);
    }
    let start = cursor.previous().or(cursor.current());
    if !evaluate_treat_as_aircraft_for_loco_dist(facts) {
        let straight = horizontal_distance(current, last);
        let along = if path.is_empty() {
            straight
        } else {
            route_distance(path, start, current, false)
        };
        // AIUpdate.cpp:2496-2499. Straight line is to the last node; short or
        // shorter-than-straight remainders use that line.
        if along < PATHFIND_CELL_SIZE_F || along * along < straight * straight {
            return straight;
        }
        return along;
    }
    let straight = horizontal_distance(current, last);
    let flight = if path.is_empty() {
        straight
    } else {
        route_distance(path, start, current, true)
    };
    if flight * flight > straight * straight {
        straight
    } else {
        flight
    }
}

/// Facts for follow-path extra-distance progression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FollowPathExtraDistanceFacts {
    /// Guard/Panic selected follow paths observe completion before refreshing.
    pub active_selected_follow_path: bool,
    pub is_projectile: bool,
    pub is_attack_path: bool,
    pub is_exact_path: bool,
    pub current_extra_distance: f32,
}

/// Decision returned by [`evaluate_follow_path_extra_distance`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FollowPathExtraDistanceDecision {
    pub extra_distance: f32,
    /// C++ only latches precise-Z on; it never clears it here.
    pub latch_precise_z_pos: bool,
}

/// C++ `AIFollowPathState::onEnter` extra-distance progression
/// (AIStates.cpp:3260-3282) plus the shipped Rust contact-approach retention
/// and exact-waypoint-path variant. Hosts apply `extra_distance` and latch
/// precise-Z; all branch ordering and arithmetic are sim-owned.
pub fn evaluate_follow_path_extra_distance(
    path: &PathRoute,
    cursor: PathCursor,
    facts: FollowPathExtraDistanceFacts,
) -> FollowPathExtraDistanceDecision {
    if facts.active_selected_follow_path {
        return FollowPathExtraDistanceDecision {
            extra_distance: facts.current_extra_distance,
            latch_precise_z_pos: false,
        };
    }
    let on_last = !path.is_empty()
        && cursor
            .current()
            .and_then(|i| path.node(i))
            .and_then(|node| node.next_optimized)
            .is_none();
    let latch_precise_z_pos = facts.is_projectile && on_last;
    if facts.is_attack_path
        && (facts.current_extra_distance - 10.0 * PATHFIND_CELL_SIZE_F).abs() < 0.01
    {
        return FollowPathExtraDistanceDecision {
            extra_distance: facts.current_extra_distance,
            latch_precise_z_pos,
        };
    }
    if facts.is_exact_path {
        return FollowPathExtraDistanceDecision {
            extra_distance: waypoint_link_extra_distance(path, cursor),
            latch_precise_z_pos,
        };
    }
    let mut points = path
        .iter_from_raw(cursor.current())
        .map(|(_, node)| &node.position);
    let extra_distance = match (points.next(), points.next()) {
        (Some(goal), Some(next)) => {
            let dx = next.x - goal.x;
            let dz = next.z - goal.z;
            let mut offset = (dx * dx + dz * dz).sqrt();
            if points.next().is_some() {
                offset += 4.0 * PATHFIND_CELL_SIZE_F;
            }
            offset
        }
        _ => 0.0,
    };
    FollowPathExtraDistanceDecision {
        extra_distance,
        latch_precise_z_pos,
    }
}

/// C++ `AIFollowWaypointPathState::calcExtraPathDistance`
/// (AIStates.cpp:3821-3839): one tenth of a cell plus up to five waypoint
/// links. Rust stores the already admitted waypoint links as route nodes.
pub fn waypoint_link_extra_distance(path: &PathRoute, cursor: PathCursor) -> f32 {
    let mut points = path
        .iter_from_raw(cursor.current())
        .map(|(_, node)| &node.position);
    let mut extra = PATHFIND_CELL_SIZE_F / 10.0;
    if let Some(mut cur) = points.next() {
        for next in points.take(5) {
            let dx = next.x - cur.x;
            let dz = next.z - cur.z;
            extra += (dx * dx + dz * dz).sqrt();
            cur = next;
        }
    }
    extra
}


/// Post-integration cursor progression when the locomotor reaches its lead.
/// The projection advance is authoritative; if the closest projection has not
/// moved beyond the current node, reaching the lead still counts as reaching
/// that node and consumes exactly one optimized edge.
pub fn advance_path_cursor_after_lead_reach(
    path: &PathRoute,
    cursor: PathCursor,
    pos: Vec3,
) -> PathCursor {
    let advanced = advance_path_cursor_by_projection(path, cursor, pos);
    if advanced != cursor {
        return advanced;
    }
    let mut cursor = cursor;
    cursor.advance(path);
    cursor
}

/// Final-goal admission from `AIInternalMoveToState::update`
/// (AIStates.cpp:1885-1904). The locomotor metric must be inside
/// `close_enough`; ground movement also refuses to plant when horizontal
/// distance to the final path node exceeds four pathfinding cells.
pub fn evaluate_final_path_arrival(
    locomotor_distance_to_goal: f32,
    close_enough: f32,
    horizontal_distance_to_final_node: f32,
    z_motive: bool,
) -> bool {
    locomotor_distance_to_goal < close_enough
        && (z_motive || horizontal_distance_to_final_node <= 4.0 * PATHFIND_CELL_SIZE_F)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(points: &[(f32, f32)]) -> PathRoute {
        PathRoute::from_coords(
            points
                .iter()
                .map(|&(x, z)| Vec3::new(x, 0.0, z))
                .collect(),
        )
    }

    #[test]
    fn passes_dense_samples_without_steering_back_or_skipping_the_goal() {
        let path = route(&[(0., 0.), (1., 0.), (1.5, 0.), (2., 0.), (3., 0.)]);
        let cursor = ground_progress(&path, path.cursor_at_ordinal(1), Vec3::X * 2.5);
        assert_eq!(cursor.current(), Some(4));
    }

    #[test]
    fn cursor_projection_crossing_segment_end_advances_past_end_node() {
        // C++ AIPathfind.cpp:769-860 / AIStates.cpp:1885-1904: intermediate
        // nodes have no radius; projection across the end advances the cursor.
        let path = route(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        let cursor = path.cursor_start();
        let advanced = advance_path_cursor_by_projection(
            &path,
            cursor,
            Vec3::new(10.0, 0.0, 1.0),
        );
        assert_eq!(advanced.current(), Some(2));
        assert_eq!(advanced.previous(), Some(1));
    }

    #[test]
    fn cursor_projection_mid_segment_advances_only_to_segment_end() {
        let path = route(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        let cursor = path.cursor_start();
        let advanced = advance_path_cursor_by_projection(
            &path,
            cursor,
            Vec3::new(6.0, 0.0, 0.5),
        );
        assert_eq!(advanced.current(), Some(1));
        assert_eq!(advanced.previous(), Some(0));
    }

    #[test]
    fn route_distance_uses_closest_point_winding_for_ground() {
        // distAlongPath AIPathfind.cpp:997-1007: at the midpoint of a right
        // angle, remaining is half the first leg plus the full second leg.
        let path = route(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)]);
        let remaining = route_distance(
            &path,
            Some(0),
            Vec3::new(50.0, 0.0, 0.0),
            false,
        );
        assert!((remaining - 150.0).abs() < 0.001, "remaining={remaining}");
    }

    #[test]
    fn route_distance_uses_forward_projection_for_flight() {
        // computeFlightDistToGoal AIPathfind.cpp:1022-1074: dogleg shortcut
        // does not snap to the later segment; projections remain 50+50.
        let path = route(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)]);
        let remaining = route_distance(
            &path,
            Some(0),
            Vec3::new(50.0, 0.0, 50.0),
            true,
        );
        assert!((remaining - 100.0).abs() < 0.001, "remaining={remaining}");
    }

    #[test]
    fn blocked_on_path_lead_heads_for_next_node() {
        // AIPathfind.cpp:969-993: k == 0 advances alongPathDist to segment
        // end, so a blocked on-path actor still heads for the next node.
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(100.0, 0.0, 0.0);
        let lead = select_path_lead(Vec3::new(20.0, 0.0, 0.0), &[a, b], 10.0, |_| false);
        assert_eq!(lead, b);
    }

    #[test]
    fn blocked_far_off_path_lead_heads_for_projection() {
        // k == 1 at three cells off the path leaves alongPathDist at the
        // projection rather than the segment end.
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(100.0, 0.0, 0.0);
        let pos = Vec3::new(40.0, 0.0, 30.0);
        let lead = select_path_lead(pos, &[a, b], 10.0, |_| false);
        assert_eq!(lead, Vec3::new(40.0, 0.0, 0.0));
    }

    #[test]
    fn clear_path_lead_is_next_node_not_projection() {
        // AIPathfind.cpp:909-953 tries the next node first whenever the line
        // is passable; offset does not pull the lead back to the projection.
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(100.0, 0.0, 0.0);
        let pos = Vec3::new(40.0, 0.0, 20.0);
        let lead = select_path_lead(pos, &[a, b], 10.0, |_| true);
        assert_eq!(lead, b);
    }

    #[test]
    fn locomotor_ground_distance_compares_winding_and_straight() {
        let path = route(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)]);
        let facts = LocomotorDistanceFacts {
            close_enough_dist_3d: false,
            doing_ground_movement: true,
            hover_appearance: false,
            path_extra_distance: 0.0,
        };
        let distance = evaluate_locomotor_distance_to_goal(
            Vec3::new(50.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 100.0),
            &path,
            path.cursor_start(),
            facts,
        );
        assert!((distance - 150.0).abs() < 0.001, "distance={distance}");
    }

    #[test]
    fn locomotor_extra_distance_forces_aircraft_metric() {
        assert!(evaluate_treat_as_aircraft_for_loco_dist(
            LocomotorDistanceFacts {
                close_enough_dist_3d: false,
                doing_ground_movement: true,
                hover_appearance: false,
                path_extra_distance: PATHFIND_CLOSE_ENOUGH + 0.1,
            }
        ));
        assert!(evaluate_treat_as_aircraft_for_loco_dist(
            LocomotorDistanceFacts {
                close_enough_dist_3d: false,
                doing_ground_movement: true,
                hover_appearance: true,
                path_extra_distance: 0.0,
            }
        ));
    }

    #[test]
    fn follow_path_extra_distance_counts_next_leg_and_four_cell_lookahead() {
        // AIStates.cpp:3260-3273: next segment length, plus four cells when a
        // following position exists.
        let path = route(&[(0.0, 0.0), (30.0, 0.0), (30.0, 40.0), (70.0, 40.0)]);
        let decision = evaluate_follow_path_extra_distance(
            &path,
            path.cursor_start(),
            FollowPathExtraDistanceFacts {
                active_selected_follow_path: false,
                is_projectile: false,
                is_attack_path: false,
                is_exact_path: false,
                current_extra_distance: 0.0,
            },
        );
        assert!((decision.extra_distance - 70.0).abs() < 0.001);
        assert!(!decision.latch_precise_z_pos);
    }

    #[test]
    fn follow_path_projectile_on_last_segment_latches_precise_z() {
        // AIStates.cpp:3275-3282: projectile last segment turns precise-Z on.
        let path = route(&[(0.0, 0.0), (30.0, 0.0)]);
        let mut cursor = path.cursor_start();
        cursor.advance(&path);
        let decision = evaluate_follow_path_extra_distance(
            &path,
            cursor,
            FollowPathExtraDistanceFacts {
                active_selected_follow_path: false,
                is_projectile: true,
                is_attack_path: false,
                is_exact_path: false,
                current_extra_distance: 0.0,
            },
        );
        assert_eq!(decision.extra_distance, 0.0);
        assert!(decision.latch_precise_z_pos);
    }

    #[test]
    fn attack_contact_extra_distance_is_retained() {
        // Shipped Rust behavior retains the ten-cell attack-contact approach
        // so the locomotor does not brake before the hit.
        let path = route(&[(0.0, 0.0), (30.0, 0.0), (30.0, 40.0)]);
        let current = 10.0 * PATHFIND_CELL_SIZE_F;
        let decision = evaluate_follow_path_extra_distance(
            &path,
            path.cursor_start(),
            FollowPathExtraDistanceFacts {
                active_selected_follow_path: false,
                is_projectile: false,
                is_attack_path: true,
                is_exact_path: false,
                current_extra_distance: current,
            },
        );
        assert_eq!(decision.extra_distance, current);
    }

    #[test]
    fn waypoint_link_extra_distance_uses_cell_tenth_plus_five_links() {
        // AIStates.cpp:3821-3839.
        let path = route(&[
            (0.0, 0.0),
            (10.0, 0.0),
            (20.0, 0.0),
            (30.0, 0.0),
            (40.0, 0.0),
            (50.0, 0.0),
            (60.0, 0.0),
        ]);
        let extra = waypoint_link_extra_distance(&path, path.cursor_start());
        assert!((extra - 51.0).abs() < 0.001, "extra={extra}");
    }
    #[test]
    fn lead_reach_without_projection_progress_consumes_one_node() {
        let path = route(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        let cursor = path.cursor_start();
        let advanced = advance_path_cursor_after_lead_reach(
            &path,
            cursor,
            Vec3::new(0.0, 0.0, 0.0),
        );
        assert_eq!(advanced.current(), Some(1));
    }

    #[test]
    fn final_arrival_requires_close_metric_and_ground_sanity() {
        assert!(evaluate_final_path_arrival(1.0, 2.0, 4.0 * PATHFIND_CELL_SIZE_F, false));
        assert!(!evaluate_final_path_arrival(1.0, 2.0, 4.0 * PATHFIND_CELL_SIZE_F + 0.1, false));
        assert!(evaluate_final_path_arrival(1.0, 2.0, 100.0, true));
        assert!(!evaluate_final_path_arrival(2.0, 2.0, 0.0, true));
    }

}
