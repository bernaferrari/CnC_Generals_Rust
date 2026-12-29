//! `PathfindingSystem` route search coordinator and shared route-building helpers.
//!
//! Submodules under `system_routes/` own cohesive routing domains:
//! - `primary`: primary path queries (`find_path_ex*`), quick-path checks, and destination adjustment.
//! - `patch`: prefix splicing onto open suffixes of existing routes (`patch_path`).
//! - `evasion`: move-away-from-path and safe-path Dijkstra flee searches.
//! - `closest_path`: closest-path A* search and its compact 4-ary heap / generation-stamped scratch storage.
//! - `path_follow`: group destination adjustment, path-following lead/distance queries, and ally nudging.

use super::*;
use generals_sim::pathfinding::SearchPathNode;

mod closest_path;
mod evasion;
mod patch;
mod path_follow;
mod primary;

pub(super) use closest_path::ClosestPathScratch;

impl PathfindingSystem {
    fn route_from_points(&self, points: Vec<Vec3>, ground: &PathfindingGround<'_>) -> PathRoute {
        PathRoute::from_points_with_layer(points, |point| {
            self.grid.layer_for_destination(point, ground) as u8
        })
    }

    /// AIInternalMoveToState::onEnter resolves a destination before
    /// computeQuickPath adds any tall-building detours.
    pub(crate) fn resolve_aircraft_move_destination(
        &self,
        unit: &Object,
        objects: HostObjectRead<'_>,
        requested: Vec3,
        ground: &PathfindingGround<'_>,
    ) -> Vec3 {
        self.grid
            .adjust_destination_for_object(unit, objects, requested, ground)
            .unwrap_or_else(|| {
                self.snap_closest_goal_position_with_receiver(
                    requested,
                    unit.motion.locomotor.locomotor_surfaces,
                    unit.motion.collision.crusher_level > 0,
                    unit.geometry_info().bounding_circle_radius(),
                    ground,
                    Some((unit, objects)),
                )
            })
    }

    /// Rebuild `prependCells` in goal-to-start order, retaining the raw cells.
    fn secondary_route(
        &self,
        cells: Vec<(i32, i32, u8)>,
        is_blocked: impl Fn((i32, i32, u8)) -> bool,
        origin: RouteOrigin,
        travel: Traversal,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        // A single-cell fallback retains its center but cannot be optimized.
        let short = cells.len() == 1;
        let steps = cells
            .into_iter()
            .skip(usize::from(!short))
            .map(|(x, y, lid)| {
                let layer = PathfindLayerEnum::from_u32(lid as u32);
                SearchPathNode {
                    coord: GridCoord::new(x, y),
                    layer,
                    blocked_by_ally: !short && is_blocked((x, y, lid)),
                    is_cliff: self.grid.path_cell_on_layer(GridPos::new(x, y), layer).1
                        == PathfindCellType::Cliff,
                }
            });
        self.route_from_search(steps, origin, travel, short, ground_source)
    }

    /// C++ prependCells walks every accepted parent chain goal-to-start.
    /// Collapse layer transitions and pin the non-cliff side of each boundary.
    pub(super) fn route_from_search(
        &self,
        steps: impl DoubleEndedIterator<Item = SearchPathNode> + ExactSizeIterator,
        origin: RouteOrigin,
        travel: Traversal,
        short: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        let RouteOrigin {
            from,
            layer,
            center_in_cell,
        } = origin;
        let mut points = Vec::with_capacity(steps.len() + 1);
        let mut layers = Vec::with_capacity(steps.len() + 1);
        let mut flags = Vec::with_capacity(steps.len() + 1);
        let mut previous: Option<SearchPathNode> = None;
        let mut blocked = false;
        for step in steps.rev() {
            if let Some(prev) = previous {
                if step.coord == prev.coord {
                    if let Some(last) = layers.last_mut() {
                        *last = if step.layer == PathfindLayerEnum::Ground {
                            prev.layer as u8
                        } else {
                            step.layer as u8
                        };
                    }
                    continue;
                }
                if step.is_cliff
                    && !prev.is_cliff
                    && let Some(last) = flags.last_mut()
                {
                    *last = false;
                }
            }
            points.push(self.grid.adjust_coord_to_cell_on_layer(
                GridPos::new(step.coord.x, step.coord.y),
                center_in_cell,
                step.layer,
                ground_source,
            ));
            layers.push(step.layer as u8);
            flags.push(!short && (step.is_cliff || previous.is_none_or(|prev| !prev.is_cliff)));
            blocked |= step.blocked_by_ally;
            previous = Some(step);
        }
        if points
            .last()
            .is_none_or(|point| point.x != from.x || point.z != from.z)
        {
            points.push(from);
            layers.push(layer);
            flags.push(false);
        }
        points.reverse();
        layers.reverse();
        flags.reverse();
        let mut route =
            self.grid
                .optimize_path_with_flags(&points, &layers, &flags, travel, ground_source);
        route.blocked_by_ally = blocked;
        route
    }
}

#[cfg(test)]
mod closest_path_ignored_footprint_tests {
    use super::*;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    #[test]
    fn ignored_victim_footprint_is_a_closest_path_goal() {
        let mut system = PathfindingSystem::new(240.0, 120.0);
        let start = Vec3::new(20.0, 0.0, 50.0);
        let goal = Vec3::new(170.0, 0.0, 50.0);
        let mut mover_template = ThingTemplate::new("ContactPathMover");
        mover_template.add_kind_of(KindOf::Infantry);
        let mut mover = Object::new(mover_template, ObjectId(1), Team::USA);
        mover.set_position(start);
        mover.owner_player_id = Some(0);
        mover.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
        mover.display.selection_radius = 1.0;

        let mut victim_template = ThingTemplate::new("ContactPathVictim");
        victim_template.add_kind_of(KindOf::Structure);
        let mut victim = Object::new(victim_template, ObjectId(9), Team::GLA);
        victim.set_position(goal);
        victim.owner_player_id = Some(1);
        victim.display.selection_radius = 25.0;

        let mut objects = HostObjectStore::new();
        objects.admit(mover.id, mover);
        objects.admit(victim.id, victim);
        system.apply_structure_static_blocks(
            objects.read(),
            0.0,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        system.grid.update_dynamic_obstacles(
            objects.read(),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        system.bind_seeker_from_mover(objects.read(), Some(ObjectId(1)));
        system.apply_seeker_human_flag(objects.read());

        let goal_cell = system.grid.world_to_grid(goal);
        assert_eq!(
            system.grid.obstacle_owner(goal_cell).map(|(id, _, _)| id),
            Some(9),
            "the test goal must be inside the target's stamped footprint"
        );

        let without_ignore = system
            .find_closest_path(
                start,
                goal,
                Traversal::new(SURFACE_GROUND, false),
                true,
                0.2,
                PathQuery::new(objects.read(), ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            )
            .expect("ordinary closest path can stop beside the target");
        assert_ne!(
            system.grid.world_to_grid(*without_ignore.last().unwrap()),
            goal_cell,
            "without ignoreObstacle, closest path must stop outside the victim"
        );

        system.set_ignore_obstacle(Some(ObjectId(9)));
        let through_victim = system
            .find_closest_path(
                start,
                goal,
                Traversal::new(SURFACE_GROUND, false),
                true,
                0.2,
                PathQuery::new(objects.read(), ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            )
            .expect("ignoreObstacle must admit the victim's target cell");
        // C++ buildActualPath -> prependCells ends on the goal cell adjusted
        // for the mover's centering rule (AIPathfind.cpp:8954-9014), not on
        // the raw requested point.
        assert_eq!(
            through_victim
                .last()
                .map(|point| system.grid.world_to_grid(*point)),
            Some(goal_cell),
            "contact closest path must reach the registered victim cell"
        );
        assert!(through_victim.iter().any(|point| {
            system
                .grid
                .obstacle_owner(system.grid.world_to_grid(*point))
                .is_some_and(|(id, _, _)| id == 9)
        }));
    }
}
