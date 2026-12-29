//! Group destination adjustment, path-following lead/distance queries, and ally nudging.
use super::*;

use game_engine::common::fast_hash::FxHashMap;

impl PathfindingSystem {
    /// C++ `adjustDestination(..., groupDest)` for ground group members.
    pub fn adjust_group_destination(
        &mut self,
        from: Vec3,
        dest: Vec3,
        group_dest: Vec3,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        seeker_id: u32,
        objects: HostObjectRead<'_>,
        ground_source: &PathfindingGround<'_>,
        rules: generals_sim::world_rules::MotionRules,
    ) -> (Vec3, PathfindLayerEnum) {
        let layer = self.grid.layer_for_destination(group_dest, ground_source);
        let dest_cell = self.grid.world_to_grid(dest);
        // The enhanced planner already spaced these slots. A passable slot
        // can skip the search, but still needs its own elevation and layer.
        let mut adjusted = if rules.enhanced()
            && self.grid.is_valid_pos(dest_cell)
            && self.grid.cell_passable_for(dest_cell, surfaces, false)
        {
            dest
        } else {
            let group_cell = self.grid.world_to_grid(group_dest);
            self.grid.query_from = Some(from);
            self.grid.query_orig_dest = Some(dest);
            self.grid.query_seeker_id = seeker_id;
            self.grid
                .bind_query_occupants(objects, Some(ObjectId(seeker_id)));
            let adj = self.grid.adjust_destination_for_group(
                dest_cell,
                group_cell,
                surfaces,
                is_crusher,
                seeker_player,
                crusher_level,
                layer,
                ground_source,
            );
            self.grid.query_from = None;
            self.grid.query_orig_dest = None;
            self.grid.query_seeker_id = 0;
            adj.map_or(dest, |cell| self.grid.grid_to_world(cell, ground_source))
        };
        // AIPathfind.cpp:8945 samples the selected layer at the final adjusted
        // XY, not the original request. Observe the receiving logical terrain
        // through this operation's existing borrow; the grid retains no height copy.
        let raw_ground = ground_source.height_at(adjusted);
        adjusted.y = self
            .grid
            .layer_height_clipped(adjusted, layer as u8, raw_ground);
        (adjusted, layer)
    }

    /// C++ `Path::computePointOnPath` on a host XZ polyline.
    pub fn compute_point_on_path(pos: Vec3, waypoints: &[Vec3]) -> Vec3 {
        Self::compute_point_on_path_ex(pos, waypoints, None, SURFACE_GROUND, false)
    }

    pub fn compute_point_on_path_ex(
        pos: Vec3,
        waypoints: &[Vec3],
        grid: Option<&PathfindingGrid>,
        surfaces: u32,
        is_crusher: bool,
    ) -> Vec3 {
        Self::compute_point_on_path_for(
            pos,
            waypoints,
            grid,
            surfaces,
            is_crusher,
            None,
            None,
        )
    }

    /// C++ `Path::computePointOnPath` (AIPathfind.cpp:732-1014).
    /// Always tries `isLinePassable` to the next node; k = offset/(3*CELL)
    /// only chooses the remaining-segment midpoint when the lead fails.
    /// A blocked lead stays on the closest point so we do not aim through
    /// buildings (hq-2f8q0 / hq-5g9m3).
    pub fn compute_point_on_path_for(
        pos: Vec3,
        waypoints: &[Vec3],
        grid: Option<&PathfindingGrid>,
        surfaces: u32,
        is_crusher: bool,
        ignore_obstacle: Option<u32>,
        receiver: Option<LineReceiver<'_>>,
    ) -> Vec3 {
        let cell = grid.map(|g| g.grid_size()).unwrap_or(10.0);
        generals_sim::object::path_progression::select_path_lead(
            pos,
            waypoints,
            cell,
            |to| match grid {
                Some(g) => {
                    let from = g.world_to_grid(pos);
                    let dest = g.world_to_grid(to);
                    g.line_passable_for_receiver(
                        from,
                        dest,
                        surfaces,
                        is_crusher,
                        true,
                        false,
                        ignore_obstacle,
                        receiver,
                    )
                }
                None => true,
            },
        )
    }

    /// Follow optimized links while retaining the selected node's raw predecessor.
    pub fn compute_point_on_route_for(
        pos: Vec3,
        route: &PathRoute,
        start_ordinal: usize,
        grid: Option<&PathfindingGrid>,
        surfaces: u32,
        is_crusher: bool,
        ignore_obstacle: Option<u32>,
        receiver: Option<LineReceiver<'_>>,
        rules: generals_sim::world_rules::MotionRules,
    ) -> (Vec3, usize, Option<u8>) {
        let initial_layer = route.nodes().first().and_then(|node| node.layer)
            .or_else(|| receiver.map(|r| r.mover.motion.pathfind_layer));
        let lead = generals_sim::object::path_progression::select_route_lead(
            pos,
            route,
            start_ordinal,
            grid.map_or(10.0, |g| g.grid_size()),
            receiver.map(|r| r.mover.motion.pathfind_layer),
            receiver.map(|r| r.mover.motion.pathfind_layer),
            rules,
            |to, layer| grid.is_none_or(|g| {
                let Some(layer) = layer.or(initial_layer) else { return false };
                let layer = PathfindLayerEnum::from_u32(layer as u32);
                // AIPathfind.cpp:909,943. A shortcut between cell centers can
                // miss a corner crossed by the actual off-center march.
                g.line_passable_for_receiver_on_layer(
                    g.world_to_grid(pos), g.world_to_grid(to), surfaces, is_crusher,
                    ignore_obstacle, receiver, layer,
                ) && (!rules.enhanced() || layer != PathfindLayerEnum::Ground
                    || g.solid_contact(pos, to, is_crusher).is_none())
            }),
        );
        (lead.position, lead.ordinal, lead.layer)
    }

    /// C++ `Path::computePointOnPath` `distAlongPath` (AIPathfind.cpp:997).
    /// Remaining polyline from the closest point on the path to the end.
    /// Lead-point raise (`:999-1007`) is applied by the locomotor dispatcher.
    pub fn dist_along_path(pos: Vec3, waypoints: &[Vec3]) -> f32 {
        generals_sim::object::path_progression::distance_along_path(pos, waypoints)
    }

    /// C++ `Path::computeFlightDistToGoal` (AIPathfind.cpp:1022-1074).
    /// Remaining 2D projection along subsequent path segments — not
    /// closest-point winding. Hover/air use this so a dogleg shortcut
    /// does not snap remaining onto a later segment and brake early.
    pub fn compute_flight_dist_to_goal(pos: Vec3, waypoints: &[Vec3]) -> f32 {
        generals_sim::object::path_progression::flight_distance_to_goal(pos, waypoints)
    }

    pub(in super::super) fn is_allied_to(&self, mover: &Object, other: &Object) -> bool {
        let mover_p = mover.owner_player_id.unwrap_or(mover.team as u32);
        let other_p = other.owner_player_id.unwrap_or(other.team as u32);
        if mover_p == other_p {
            return true;
        }
        let bit = 1u16 << other_p.min(15);
        (self.grid.ally_mask_for(mover_p) & bit) != 0
    }

    /// C++ `Pathfinder::moveAllies` — idle allies occupying the new path scoot.
    pub fn allies_to_nudge_off_path(
        &self,
        mover_id: ObjectId,
        path: &[Vec3],
        objects: HostObjectRead<'_>,
    ) -> Vec<ObjectId> {
        let Some(mover) = objects.lookup(&mover_id) else {
            return Vec::new();
        };
        if path.len() < 2 {
            return Vec::new();
        }
        let mover_infantry = mover.is_kind_of(KindOf::Infantry);
        let (radius, center_in_cell) = PathfindingGrid::radius_and_center(
            mover.geometry_info().bounding_circle_radius(),
            self.grid.grid_size(),
        );
        let mut num_above = radius;
        if center_in_cell {
            num_above += 1;
        }
        let ignore = self.ignore_obstacle_id;
        // C++ moveAllies walks backwards from the goal. Resolve the last
        // matching waypoint once per actor, preserving registration order
        // within a waypoint. Each match already proves the old blocked-by-ally
        // predicate, so no preliminary scan of every object per node is needed.
        let mut last_visit = FxHashMap::default();
        let direct = (path.len() == 2).then(|| self.grid.world_to_grid(path[1]));
        if direct.is_none() {
            for (index, &wp) in path.iter().enumerate().skip(1) {
                let cell = self.grid.world_to_grid(wp);
                for x in cell.x - radius..cell.x + num_above {
                    for y in cell.y - radius..cell.y + num_above {
                        last_visit.insert(GridPos::new(x, y), index);
                    }
                }
            }
        }
        let mut matches = Vec::new();
        for obj in objects.registered_values() {
            if obj.id == mover_id || ignore == Some(obj.id) || !obj.is_alive() {
                continue;
            }
            let oc = self.grid.world_to_grid(obj.get_position());
            let index = if let Some(cell) = direct {
                if oc.x < cell.x - radius || oc.x >= cell.x + num_above
                    || oc.y < cell.y - radius || oc.y >= cell.y + num_above
                {
                    continue;
                }
                1
            } else {
                let Some(&index) = last_visit.get(&oc) else { continue };
                index
            };
            if !self.is_allied_to(mover, obj)
                || obj.is_kind_of(KindOf::Structure)
                || obj.is_kind_of(KindOf::Immobile)
                || (mover_infantry && obj.is_kind_of(KindOf::Infantry))
                || !obj.movement.path.is_empty()
                || obj.movement.velocity.length_squared() > 0.25
                || obj.status.attacking
                || obj.status.using_ability
                || obj.squad.deploy_style.as_ref().is_some_and(|d| d.is_busy())
            {
                continue;
            }
            matches.push((index, obj.id));
        }
        matches.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
        matches.into_iter().map(|(_, id)| id).collect()
    }
}
