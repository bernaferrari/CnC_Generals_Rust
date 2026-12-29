//! Path patching: splice a fresh prefix onto the open suffix of an existing route.
use super::*;

impl PathfindingSystem {
    /// C++ `Pathfinder::patchPath` (AIPathfind.cpp:10344-10520).
    pub fn patch_path(
        &mut self,
        from: Vec3,
        original: &PathRoute,
        surfaces: u32,
        is_crusher: bool,
        objects: HostObjectRead<'_>,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        self.bind_seeker_from_mover(objects, mover);
        let original_blocked = original.blocked_by_ally;
        let original_flags: Vec<_> = original.nodes().iter().map(|node| node.can_optimize).collect();
        let original_layers: Vec<_> = original.nodes().iter().map(|node| {
            node.layer.unwrap_or_else(|| self.grid.layer_for_destination(node.position, ground_source) as u8)
        }).collect();
        let original: Vec<_> = original.nodes().iter().map(|node| node.position).collect();
        if original.len() < 2 {
            return None;
        }
        let start = self
            .grid
            .cell_for_unit_position(from, self.seeker_center_in_cell);
        let blocked = true;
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
        let crusher_level = if is_crusher {
            self.seeker_crusher_level.max(1)
        } else {
            0
        };
        let xz_dist_sq = |a: Vec3, b: Vec3| {
            let dx = a.x - b.x;
            let dz = a.z - b.z;
            dx * dx + dz * dz
        };
        // Walk original path reverse; stop at first blocked / occupied node.
        let mut start_node_idx = 0usize;
        let mut goal_pos = *original.last()?;
        let mut goal_delta = xz_dist_sq(goal_pos, from);
        for idx in (1..original.len()).rev() {
            let cell = self.grid.world_to_grid(original[idx]);
            let layer = original_layers.get(idx)
                .map(|layer| PathfindLayerEnum::from_u32(*layer as u32))
                .unwrap_or_else(|| self.grid.layer_for_destination(original[idx], ground_source));
            if !self
                .grid
                .cell_passable_for_layer(cell, layer, surfaces, is_crusher)
            {
                start_node_idx = idx;
                break;
            }
            let dx = cell.x - start.x;
            let dy = cell.y - start.y;
            let consider_transient = blocked && (-2..=2).contains(&dx) && (-2..=2).contains(&dy);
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
            let cur = xz_dist_sq(original[idx], from);
            if cur < goal_delta {
                goal_pos = original[idx];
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
                start,
                goal_cell,
                from,
                surfaces,
                is_crusher,
                start_layer,
                dest_layer,
                ground_source,
                objects,
                None,
            )
        };
        let mut prefix = try_goal(goal_pos);
        if prefix.is_none() {
            for idx in ((start_node_idx + 1)..original.len()).rev() {
                if let Some(trial) = try_goal(original[idx]) {
                    prefix = Some(trial);
                    goal_pos = original[idx];
                    break;
                }
            }
        }
        let prefix = prefix?;
        let end = prefix.last().copied().unwrap_or(goal_pos);
        let mut match_idx = None;
        for idx in ((start_node_idx + 1)..original.len()).rev() {
            let p = original[idx];
            if (p.x - end.x).abs() < 0.5 && (p.z - end.z).abs() < 0.5 {
                match_idx = Some(idx);
                break;
            }
            let a = self.grid.world_to_grid(p);
            let b = self.grid.world_to_grid(end);
            if a.x == b.x && a.y == b.y {
                match_idx = Some(idx);
                break;
            }
        }
        let match_idx = match_idx.unwrap_or(original.len() - 1);
        let mut points: Vec<_> = prefix.nodes().iter().map(|node| node.position).collect();
        let mut layers: Vec<_> = prefix.nodes().iter().map(|node| {
            node.layer.unwrap_or_else(|| self.grid.layer_for_destination(node.position, ground_source) as u8)
        }).collect();
        let mut flags: Vec<_> = prefix.nodes().iter().map(|node| node.can_optimize).collect();
        if let Some(last) = points.last() {
            let m = original[match_idx];
            if (last.x - m.x).abs() < 0.5 && (last.z - m.z).abs() < 0.5 {
                points.pop();
                layers.pop();
                flags.pop();
            }
        }
        points.extend_from_slice(&original[match_idx..]);
        layers.extend((match_idx..original.len()).map(|idx| {
            original_layers.get(idx).copied()
                .unwrap_or_else(|| self.grid.layer_for_destination(original[idx], ground_source) as u8)
        }));
        flags.extend_from_slice(&original_flags[match_idx..]);
        let mut route = self.grid.optimize_path_with_flags(
            &points,
            &layers,
            &flags,
            surfaces,
            is_crusher,
            self.seeker_player,
            crusher_level,
            ground_source,
        );
        route.blocked_by_ally = original_blocked || prefix.blocked_by_ally;
        if route.is_empty() {
            None
        } else {
            Some(route)
        }
    }
}
