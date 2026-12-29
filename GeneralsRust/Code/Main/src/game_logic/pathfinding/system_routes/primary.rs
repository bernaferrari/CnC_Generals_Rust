//! Primary pathfinding queries, quick-path checks, and destination adjustment.
use super::*;

impl PathfindingSystem {
    /// `aircraft`: apply C++ tall-building aircraft path-around residual after A*.
    pub fn find_path_ex(
        &mut self,
        start: Vec3,
        goal: Vec3,
        objects: HostObjectRead<'_>,
        aircraft: bool,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        let surfaces = mover
            .and_then(|id| objects.lookup(&id))
            .map(|obj| obj.motion.locomotor.locomotor_surfaces)
            .filter(|mask| *mask != 0)
            .unwrap_or(if aircraft {
                SURFACE_AIR
            } else {
                SURFACE_GROUND
            });
        self.find_path_ex_surfaces(
            start,
            goal,
            objects,
            aircraft,
            surfaces,
            false,
            mover,
            ground_source,
        )
    }

    /// Live path: crate `AStarPathfinder::find_path_ex` (AIPathfind.cpp:6438).
    pub fn find_path_ex_surfaces(
        &mut self,
        start: Vec3,
        goal: Vec3,
        objects: HostObjectRead<'_>,
        aircraft: bool,
        surfaces: u32,
        is_crusher: bool,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        // An object-bound request cannot be retargeted to stale search state.
        if mover.is_some_and(|id| objects.lookup(&id).is_none()) {
            return None;
        }
        self.bind_seeker_from_mover(objects, mover);
        self.apply_seeker_human_flag(objects);
        // Live seeker CrusherLevel wins so find_path / find_path_ex still crush.
        let is_crusher = is_crusher || self.seeker_crusher_level > 0;
        if is_crusher && self.seeker_crusher_level == 0 {
            self.seeker_crusher_level = 1;
        }
        self.grid
            .set_query_footprint(self.seeker_path_diameter, is_crusher);

        let mut goal = goal;
        self.grid.query_seeker_id = self.seeker_id.map(|id| id.0).unwrap_or(0);
        let seeker_adjusts = self
            .seeker_id
            .and_then(|id| objects.lookup(&id))
            .is_some_and(PathfindingGrid::is_aircraft_that_adjusts_destination);
        if self.adjust_goal && aircraft && seeker_adjusts {
            self.grid.query_check_for_aircraft = true;
            let dest_layer = self.grid.layer_for_destination(goal, ground_source);
            if let Some(adj) = self.grid.adjust_destination_on_layer(
                self.grid.world_to_grid(goal),
                surfaces,
                is_crusher,
                400,
                self.seeker_player,
                0,
                dest_layer,
                ground_source,
            ) {
                let mut snapped = self.grid.grid_to_world(adj, ground_source);
                snapped.y = goal.y;
                goal = snapped;
            }
            self.grid.query_check_for_aircraft = false;
        } else if self.adjust_goal && !aircraft
            && !(self.grid.courtesy && self.grid.cell_passable_for(self.grid.world_to_grid(goal), surfaces, is_crusher))
        {
            // C++ AIState::onEnter (AIStates.cpp:1638-1645):
            // adjustDestination first; snapClosestGoalPosition is the
            // FALLBACK when adjustDestination fails — not an unconditional
            // re-center. Re-centering a valid clamped goal walks it to the
            // cell center, which can drift past a clamp margin.
            let unit_radius = self
                .seeker_id
                .and_then(|id| objects.lookup(&id))
                .map(|o| o.geometry_info().bounding_circle_radius())
                .unwrap_or(0.0);
            let cell = self.grid.world_to_grid(goal);
            let crusher_level = if is_crusher || self.seeker_crusher_level > 0 {
                self.seeker_crusher_level.max(1)
            } else {
                0
            };
            let dest_layer = self.grid.layer_for_destination(goal, ground_source);
            let dest_ok = if let Some(obj) = mover.and_then(|id| objects.lookup(&id)) {
                self.grid.check_destination_for_object(
                    cell,
                    dest_layer,
                    0,
                    true,
                    obj,
                    objects,
                )
            } else {
                self.grid.check_destination_for(
                    cell,
                    dest_layer,
                    0,
                    true,
                    surfaces,
                    is_crusher,
                    self.seeker_player,
                    crusher_level,
                    ground_source,
                )
            };
            if !dest_ok {
                goal = self.snap_closest_goal_position_with_receiver(
                    goal,
                    surfaces,
                    is_crusher,
                    unit_radius,
                    ground_source,
                    mover.and_then(|id| objects.lookup(&id)).map(|obj| (obj, objects)),
                );
            }
        }
        let start_grid = self
            .grid
            .cell_for_unit_position(start, self.seeker_center_in_cell);
        let goal_grid = self
            .grid
            .cell_for_unit_position(goal, self.seeker_center_in_cell);
        let start_layer = self
            .seeker_id
            .and_then(|id| objects.lookup(&id))
            .map(|o| {
                self.grid
                    .layer_for_destination(o.get_position(), ground_source)
            })
            .unwrap_or_else(|| self.grid.layer_for_destination(start, ground_source));
        let dest_layer = self.grid.layer_for_destination(goal, ground_source);

        // C++ getAircraftPath: circleClips only when appearance == LOCO_WINGS.
        // segmentIntersectsTallBuilding walk runs for every aircraft (hover/thrust).
        let path = if aircraft {
            let check_clips = self.seeker_wings;
            let avoid = Self::building_to_not_path_around(objects, self.seeker_id);
            let goal_adj = if check_clips {
                Self::circle_clips_tall_building(start, goal, 100.0, objects, avoid).unwrap_or(goal)
            } else {
                goal
            };
            // C++ getAircraftPath: first node is unit XY at dest Z (host Y).
            let mut start_at_dest = start;
            start_at_dest.y = goal.y;
            let direct = vec![start_at_dest, goal_adj];
            self.route_from_points(
                Self::detour_path_around_tall_buildings_ignoring(&direct, objects, avoid),
                ground_source,
            )
        } else {
            // C++ never computeQuickPaths across an ignored CELL_OBSTACLE
            // footprint: the direct branch bypasses A* ignore_cells entirely.
            // C++ AIUpdate.cpp:1665-1671: when both the destination AND the
            // start are off the pathfind extent, pathfinding is impossible —
            // computeQuickPath builds the direct two-node path instead of
            // consulting A* (which cannot seed an off-map cell).
            if self.leftover_should_force_direct_path_for_off_map_start(start, goal, ground_source)
                && self.ignore_obstacle_id.is_none_or(|id| {
                    self.grid.obstacle_cells_owned(id.0).next().is_none()
                })
            {
                self.route_from_points(
                    Self::leftover_compute_quick_path_nodes(start, goal),
                    ground_source,
                )
            } else {
                match self.find_path_via_crate(
                    start_grid,
                    goal_grid,
                    start,
                    surfaces,
                    is_crusher,
                    start_layer,
                    dest_layer,
                    ground_source,
                    objects,
                    None,
                ) {
                    Some(p) => p,
                    None => {
                        // C++ doPathfind / dozer packed goal: adjustToPossibleDestination
                        // then retry computePath (weaker than checkForAdjust).
                        let mut possible = goal;
                        let obj = mover.and_then(|id| objects.lookup(&id))?;
                        let adjusted = self.grid.adjust_to_possible_destination_for_object(
                            obj,
                            objects,
                            start,
                            &mut possible,
                            surfaces,
                            ground_source,
                        );
                        if !adjusted {
                            return None;
                        }
                        let retry_grid = self
                            .grid
                            .cell_for_unit_position(possible, self.seeker_center_in_cell);
                        let retry_layer = self.grid.layer_for_destination(possible, ground_source);
                        self.find_path_via_crate(
                            start_grid,
                            retry_grid,
                            start,
                            surfaces,
                            is_crusher,
                            start_layer,
                            retry_layer,
                            ground_source,
                            objects,
                            None,
                        )?
                    }
                }
            }
        };
        // Ground crate paths already start at raw `start` before optimization,
        // matching C++ prependCells → Path::optimize order. Aircraft paths
        // were built directly with the requested start altitude above.
        // C++ checkDestination: snapped dest is the final position. Do not
        // restore the raw click (that walks units into building footprints).
        Some(path)
    }

    /// C++ `Pathfinder::clientSafeQuickDoesPathExist`, resolving both endpoint
    /// layers against the receiving world's terrain.
    pub fn client_safe_quick_does_path_exist(
        &self,
        from: Vec3,
        to: Vec3,
        surfaces: u32,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.grid.quick_path_exists_with_ground(from, to, surfaces, ground_source)
    }

    /// C++ `Pathfinder::findBrokenBridge` on the live host grid.
    pub fn find_broken_bridge(&self, from: Vec3, to: Vec3) -> Option<ObjectId> {
        self.grid.find_broken_bridge(from, to)
    }

    /// C++ `adjustToPossibleDestination(obj, locomotorSet, dest)`.
    pub fn adjust_to_possible_destination_for(
        &self,
        obj: &Object,
        objects: HostObjectRead<'_>,
        dest: &mut Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let surfaces = if obj.motion.locomotor.locomotor_surfaces != 0 {
            obj.motion.locomotor.locomotor_surfaces
        } else {
            SURFACE_GROUND
        };
        self.adjust_to_possible_destination_for_inputs(
            obj,
            objects,
            obj.get_position(),
            dest,
            surfaces,
            ground_source,
        )
    }

    pub(crate) fn adjust_to_possible_destination_for_inputs(
        &self,
        obj: &Object,
        objects: HostObjectRead<'_>,
        start: Vec3,
        dest: &mut Vec3,
        surfaces: u32,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.grid.adjust_to_possible_destination_for_object(
            obj,
            objects,
            start,
            dest,
            surfaces,
            ground_source,
        )
    }

    /// C++ `Pathfinder::checkForPossible`.
    pub fn check_for_possible(
        &self,
        is_crusher: bool,
        from_zone: u16,
        center: bool,
        surfaces: u32,
        cell: GridPos,
        layer: PathfindLayerEnum,
        dest: &mut Vec3,
        starting_in_obstacle: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.grid.check_for_possible(
            is_crusher,
            from_zone,
            center,
            surfaces,
            cell,
            layer,
            dest,
            starting_in_obstacle,
            ground_source,
        )
    }
}
