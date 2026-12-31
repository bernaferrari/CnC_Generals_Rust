//! C++ Path and PathNode state after a search accepts or composes a route.
use super::PathfindLayerEnum;
use generals_game_domain::primitives::Region3D;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// C++ AIUpdate.cpp:1663–1671 takes a quick path when both points are
/// outside the receiving terrain's horizontal bounds (world Z is up).
pub fn off_map_quick_path(extent: &Region3D, start: Vec3, destination: Vec3) -> bool {
    !extent.is_in_region_no_z(&destination) && !extent.is_in_region_no_z(&start)
}

/// C++ AIUpdate.cpp:1624–1630 starts the two-point route at destination height.
pub fn quick_path_points(mut start: Vec3, destination: Vec3) -> [Vec3; 2] {
    start.z = destination.z;
    [start, destination]
}

/// One owned C++ PathNode. Raw predecessor/successor are adjacent in `nodes`;
/// optimized links skip raw nodes without discarding them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathRouteNode {
    pub position: Vec3,
    pub layer: Option<u8>,
    pub can_optimize: bool,
    pub next_optimized: Option<usize>,
}

/// One movement cursor on the optimized chain, using raw-node indices.
/// `current == usize::MAX` denotes no current node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PathCursor {
    previous: Option<usize>,
    #[serde(serialize_with = "serialize_current_path_node")]
    current: usize,
}

fn serialize_current_path_node<S: serde::Serializer>(index: &usize, serializer: S) -> Result<S::Ok, S::Error> {
    // Keep the compact runtime cursor while writing absence independently of pointer width.
    (*index != usize::MAX).then_some(*index).serialize(serializer)
}

impl Default for PathCursor {
    fn default() -> Self {
        Self {
            previous: None,
            current: usize::MAX,
        }
    }
}

impl PathCursor {
    pub fn previous(&self) -> Option<usize> {
        self.previous
    }
    pub fn current(&self) -> Option<usize> {
        (self.current != usize::MAX).then_some(self.current)
    }
    pub fn advance(&mut self, path: &PathRoute) {
        if let Some(current) = self.current() {
            self.previous = Some(current);
            self.current = path
                .node(current)
                .and_then(|node| node.next_optimized)
                .unwrap_or(usize::MAX);
        } else {
            self.current = match self.previous {
                Some(previous) => path.node(previous).and_then(|node| node.next_optimized),
                None => (!path.is_empty()).then_some(0),
            }
            .unwrap_or(usize::MAX);
        }
    }
}

/// A single owner for the raw path and its optimized traversal.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PathRoute {
    nodes: Vec<PathRouteNode>,
    pub blocked_by_ally: bool,
    #[serde(skip)]
    optimized_count: usize,
}

impl<'de> Deserialize<'de> for PathRoute {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct StoredPath {
            nodes: Vec<PathRouteNode>,
            blocked_by_ally: bool,
        }
        let stored = StoredPath::deserialize(deserializer)?;
        Self::checked_route(stored.nodes, stored.blocked_by_ally)
            .map_err(serde::de::Error::custom)
    }
}

impl PathRoute {
    pub fn from_coords(points: Vec<Vec3>) -> Self {
        Self::from_points(points, |_| None)
    }

    /// Build the route with the receiving grid's layer for each point.
    pub fn from_points_with_layer(points: Vec<Vec3>, mut layer: impl FnMut(Vec3) -> u8) -> Self {
        Self::from_points(points, |point| Some(layer(point)))
    }

    fn from_points(points: Vec<Vec3>, mut layer: impl FnMut(Vec3) -> Option<u8>) -> Self {
        let len = points.len();
        Self {
            nodes: points
                .into_iter()
                .enumerate()
                .map(|(i, position)| PathRouteNode {
                    position,
                    layer: layer(position),
                    can_optimize: false,
                    next_optimized: (i + 1 < len).then_some(i + 1),
                })
                .collect(),
            blocked_by_ally: false,
            optimized_count: len,
        }
    }

    pub fn from_layered(points: Vec<Vec3>, layers: Vec<u8>) -> Self {
        assert_eq!(
            points.len(),
            layers.len(),
            "each raw path node needs its layer"
        );
        let mut path = Self::from_coords(points);
        for (node, layer) in path.nodes.iter_mut().zip(layers) {
            node.layer = Some(layer);
        }
        path
    }

    /// Raw node index for an ordinal along the optimized route.
    pub fn raw_index(&self, ordinal: usize) -> Option<usize> {
        let mut index = (!self.nodes.is_empty()).then_some(0)?;
        for _ in 0..ordinal {
            index = self.nodes.get(index)?.next_optimized?;
        }
        self.nodes.get(index).map(|_| index)
    }

    pub fn len(&self) -> usize {
        self.optimized_count
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn get(&self, index: usize) -> Option<&Vec3> {
        self.raw_index(index).map(|i| &self.nodes[i].position)
    }
    pub fn first(&self) -> Option<&Vec3> {
        self.get(0)
    }
    pub fn last(&self) -> Option<&Vec3> {
        self.nodes.last().map(|node| &node.position)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Vec3> {
        std::iter::successors((!self.nodes.is_empty()).then_some(0), |&i| {
            self.nodes.get(i).and_then(|node| node.next_optimized)
        })
        .filter_map(|i| self.nodes.get(i).map(|node| &node.position))
    }
    pub fn coords(&self) -> Vec<Vec3> {
        self.iter().copied().collect()
    }
    pub fn optimized_layer(&self, ordinal: usize) -> Option<u8> {
        self.raw_index(ordinal).and_then(|i| self.nodes[i].layer)
    }
    pub fn raw_predecessor(&self, ordinal: usize) -> Option<&PathRouteNode> {
        self.raw_index(ordinal)
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| self.nodes.get(i))
    }
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.optimized_count = 0;
        self.blocked_by_ally = false;
    }
    pub fn push(&mut self, position: Vec3) {
        let index = self.nodes.len();
        if let Some(last) = self.nodes.last_mut() {
            last.next_optimized = Some(index);
        }
        self.nodes.push(PathRouteNode {
            position,
            layer: None,
            can_optimize: false,
            next_optimized: None,
        });
        self.optimized_count += 1;
    }

    pub fn nodes(&self) -> &[PathRouteNode] {
        &self.nodes
    }

    pub fn node(&self, index: usize) -> Option<&PathRouteNode> {
        self.nodes.get(index)
    }

    pub fn iter_from_raw(
        &self,
        start: Option<usize>,
    ) -> impl Iterator<Item = (usize, &PathRouteNode)> {
        std::iter::successors(start, |&index| {
            self.nodes.get(index).and_then(|node| node.next_optimized)
        })
        .filter_map(|index| self.nodes.get(index).map(|node| (index, node)))
    }

    pub fn cursor_start(&self) -> PathCursor {
        PathCursor {
            previous: None,
            current: if self.is_empty() { usize::MAX } else { 0 },
        }
    }

    pub fn cursor_at_ordinal(&self, ordinal: usize) -> PathCursor {
        let mut cursor = self.cursor_start();
        for _ in 0..ordinal {
            if cursor.current().is_none() {
                break;
            }
            cursor.advance(self);
        }
        cursor
    }

    /// C++ Path::computeFlightDistToGoal selects the first unpassed node
    /// and sums the forward projections from the saved start of the leg.
    /// Past nodes before that first forward segment can be skipped next tick.
    pub fn flight_course(&self, position: Vec3, cursor: &mut PathCursor) -> Option<(Vec3, f32)> {
        let start = cursor
            .previous()
            .or(cursor.current())
            .or_else(|| (!self.is_empty()).then_some(0));
        let mut nodes = self.iter_from_raw(start);
        let (_, first) = nodes.next()?;
        let mut goal = first.position;
        let mut previous = first.position;
        let mut remaining = 0.0;
        let mut found_forward_leg = false;
        for (index, node) in nodes {
            if !found_forward_leg {
                goal = node.position;
            }
            let direction = (node.position - previous).with_y(0.0).normalize_or_zero();
            let projection = (node.position - position).with_y(0.0).dot(direction);
            if projection >= 0.0 {
                found_forward_leg = true;
                remaining += projection;
            } else if !found_forward_leg {
                *cursor = PathCursor {
                    previous: Some(index),
                    current: node.next_optimized.unwrap_or(usize::MAX),
                };
            }
            previous = node.position;
        }
        Some((goal, remaining))
    }

    /// Validate an untrusted persisted cursor against this route.
    pub fn cursor_from_raw(
        &self,
        previous: Option<usize>,
        current: Option<usize>,
    ) -> Option<PathCursor> {
        let mut preceding = None;
        for (index, _) in self.iter_from_raw((!self.is_empty()).then_some(0)) {
            if current == Some(index) {
                return (previous == preceding).then_some(PathCursor {
                    previous,
                    current: index,
                });
            }
            if current.is_none() && previous == Some(index) {
                return Some(PathCursor {
                    previous,
                    current: usize::MAX,
                });
            }
            preceding = Some(index);
        }
        (current.is_none() && previous.is_none()).then_some(PathCursor {
            previous: None,
            current: usize::MAX,
        })
    }

    pub fn cursor_ordinal(&self, cursor: &PathCursor) -> usize {
        match cursor.current() {
            Some(current) => self
                .iter_from_raw((!self.is_empty()).then_some(0))
                .position(|(index, _)| index == current)
                .unwrap_or(self.len()),
            None => cursor.previous.map_or(0, |previous| {
                self.iter_from_raw((!self.is_empty()).then_some(0))
                    .position(|(index, _)| index == previous)
                    .map_or(self.len(), |ordinal| ordinal + 1)
            }),
        }
    }

    /// Rebuild and validate the derived optimized-node count from the links.
    pub fn from_nodes(nodes: Vec<PathRouteNode>, blocked_by_ally: bool) -> Option<Self> {
        Self::checked_route(nodes, blocked_by_ally).ok()
    }

    fn checked_route(nodes: Vec<PathRouteNode>, blocked_by_ally: bool) -> Result<Self, String> {
        let optimized_count = Self::validated_len(&nodes)?;
        Ok(Self { nodes, blocked_by_ally, optimized_count })
    }

    /// In-memory snapshots bypass deserialization. Apply the same checks to
    /// them and verify the cached count used by movement and path repair.
    pub fn validate(&self) -> Result<(), String> {
        if Self::validated_len(&self.nodes)? != self.optimized_count {
            return Err("inconsistent optimized path length".into());
        }
        Ok(())
    }

    fn validated_len(nodes: &[PathRouteNode]) -> Result<usize, String> {
        // Repair may visit nodes skipped by the current shortcut. Check all
        // raw positions and layers, including values used in squared distances.
        let mut count = 0;
        let mut on_route = Some(0);
        for (index, node) in nodes.iter().enumerate() {
            if !node.position.length_squared().is_finite() {
                return Err(format!("invalid position at path node {index}"));
            }
            if node.layer.is_some_and(|layer| layer > PathfindLayerEnum::LAST as u8) {
                return Err(format!("invalid layer at path node {index}"));
            }
            if let Some(next) = node.next_optimized
                && (next <= index || next >= nodes.len())
            {
                return Err(format!("invalid optimized path link {index} -> {next}"));
            }
            if on_route == Some(index) {
                count += 1;
                on_route = node.next_optimized;
                if on_route.is_none() && index + 1 != nodes.len() {
                    return Err(format!("optimized path ends at node {index} before tail"));
                }
            }
        }
        Ok(count)
    }

    /// Commit steering samples before assigning a cursor. Both the driver and
    /// the order ribbon then follow the same curve. Preserve the raw search
    /// nodes (including skipped ones) for repair and save/load.
    pub fn ease_ground_turns(&mut self, radius: f32, mut clear: impl FnMut(Vec3, Vec3) -> bool) {
        if self.len() < 3 || self.blocked_by_ally || !radius.is_finite() || radius <= 0. {
            return;
        }
        let ground = Some(PathfindLayerEnum::Ground as u8);
        let mut arcs = Vec::new();
        let mut prev = 0;
        while let Some(i) = self.nodes[prev].next_optimized {
            let a = &self.nodes[prev];
            let b = &self.nodes[i];
            let Some(next) = b.next_optimized else { break };
            let c = &self.nodes[next];
            prev = i;
            if !b.can_optimize || a.layer != ground || b.layer != ground || c.layer != ground {
                continue;
            }
            let incoming = b.position - a.position;
            let outgoing = c.position - b.position;
            let u = incoming.with_y(0.);
            let v = outgoing.with_y(0.);
            let (l, r) = (u.length(), v.length());
            if l.min(r) < 4. { continue; }
            let cos = u.dot(v) / (l * r);
            if !(-0.94..0.98).contains(&cos) { continue; }
            // Tangent distance for a fillet. Leave room on each leg for
            // its other end, and tighten the bend near an obstruction.
            let reach = (radius * ((1. - cos) / (1. + cos)).sqrt()).min(0.44 * l.min(r));
            for d in [reach, reach * 0.5] {
                if d < 2. { break; }
                let entry = b.position - incoming * (d / l);
                let exit = b.position + outgoing * (d / r);
                let arc: [Vec3; 5] = std::array::from_fn(|j| {
                    let t = j as f32 * 0.25;
                    entry.lerp(b.position, t).lerp(b.position.lerp(exit, t), t)
                });
                if arc.windows(2).all(|p| clear(p[0], p[1])) {
                    arcs.push((i, arc));
                    break;
                }
            }
        }
        if arcs.is_empty() { return; }

        // Insert before each raw bend and redirect its incoming link. The
        // old bend remains off the optimized chain. Remap indices once.
        let mut nodes = Vec::with_capacity(self.nodes.len() + 5 * arcs.len());
        let mut index = Vec::with_capacity(self.nodes.len());
        let mut turns = arcs.into_iter().peekable();
        for (i, node) in self.nodes.drain(..).enumerate() {
            index.push(nodes.len());
            if let Some((_, arc)) = turns.next_if(|&(bend, _)| bend == i) {
                for position in arc {
                    nodes.push(PathRouteNode { position, layer: ground, can_optimize: false,
                        next_optimized: node.next_optimized });
                }
                self.optimized_count += 4;
            }
            nodes.push(node);
        }
        for node in &mut nodes {
            node.next_optimized = node.next_optimized.map(|i| index[i]);
        }
        for pair in index.windows(2).filter(|p| p[1] - p[0] == 6) {
            let start = pair[0];
            for (offset, node) in nodes[start..start + 4].iter_mut().enumerate() {
                node.next_optimized = Some(start + offset + 1);
            }
        }
        self.nodes = nodes;
    }

    /// String-pull each clear ground stretch before sampling turns. Keep raw
    /// links for repairs. Bound failed probes on long, obstructed routes.
    pub fn straighten_departure(&mut self, cell: f32, mut clear: impl FnMut(Vec3, Vec3) -> bool) {
        if self.blocked_by_ally || self.len() < 3 { return; }
        let ground = Some(PathfindLayerEnum::Ground as u8);
        let mut start = 0;
        while let Some(first) = self.nodes[start].next_optimized {
            let from = self.nodes[start].position;
            let mut bend = first;
            let mut best = (first, 0);
            if self.nodes[start].layer == ground && (start == 0 || self.nodes[start].can_optimize) {
                let mut checked = start + 1;
                for skipped in 1..=12 {
                    let Some(next) = self.nodes[bend].next_optimized else { break };
                    let end = &self.nodes[next];
                    if end.layer != ground
                        || (end.position - from).with_y(0.).length_squared() > (32. * cell).powi(2)
                        || self.nodes[checked..next].iter().any(|n| n.layer != ground || !n.can_optimize)
                    {
                        break;
                    }
                    if clear(from, end.position) {
                        best = (next, skipped);
                    } else if skipped >= 3 {
                        break;
                    }
                    checked = next;
                    bend = next;
                }
            }
            let (best, skipped) = best;
            self.nodes[start].next_optimized = Some(best);
            self.optimized_count -= skipped;
            start = best;
        }
    }

    pub fn set_node_position(&mut self, index: usize, position: Vec3) {
        self.nodes[index].position = position;
    }
    pub fn set_node_layer(&mut self, index: usize, layer: Option<u8>) {
        self.nodes[index].layer = layer;
    }
    pub fn set_node_can_optimize(&mut self, index: usize, can_optimize: bool) {
        self.nodes[index].can_optimize = can_optimize;
    }

    /// C++ Path::optimize and Path::optimizeGroundPath. The receiving grid
    /// supplies node layers and decides whether each candidate shortcut is clear.
    /// Only the ground variant takes a grid size for its short-segment pass.
    pub fn optimize_grid_route(
        points: impl ExactSizeIterator<Item = (Vec3, u8, bool)>,
        ground_grid_size: Option<f32>,
        respect_anchors: bool,
        mut can_shortcut: impl FnMut(usize, usize, PathfindLayerEnum, bool) -> bool,
    ) -> Self {
        Self::try_optimize_grid_route(
            points,
            ground_grid_size,
            respect_anchors,
            |a, b, layer, uniform| {
                Ok::<_, std::convert::Infallible>(can_shortcut(a, b, layer, uniform))
            },
        )
        .unwrap_or_else(|never| match never {})
    }

    fn try_optimize_grid_route<E>(
        points: impl ExactSizeIterator<Item = (Vec3, u8, bool)>,
        ground_grid_size: Option<f32>,
        respect_anchors: bool,
        mut can_shortcut: impl FnMut(usize, usize, PathfindLayerEnum, bool) -> Result<bool, E>,
    ) -> Result<Self, E> {
        let len = points.len();
        let ground_path = ground_grid_size.is_some();
        let mut nodes: Vec<_> = points
            .enumerate()
            .map(|(i, (position, layer, can_optimize))| PathRouteNode {
                position,
                layer: Some(layer),
                can_optimize,
                next_optimized: (len <= 2 && i + 1 < len).then_some(i + 1),
            })
            .collect();
        if len <= 2 {
            return Ok(Self {
                nodes,
                blocked_by_ally: false,
                optimized_count: len,
            });
        }
        // C++ Path::optimize ALLOWED_STEPS = 3 past a layer change.
        const ALLOWED_STEPS: usize = 3;
        let layer_of = |node: &PathRouteNode| match node.layer {
            Some(layer) => PathfindLayerEnum::from_u32(u32::from(layer)),
            None => PathfindLayerEnum::Invalid,
        };
        let mut optimized_count = 1;
        let mut anchor = 0usize;
        while anchor < len - 1 {
            let mut layer = layer_of(&nodes[anchor]);
            let mut node_idx = anchor + 1;
            while node_idx + 1 < len {
                let count = node_idx - anchor;
                let cur_layer = layer_of(&nodes[node_idx - 1]);
                if cur_layer == PathfindLayerEnum::Ground {
                    let node_layer = layer_of(&nodes[node_idx]);
                    if node_layer != cur_layer {
                        layer = node_layer;
                        if count > ALLOWED_STEPS {
                            break;
                        }
                    }
                } else if nodes[node_idx + 1].layer != Some(cur_layer as u8)
                    && count > ALLOWED_STEPS
                {
                    break;
                }
                if !ground_path && respect_anchors && !nodes[node_idx].can_optimize {
                    break;
                }
                node_idx += 1;
            }
            // Path::optimize pins its first visibility check to the starting
            // layer; optimizeGroundPath deliberately does not.
            if !ground_path && anchor == 0 {
                layer = layer_of(&nodes[0]);
            }
            // All candidates share the same prefix. Scanning it again after
            // each rejection makes long blocked routes cubic in length.
            let first_change = (anchor..=node_idx)
                .find(|&i| nodes[i].layer != Some(layer as u8))
                .unwrap_or(node_idx + 1);
            let mut next = node_idx;
            while !can_shortcut(anchor, next, layer, next < first_change)? && next > anchor + 1 {
                next -= 1;
            }
            // Adjacent nodes are part of the raw route even when no shortcut succeeds.
            nodes[anchor].next_optimized = Some(next);
            optimized_count += 1;
            anchor = next;
        }
        if let Some(grid_size) = ground_grid_size {
            // optimizeGroundPath alone performs the jig/jog pass.
            let thresh = grid_size * grid_size * 3.9;
            let mut i = 0;
            while let Some(next) = nodes[i].next_optimized {
                let Some(after) = nodes[next].next_optimized else {
                    break;
                };
                let dx = nodes[next].position.x - nodes[i].position.x;
                let dz = nodes[next].position.z - nodes[i].position.z;
                i = if dx * dx + dz * dz < thresh {
                    nodes[i].next_optimized = Some(after);
                    optimized_count -= 1;
                    after
                } else {
                    next
                };
            }
        }
        Ok(Self {
            nodes,
            blocked_by_ally: false,
            optimized_count,
        })
    }

    /// Append a complete route, retaining all raw nodes and optimized links.
    pub fn append_route(&mut self, mut segment: Self) {
        if segment.nodes.is_empty() {
            return;
        }
        let offset = self.nodes.len();
        let Some(last) = self.nodes.last_mut() else {
            *self = segment;
            return;
        };
        self.blocked_by_ally |= segment.blocked_by_ally;
        let duplicate = last.position.distance_squared(segment.nodes[0].position) < 0.0001;
        let skip = usize::from(duplicate);
        if duplicate && segment.nodes.len() == 1 {
            return;
        }
        let next = if duplicate {
            segment.nodes[0].next_optimized.map(|i| offset + i - 1)
        } else {
            Some(offset)
        };
        last.next_optimized = next;
        self.optimized_count += segment.optimized_count - skip;
        self.nodes.reserve(segment.nodes.len() - skip);
        for mut node in segment.nodes.drain(skip..) {
            node.next_optimized = node.next_optimized.map(|i| i + offset - skip);
            self.nodes.push(node);
        }
    }
}

impl std::ops::Index<usize> for PathRoute {
    type Output = Vec3;
    fn index(&self, index: usize) -> &Self::Output {
        match self.get(index) {
            Some(pos) => pos,
            None => panic!("optimized path index out of bounds"),
        }
    }
}

#[cfg(test)]
mod turn_tests {
    use super::*;

    fn grid_points(
        layers: &[PathfindLayerEnum],
    ) -> impl ExactSizeIterator<Item = (Vec3, u8, bool)> {
        layers
            .iter()
            .enumerate()
            .map(|(i, &layer)| (Vec3::X * (10.0 * i as f32), layer as u8, true))
    }

    #[test]
    fn optimization_stops_at_the_first_observation_error() {
        let mut observed = Vec::new();
        let points = grid_points(&[PathfindLayerEnum::Ground; 4]);
        let result = PathRoute::try_optimize_grid_route(points, None, true, |a, b, _, _| {
            observed.push((a, b));
            Err("observation failed")
        });
        assert_eq!(result, Err("observation failed"));
        assert_eq!(observed, [(0, 3)]);
    }

    #[test]
    fn rejected_shortcuts_reuse_the_correct_original_layer_prefix() {
        use PathfindLayerEnum::{Bridge1, Ground};
        // Check every short ground/bridge combination, including a return to
        // the original layer after crossing a different one.
        for mask in 0..64 {
            let layers: [_; 6] = std::array::from_fn(|i| {
                if mask & (1 << i) == 0 {
                    Ground
                } else {
                    Bridge1
                }
            });
            let route = PathRoute::optimize_grid_route(
                grid_points(&layers),
                None,
                true,
                |a, b, layer, uniform| {
                    assert_eq!(uniform, layers[a..=b].iter().all(|&l| l == layer));
                    false
                },
            );
            assert_eq!(route.len(), layers.len());
            assert_eq!(route.iter().count(), layers.len());
        }
    }

    #[test]
    fn clear_straight_route_keeps_raw_nodes_and_only_visits_endpoints() {
        let points = grid_points(&[PathfindLayerEnum::Ground; 5]);
        let route = PathRoute::optimize_grid_route(points, None, true, |_, _, _, same| same);
        assert_eq!(route.nodes().len(), 5);
        assert_eq!(route.coords(), [Vec3::ZERO, Vec3::X * 40.0]);
    }

    fn road() -> PathRoute {
        let mut route = PathRoute::from_layered(
            vec![Vec3::ZERO, Vec3::X * 60., Vec3::new(60., 0., 60.), Vec3::new(120., 0., 60.)],
            vec![PathfindLayerEnum::Ground as u8; 4],
        );
        route.set_node_can_optimize(1, true);
        route.set_node_can_optimize(2, true);
        route
    }

    #[test]
    fn shortcut_rejects_corrupt_raw_nodes_even_when_they_are_skipped() {
        let mut route = road();
        route.straighten_departure(10., |_, _| true);
        assert_eq!(route.len(), 2);
        assert_eq!(route.nodes().len(), 4);
        route.set_node_layer(1, Some(PathfindLayerEnum::Wall as u8));
        assert!(route.validate().is_ok());
        for (position, layer) in [
            (Vec3::new(0., f32::NAN, 0.), None),
            (Vec3::splat(f32::MAX), Some(1)),
            (Vec3::X, Some(PathfindLayerEnum::LAST as u8 + 1)),
        ] {
            route.set_node_position(1, position);
            route.set_node_layer(1, layer);
            assert!(route.validate().is_err());
            assert!(PathRoute::from_nodes(route.nodes.clone(), false).is_none());
        }
    }

    #[test]
    fn removes_late_doglegs_after_an_obstructed_departure() {
        let mut path = road();
        path.straighten_departure(10., |from, _| from.x >= 60.);
        assert_eq!(path.coords(), vec![road()[0], road()[1], road()[3]]);
        assert_eq!(path.len(), 3);
        assert_eq!(path.nodes().len(), 4);
    }

    #[test]
    fn linked_turns_keep_raw_anchors_and_forward_cursor() {
        let mut path = road();
        path.ease_ground_turns(20., |_, _| true);
        assert_eq!(path.len(), 12);
        assert_eq!(path[1], Vec3::X * 40.);
        assert_eq!(path[5], Vec3::new(60., 0., 20.));
        assert_eq!(path[6], Vec3::new(60., 0., 40.));
        assert_eq!(path.last(), road().last());
        let restored = PathRoute::from_nodes(path.nodes.clone(), false).unwrap();
        assert_eq!(path.coords(), restored.coords());
        assert_eq!(restored.len(), path.len());
        let mut small = road();
        small.ease_ground_turns(10., |_, _| true);
        assert_eq!(small[1], Vec3::X * 50.);
    }

    #[test]
    fn blocked_or_required_bends_are_never_cut() {
        let mut path = road();
        path.ease_ground_turns(20., |_, _| false);
        assert_eq!(path.coords(), road().coords());
        path.set_node_can_optimize(1, false);
        path.set_node_layer(3, Some(2));
        path.ease_ground_turns(20., |_, _| panic!("stop or layer transition"));
        assert_eq!(path.coords(), road().coords());
    }
}
