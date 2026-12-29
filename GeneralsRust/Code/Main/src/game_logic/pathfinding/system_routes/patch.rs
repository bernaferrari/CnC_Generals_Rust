//! Path patching: splice a fresh prefix onto the open suffix of an existing route.
use super::*;

impl PathfindingSystem {
    /// C++ `Pathfinder::patchPath` (AIPathfind.cpp:10344-10520).
    pub fn patch_path(
        &mut self,
        from: Vec3,
        original: &PathRoute,
        travel: Traversal,
        query: PathQuery<'_, Option<ObjectId>>,
    ) -> Option<PathRoute> {
        let PathQuery {
            objects,
            mover,
            ground_source,
        } = query;
        let Traversal {
            surfaces,
            is_crusher,
        } = travel;
        self.bind_seeker_from_mover(objects, mover);
        // Keep the accepted raw chain intact. Only materialize the final
        // splice once a replacement prefix has actually been found.
        let original_blocked = original.blocked_by_ally;
        let original = original.nodes();
        if original.len() < 2 {
            return None;
        }
        let start = self
            .grid
            .cell_for_unit_position(from, self.seeker_center_in_cell);
        // C++ patchPath uses getRadiusAndCenter(obj) directly (AIPathfind.cpp
        // :10380-10383): infantry get radius 1, not pathDiameter/2 (=0).
        let radius = self
            .seeker_id
            .and_then(|id| objects.lookup(&id))
            .map(|o| {
                PathfindingGrid::radius_and_center(
                    o.geometry_info().bounding_circle_radius(),
                    self.grid.grid_size(),
                )
                .0
            })
            .unwrap_or_else(|| (self.seeker_path_diameter.max(1) / 2).max(0));
        let xz_dist_sq = |a: Vec3, b: Vec3| {
            let dx = a.x - b.x;
            let dz = a.z - b.z;
            dx * dx + dz * dz
        };
        // Walk original path reverse; stop at first blocked / occupied node.
        let mut start_node_idx = 0usize;
        let mut goal_pos = original.last()?.position;
        let mut goal_delta = xz_dist_sq(goal_pos, from);
        for (idx, node) in original.iter().enumerate().skip(1).rev() {
            let cell = self.grid.world_to_grid(node.position);
            let layer = node.layer.map_or_else(
                || {
                    self.grid
                        .layer_for_destination(node.position, ground_source)
                },
                |layer| PathfindLayerEnum::from_u32(layer as u32),
            );
            if !self
                .grid
                .cell_passable_for_layer(cell, layer, surfaces, is_crusher)
            {
                start_node_idx = idx;
                break;
            }
            let dx = cell.x - start.x;
            let dy = cell.y - start.y;
            let consider_transient = (-2..=2).contains(&dx) && (-2..=2).contains(&dy);
            if self.grid.patch_cell_occupied(
                cell,
                layer,
                consider_transient,
                self.seeker_is_infantry,
                radius,
                self.seeker_center_in_cell,
            ) {
                start_node_idx = idx;
                break;
            }
            let cur = xz_dist_sq(node.position, from);
            if cur < goal_delta {
                goal_pos = node.position;
                goal_delta = cur;
            }
            start_node_idx = idx;
        }
        // C++: startNode == last → no open suffix to splice onto.
        if start_node_idx + 1 >= original.len() {
            return None;
        }

        let start_layer = self.grid.layer_for_destination(from, ground_source);
        let mut try_goal = |goal: Vec3| -> Option<PathRoute> {
            let goal_cell = self.grid.world_to_grid(goal);
            let dest_layer = self.grid.layer_for_destination(goal, ground_source);
            self.find_path_via_crate(
                SearchCells { start, goal: goal_cell, start_layer, dest_layer },
                from,
                travel,
                ground_source,
                objects,
                None,
            )
        };
        let suffix = &original[start_node_idx + 1..];
        let (prefix, requested) = std::iter::once(goal_pos)
            .chain(suffix.iter().rev().map(|node| node.position))
            .find_map(|goal| try_goal(goal).map(|route| (route, goal)))?;
        let end = prefix.last().copied().unwrap_or(requested);
        let end_cell = self.grid.world_to_grid(end);
        let coincident = |p: Vec3| (p.x - end.x).abs() < 0.5 && (p.z - end.z).abs() < 0.5;
        let join = suffix
            .iter()
            .rposition(|node| {
                coincident(node.position) || self.grid.world_to_grid(node.position) == end_cell
            })
            .unwrap_or(suffix.len() - 1);
        let suffix = &suffix[join..];
        let prefix_nodes = prefix.nodes();
        let overlap = !prefix_nodes.is_empty() && coincident(suffix[0].position);
        let prefix_nodes = &prefix_nodes[..prefix_nodes.len() - usize::from(overlap)];
        let capacity = prefix_nodes.len() + suffix.len();
        let mut points = Vec::with_capacity(capacity);
        let mut layers = Vec::with_capacity(capacity);
        let mut flags = Vec::with_capacity(capacity);
        for node in prefix_nodes.iter().chain(suffix) {
            points.push(node.position);
            layers.push(node.layer.unwrap_or_else(|| {
                self.grid
                    .layer_for_destination(node.position, ground_source) as u8
            }));
            flags.push(node.can_optimize);
        }
        let mut route =
            self.grid
                .optimize_path_with_flags(&points, &layers, &flags, travel, ground_source);
        route.blocked_by_ally = original_blocked || prefix.blocked_by_ally;
        (!route.is_empty()).then_some(route)
    }
}
